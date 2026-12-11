//! MNC-012's third fix, live half (CI-gated): the clinic-day page answers
//! from the MATERIALIZED table through the installed SQL store.
//!
//! The seam-level suite (`mnc_012_readmodel_store_install.rs`) proves the
//! registry installs the SQL store when the boot carries one. This file
//! proves the claims only a server can: that a source row booked through
//! the REAL contract store comes back out of the page's `appointments_daily`
//! payload after the store's own refresh, that the materialised row carries
//! the whitelist and NOT the patient name (the PHI column is a sealed
//! envelope in the source table -- a materialised copy would be a second PHI
//! store the sealed-envelope story does not reach), and that staleness
//! reports the refresh honestly.
//!
//! Posture (like every pg-suite file): no DATABASE_URL -- or a DATABASE_URL
//! that is not postgres, or an unreachable database -- is a graceful skip,
//! and every identifier is a per-run uuid so a shared compose database stays
//! clean. CI's `pg-tests` lane runs this file.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use tower::ServiceExt;

/// Mirror of the production pool bootstrap: connect, apply the compiled-in
/// migrations, seed the dev tenant the boot's default tenant points at.
async fn pg_pool() -> Option<adapters::database::postgres::PgPool> {
    let url = match std::env::var("DATABASE_URL") {
        Ok(url) if url.starts_with("postgres") => url,
        _ => {
            eprintln!("mnc_012: DATABASE_URL is not postgres; skipping");
            return None;
        }
    };
    match adapters::database::postgres::create_pool(&url, 4).await {
        Ok(pool) => {
            adapters::database::postgres::run_migrations(&pool, std::path::Path::new("."))
                .await
                .expect("migrations apply");
            let dev = uuid::Uuid::parse_str(eghil_demo::host::DEV_TENANT_UUID)
                .expect("static dev tenant uuid");
            adapters::database::postgres::seed_tenant(&pool, dev, "dev", "Development Tenant")
                .await
                .expect("dev tenant seeds");
            Some(pool)
        }
        Err(e) => {
            eprintln!("mnc_012: cannot connect ({e}); skipping");
            None
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mnc_012_the_clinic_day_page_answers_from_the_materialised_table() {
    let Some(pool) = pg_pool().await else {
        return;
    };
    let dev = uuid::Uuid::parse_str(eghil_demo::host::DEV_TENANT_UUID).expect("dev uuid");
    let tenant = eghil_foundation::TenantId::from_uuid(dev);

    // The production-shaped edge: appointments bound to the pg backend...
    let dir = std::env::temp_dir().join(format!("kelson-mnc012-page-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).expect("temp root");
    let (mut state, graph, _store) = eghil_demo::build_app_state_with_backend(
        &dir,
        true,
        true,
        Arc::new(adapters::database::postgres::PgModelStore::new(
            pool.clone(),
        )),
    );
    // ...and the read-model registry installed the way a POOL-BACKED boot
    // installs it (MNC-012's third fix): the dialect's SQL store, never the
    // in-memory demo projection.
    state.read_models = Arc::new(eghil_demo::mvvc_pages::demo_read_models(
        None,
        Some(Arc::new(
            adapters::database::postgres::PostgresReadModelStore::new(pool.clone()),
        )),
    ));

    // A source row, booked through the REAL contract store: the patient
    // name lands as the sealed envelope, and the materialisation reads raw
    // columns -- which is precisely why the projection must not carry it.
    let slot = format!("mnc012-{}T09:00:00Z", uuid::Uuid::now_v7());
    let store = eghil_appointments_contract::AppointmentStore::new(Arc::new(
        adapters::database::postgres::PgModelStore::new(pool.clone()),
    ));
    store
        .insert(eghil_appointments_contract::Appointment {
            id: uuid::Uuid::now_v7(),
            tenant,
            patient: "MNC-012 Test Patient".into(),
            slot: slot.clone(),
            status: eghil_appointments_contract::AppointmentStatus::Booked,
            version: 1,
            principal: None,
        })
        .expect("the appointment books through the contract store");

    // The merged router the production edge serves (the report route rides
    // `routes::router`, which merges the MVVC pages).
    let router = eghil_demo::routes::router(state.clone())
        .merge(eghil_demo::graph_routes::graph_router(state.clone(), &graph))
        .merge(eghil_demo::auth_routes::router(state.clone()));
    let router = state
        .sessions
        .as_ref()
        .expect("sessions enabled")
        .as_ref()
        .clone()
        .apply(router);

    let response = router
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/mvc/reports/daily")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::empty())
                .expect("request builds"),
        )
        .await
        .expect("request serves");
    assert_eq!(
        response.status(),
        StatusCode::OK,
        "the clinic-day page must answer"
    );
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body reads");
    let body: serde_json::Value =
        serde_json::from_slice(&bytes).expect("the page answers with the JSON envelope");
    let data = &body["data"];
    assert_eq!(data["model"], "appointments_daily");

    // The page refreshed (the handler refreshes before querying), so the
    // booked slot is in the MATERIALISED window -- not wherever the demo
    // store would have kept it.
    let rows = data["rows"].as_array().expect("rows is an array");
    let mine = rows
        .iter()
        .find(|row| row["slot"] == slot.as_str())
        .expect("the booked slot came out of the materialised table");
    assert_eq!(mine["status"], "booked");

    // The materialised row IS the whitelist: id, tenant, slot, status,
    // created_at -- and NO patient column, sealed or otherwise.
    let keys: Vec<String> = {
        let mut keys: Vec<String> = mine
            .as_object()
            .expect("a row is an object")
            .keys()
            .cloned()
            .collect();
        keys.sort();
        keys
    };
    assert_eq!(
        keys,
        ["created_at", "id", "slot", "status", "tenant_id"],
        "the materialised row must carry exactly the PHI-free whitelist"
    );

    // Staleness reports the refresh the page just performed.
    assert_eq!(data["staleness"]["name"], "appointments_daily");
}
