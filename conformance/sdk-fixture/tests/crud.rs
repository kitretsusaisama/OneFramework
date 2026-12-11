//! CRUD (ADR 0032 §1): the model port reached through the facade door, the
//! row probes reached through the testkit door. Nothing here names an internal
//! crate: every type arrives qualified by one of the two doors.

use eghil_framework::axum::http::HeaderMap;
use eghil_framework::axum::routing::{get, post};
use eghil_framework::axum::Router;
use eghil_framework::eghil_models::{
    FieldDef, FieldFilter, FieldType, InMemoryModelStore, ListOpts, ModelDef, ModelStore, Page,
    PageReq, Record,
};
use eghil_framework::serde_json::json;
use eghil_framework::tokio;
use eghil_framework::uuid::Uuid;
use eghil_framework::TenantId;
use eghil_testkit::{TestApp, TENANT_HEADER};

fn patients() -> ModelDef {
    ModelDef::new("Patient", "patients")
        .tenant_scoped()
        .field(FieldDef::new("id", FieldType::Uuid).required().unique())
        .field(FieldDef::new("tenant_id", FieldType::Uuid).required())
        .field(FieldDef::new("email", FieldType::Text).required())
        .field(FieldDef::new("status", FieldType::Text).required())
        .field(FieldDef::new("deleted_at", FieldType::Timestamp))
}

fn row(tenant: TenantId, id: Uuid, email: &str, status: &str) -> Record {
    let mut row = Record::new();
    row.insert("id".into(), json!(id.to_string()));
    row.insert("tenant_id".into(), json!(tenant.to_string()));
    row.insert("email".into(), json!(email));
    row.insert("status".into(), json!(status));
    row
}

fn emails(page: &Page<Record>) -> Vec<String> {
    page.items
        .iter()
        .map(|r| r["email"].as_str().unwrap_or("?").to_string())
        .collect()
}

fn seeded(store: &InMemoryModelStore, model: &ModelDef, tenant: TenantId) -> Vec<Uuid> {
    ["ada", "bram", "chloe", "dmitri", "elena"]
        .iter()
        .map(|name| {
            let id = Uuid::now_v7();
            store
                .insert(
                    model,
                    &row(tenant, id, &format!("{name}@clinic.test"), "active"),
                )
                .expect("a declared row inserts");
            id
        })
        .collect()
}

#[test]
fn a_paged_list_names_its_result_through_the_models_door() {
    let store = InMemoryModelStore::new();
    let model = patients();
    let tenant = TenantId::new();
    let ids = seeded(&store, &model, tenant);

    let page: Page<Record> = store
        .list(
            &model,
            Some(tenant),
            &[],
            &ListOpts {
                page: Some(PageReq {
                    page: 2,
                    per_page: 2,
                }),
                sort: Some(("email".into(), false)),
                ..Default::default()
            },
        )
        .expect("a paged list");
    assert_eq!((page.page, page.per_page, page.total), (2, 2, Some(5)));
    assert_eq!(
        emails(&page),
        vec!["chloe@clinic.test".to_string(), "dmitri@clinic.test".to_string()]
    );

    // A row cap and a page are mutually exclusive: the port refuses the
    // combination rather than silently applying one of them.
    let refused = store.list(
        &model,
        Some(tenant),
        &[],
        &ListOpts {
            page: Some(PageReq {
                page: 1,
                per_page: 2,
            }),
            limit: Some(3),
            ..Default::default()
        },
    );
    assert!(refused.is_err(), "cap plus page is a refusal");

    // Update, filter and the soft-delete veil, all through the same port.
    let mut changes = Record::new();
    changes.insert("status".into(), json!("cancelled"));
    store
        .update(&model, ids[0], Some(tenant), &changes)
        .expect("update")
        .expect("the row is there to update");
    let cancelled = store
        .list(
            &model,
            Some(tenant),
            &[FieldFilter::eq("status", json!("cancelled"))],
            &ListOpts::default(),
        )
        .expect("a filtered list");
    assert_eq!(emails(&cancelled), vec!["ada@clinic.test".to_string()]);

    let trashed = store
        .delete(&model, ids[4], Some(tenant))
        .expect("the delete is scoped");
    assert!(trashed, "the trashed row was live");
    let live = store
        .list(&model, Some(tenant), &[], &ListOpts::default())
        .expect("the live list");
    assert_eq!(live.items.len(), 4, "the veil hides the trashed row");
    let with_trashed = store
        .list(
            &model,
            Some(tenant),
            &[],
            &ListOpts {
                include_deleted: true,
                ..Default::default()
            },
        )
        .expect("the trash reads when asked for");
    assert_eq!(with_trashed.items.len(), 5);

    // Another tenant reads nothing: the scope is the port's, not the caller's.
    let other = TenantId::new();
    let foreign = store
        .list(&model, Some(other), &[], &ListOpts::default())
        .expect("an empty list is still a list");
    assert_eq!(foreign.items.len(), 0);
}

#[eghil_framework::tokio::test]
async fn the_harness_probes_the_same_store_the_route_writes() {
    let store = InMemoryModelStore::new();
    let model = patients();
    let tenant = TenantId::new();

    let write_store = store.clone();
    let router = Router::new()
        .route(
            "/patients",
            post(move |headers: HeaderMap| {
                let store = write_store.clone();
                async move {
                    let raw = headers
                        .get(TENANT_HEADER)
                        .expect("the harness sets the tenant header")
                        .to_str()
                        .expect("utf8 tenant");
                    let tenant = TenantId::from_uuid(Uuid::parse_str(raw).expect("uuid tenant"));
                    store
                        .insert(
                            &patients(),
                            &row(tenant, Uuid::now_v7(), "ada@clinic.test", "active"),
                        )
                        .expect("the row writes");
                    "ok"
                }
            }),
        )
        .route("/patients", get(|| async { "ok" }));

    let app = TestApp::new(router)
        .with_models(store.clone())
        .tenant(tenant.to_string());
    app.post("/patients").send().await.assert_status(200);

    app.get("/patients")
        .send()
        .await
        .assert_database_has(&model, &[("email", json!("ada@clinic.test"))])
        .assert_database_count(&model, 1)
        .assert_database_missing(&model, &[("status", json!("cancelled"))]);

    // Same store, another tenant: the row is invisible to the probes.
    TestApp::new(Router::new())
        .with_models(store)
        .tenant(TenantId::new().to_string())
        .get("/nowhere")
        .send()
        .await
        .assert_database_missing(&model, &[("email", json!("ada@clinic.test"))])
        .assert_database_count(&model, 0);
}
