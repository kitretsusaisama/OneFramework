//! Multi-tenancy (ADR 0032 §1): the control-plane record, the resolution and
//! enforcement facade, plan quotas and the tenant-scoped service container —
//! through the facade door, with the testkit harness carrying the tenant on
//! every probe.

use eghil_framework::axum::routing::post;
use eghil_framework::eghil_tenancy::{
    InMemoryTenantStore, PlanLimits, PlanMetric, PlanPolicy, TenantHint, TenantRecord,
    TenantScope, TenantStatus, TenantStore,
};
use eghil_framework::serde_json::json;
use eghil_framework::time::OffsetDateTime;
use eghil_framework::tokio;
use eghil_framework::TenantId;
use eghil_testkit::{TestApp, TENANT_HEADER};
use std::sync::Arc;

fn record(id: TenantId, slug: &str, status: TenantStatus) -> TenantRecord {
    TenantRecord {
        id,
        slug: slug.to_string(),
        name: format!("{slug} clinic"),
        plan: "standard".to_string(),
        status,
        region: "in".to_string(),
        capabilities: Default::default(),
        locale: Some("en-GB".to_string()),
        created_at: OffsetDateTime::UNIX_EPOCH,
        revision: Default::default(),
    }
}

#[test]
fn the_control_plane_record_resolves_by_id_and_slug() {
    let store = InMemoryTenantStore::new();
    let acme = TenantId::new();
    let created = store
        .upsert(record(acme, "acme", TenantStatus::Active))
        .expect("a well-formed slug is accepted");
    assert_eq!(created.slug, "acme");

    assert_eq!(
        store
            .by_slug("acme")
            .expect("a read")
            .expect("found by slug")
            .id,
        acme,
        "the handle addresses the tenant"
    );
    assert!(store
        .by_slug("nobody")
        .expect("a read")
        .is_none(),
        "an unknown handle is nothing, not an error");

    // An update bumps the revision — caches key on it.
    let bumped = store
        .upsert(TenantRecord {
            status: TenantStatus::Suspended,
            ..created.clone()
        })
        .expect("the same id updates");
    assert_ne!(
        bumped.revision, created.revision,
        "a control-plane mutation bumps the revision"
    );
    assert_eq!(
        store
            .by_id(acme)
            .expect("a read")
            .expect("re-read")
            .status,
        TenantStatus::Suspended,
        "the write is the state"
    );

    // A second tenant claiming the handle is a conflict, and a malformed
    // handle is refused at the port rather than stored.
    assert!(
        store
            .upsert(record(TenantId::new(), "acme", TenantStatus::Active))
            .is_err(),
        "a slug is unique"
    );
    assert!(
        store
            .upsert(record(TenantId::new(), "Acme 2", TenantStatus::Active))
            .is_err(),
        "the slug grammar is enforced, not advisory"
    );
    assert_eq!(store.list(10).expect("a list").len(), 1, "one tenant lives");
}

#[test]
fn authorize_enforces_status_where_resolve_only_looks_up() {
    let store = Arc::new(InMemoryTenantStore::new());
    let live = TenantId::new();
    let frozen = TenantId::new();
    store
        .upsert(record(live, "clinic", TenantStatus::Active))
        .expect("seeded");
    store
        .upsert(record(frozen, "closed", TenantStatus::Archived))
        .expect("seeded");
    let service = eghil_framework::eghil_tenancy::TenantService::new(store);

    // A host hint resolves to the tenant whose slug is the first label.
    let resolved = service
        .resolve(&TenantHint::Host("clinic.app.example.com".to_string()))
        .expect("the host names the tenant");
    assert_eq!(resolved.id, live);
    assert!(
        TenantHint::from_host("www.example.com").is_none(),
        "a bare www is no tenant hint"
    );

    service
        .authorize(&TenantHint::Slug("clinic".to_string()))
        .expect("an active tenant may execute");
    let blocked = service
        .authorize(&TenantHint::Id(frozen))
        .expect_err("an archived tenant may not");
    assert!(
        format!("{blocked:?}").contains("Archived"),
        "the refusal names the status: {blocked:?}"
    );
    assert!(
        !TenantStatus::Suspended.may_execute() && TenantStatus::Trial.may_execute(),
        "trial executes, suspended does not"
    );
    assert_eq!(
        service.context(&resolved).slug, "clinic",
        "the record projects into the execution carrier"
    );
}

#[test]
fn a_plan_cap_is_a_refusal_never_a_silent_truncation() {
    let policy = PlanPolicy::defaults();
    let limits = policy.limits("standard").expect("the dev defaults exist");
    assert_eq!(limits.max_users, 50);

    // "adding one more past the limit" is the boundary the port enforces.
    policy
        .check("standard", PlanMetric::Users, limits.max_users - 1)
        .expect("the last seat fits");
    let exceeded = policy
        .check("standard", PlanMetric::Users, limits.max_users)
        .expect_err("one past the cap is a refusal");
    assert!(
        format!("{exceeded:?}").to_lowercase().contains("user"),
        "the refusal names the metric: {exceeded:?}"
    );

    // An unknown plan has no default: enforcement fails rather than opening
    // the quota.
    assert!(
        policy.limits("unobtainium").is_err(),
        "an undefined plan is an error"
    );
    let mut extended = PlanPolicy::defaults();
    extended.define(
        "research",
        PlanLimits {
            max_users: 1,
            max_jobs_per_day: 0,
            max_storage_bytes: 1 << 20,
        },
    );
    assert!(
        extended
            .check("research", PlanMetric::JobsPerDay, 0)
            .is_err(),
        "a zero quota refuses its first unit"
    );
    assert_eq!(
        extended.limits("research").expect("defined").max_storage_bytes,
        1 << 20
    );
}

#[test]
fn a_tenant_scoped_service_is_one_instance_per_tenant() {
    let scope = TenantScope::new();
    let acme = TenantId::new();
    let other = TenantId::new();

    let first = scope.get_or_init(acme, |tenant| format!("bucket-{tenant}"));
    let again = scope.get_or_init(acme, |_| unreachable!("the second call never initialises"));
    assert_eq!(first, again, "the same tenant shares the instance");
    assert_eq!(scope.tenant_count(), 1);

    let separate = scope.get_or_init(other, |tenant| format!("bucket-{tenant}"));
    assert_ne!(first, separate, "another tenant gets its own");
    assert_eq!(scope.tenant_count(), 2);

    // Offboarding drops everything keyed on that tenant.
    scope.evict(acme);
    assert_eq!(scope.tenant_count(), 1, "the evicted tenant is gone");
    assert!(
        scope
            .get_or_init(acme, |_| "rebuilt".to_string())
            .starts_with("rebuilt"),
        "a re-used tenant rebuilds"
    );
}

/// The harness carries the tenant: a route writes under the tenant the request
/// names, and the row probes read under the TestApp's own tenant.
#[eghil_framework::tokio::test]
async fn the_harness_resolves_the_tenant_a_request_names() {
    use eghil_framework::axum::http::HeaderMap;
    use eghil_framework::eghil_models::{
        FieldDef, FieldType, InMemoryModelStore, ModelDef, ModelStore, Record,
    };
    use eghil_framework::uuid::Uuid;

    fn appointment() -> ModelDef {
        ModelDef::new("Appointment", "appointments")
            .tenant_scoped()
            .field(FieldDef::new("id", FieldType::Uuid).required().unique())
            .field(FieldDef::new("tenant_id", FieldType::Uuid).required())
            .field(FieldDef::new("reason", FieldType::Text).required())
    }

    let store = InMemoryModelStore::new();
    let write_store = Arc::clone(&store);
    let router = eghil_framework::axum::Router::new().route(
        "/book",
        post(move |headers: HeaderMap| {
            let store = Arc::clone(&write_store);
            async move {
                let raw = headers
                    .get(TENANT_HEADER)
                    .expect("the harness names the tenant")
                    .to_str()
                    .expect("utf8 tenant");
                let tenant = TenantId::from_uuid(Uuid::parse_str(raw).expect("uuid tenant"));
                let mut row = Record::new();
                row.insert("id".to_string(), json!(Uuid::now_v7().to_string()));
                row.insert("tenant_id".to_string(), json!(tenant.to_string()));
                row.insert("reason".to_string(), json!("follow-up"));
                store
                    .insert(&appointment(), &row)
                    .expect("the row lands in the tenant");
                "booked"
            }
        }),
    );

    let acme = TenantId::new();
    let app = TestApp::new(router)
        .with_models(store.clone())
        .tenant(acme.to_string());
    app.post("/book").send().await.assert_status(200);

    let shape = appointment();
    app.post("/book")
        .send()
        .await
        .assert_database_has(&shape, &[("reason", json!("follow-up"))])
        .assert_database_count(&shape, 2);

    // The other tenant's harness sees none of it.
    let other = TenantId::new();
    TestApp::new(eghil_framework::axum::Router::new())
        .with_models(store)
        .tenant(other.to_string())
        .get("/")
        .send()
        .await
        .assert_database_missing(&shape, &[("reason", json!("follow-up"))])
        .assert_database_count(&shape, 0);
}

/// The framework ships the tenant-isolation contract as a callable proof: an
/// application that writes a store runs the same function the in-tree suites
/// run, through the models door.
#[test]
fn the_shipped_contract_isolates_two_tenants_in_the_in_memory_store() {
    use eghil_framework::eghil_models::{conformance, InMemoryModelStore};
    let acme = TenantId::new();
    let globex = TenantId::new();
    conformance::tenant_isolation(&InMemoryModelStore::new(), acme, globex);
}
