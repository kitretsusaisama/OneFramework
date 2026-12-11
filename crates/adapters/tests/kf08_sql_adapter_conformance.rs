//! Live KF08 SQL-adapter conformance lanes.
//!
//! Run with:
//!   KELSON_TEST_POSTGRES_PLATFORM_URL=...
//!   KELSON_TEST_POSTGRES_TENANT_URL=...
//!   KELSON_TEST_MYSQL_URL=...
//!   cargo +1.92.0 test -p adapters --all-features --test kf08_sql_adapter_conformance -- --nocapture
//!
//! The PostgreSQL platform URL is used only for migrations and tenant seeding;
//! model operations run through the restricted tenant role. MySQL uses a test
//! database account with the required DDL and DML privileges. Do not point
//! these tests at production databases: they intentionally create records.

#[cfg(any(feature = "postgres", feature = "mysql"))]
use std::path::{Path, PathBuf};
#[cfg(any(feature = "postgres", feature = "mysql"))]
use std::time::Duration;

#[cfg(any(feature = "postgres", feature = "mysql"))]
use eghil_foundation::TenantId;
#[cfg(any(feature = "postgres", feature = "mysql"))]
use eghil_models::{conformance, ModelDef, ModelRuntime, Record};
#[cfg(any(feature = "postgres", feature = "mysql"))]
use serde_json::{json, Value as Json};
#[cfg(any(feature = "postgres", feature = "mysql"))]
use uuid::Uuid;

#[cfg(any(feature = "postgres", feature = "mysql"))]
fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[cfg(any(feature = "postgres", feature = "mysql"))]
fn tenants() -> (Uuid, Uuid) {
    (Uuid::now_v7(), Uuid::now_v7())
}

#[cfg(any(feature = "postgres", feature = "mysql"))]
fn run_shared_contract<S: eghil_models::ModelStore>(
    store: &S,
    tenant_a: TenantId,
    tenant_b: TenantId,
) {
    conformance::crud_roundtrip(store, tenant_a);
    conformance::tenant_isolation(store, tenant_a, tenant_b);
    conformance::soft_delete_restore(store, tenant_a);
    conformance::update_on_a_trashed_row_writes_and_stays_trashed(store, tenant_a);
    conformance::delete_twice_is_a_noop_and_does_not_restamp(store, tenant_a);
    conformance::reads_and_batch_writes_honour_the_trash_veil(store, tenant_a);
    conformance::find_by_and_find_for_update(store, tenant_a);
    conformance::list_sort_pagination_and_validation(store, tenant_a);
    conformance::cursor_keyset_pagination(store, tenant_a);
    conformance::aggregate_and_exists(store, tenant_a);
    conformance::increment_counter(store, tenant_a);
    conformance::batch_update_and_delete_filtered(store, tenant_a);
    conformance::force_delete_purges_trash(store, tenant_a);
    conformance::upsert_merges_on_plain_unique(store, tenant_a, tenant_b);
    conformance::insert_or_ignore_dedupes(store, tenant_a, tenant_b);
    conformance::hard_delete_and_restore_noop(store, tenant_a);
    conformance::unique_index_blocks_double_booking(store, tenant_a);
}

#[cfg(any(feature = "postgres", feature = "mysql"))]
fn transaction_model_and_input(tenant: TenantId) -> (ModelDef, Record) {
    let model = conformance::appointments_model().version_column("version");
    let runtime = ModelRuntime::new(model.clone());
    let mut input = Record::new();
    input.insert(
        "patient".into(),
        json!(format!("kf08-tx-{}", Uuid::now_v7())),
    );
    input.insert(
        "slot".into(),
        json!(format!("kf08-slot-{}", Uuid::now_v7())),
    );
    let prepared = runtime
        .prepare_insert(&input, Some(tenant))
        .expect("prepare transactional insert");
    (model, prepared)
}

#[cfg(feature = "postgres")]
#[tokio::test]
async fn postgres_adapter_runs_the_shared_modelstore_contract() {
    let Ok(platform_url) = std::env::var("KELSON_TEST_POSTGRES_PLATFORM_URL") else {
        eprintln!("SKIP: KELSON_TEST_POSTGRES_PLATFORM_URL is not configured");
        return;
    };
    let tenant_url = std::env::var("KELSON_TEST_POSTGRES_TENANT_URL")
        .expect("a restricted eghil_tenant DSN is required for RLS qualification");
    let root = workspace_root();
    let platform = adapters::database::postgres::create_pool(&platform_url, 4)
        .await
        .expect("connect PostgreSQL platform test pool");
    adapters::database::postgres::run_migrations(&platform, &root)
        .await
        .expect("apply PostgreSQL migrations");

    let (a, b) = tenants();
    adapters::database::postgres::seed_tenant(&platform, a, &format!("kf08-{a}"), "KF08 A")
        .await
        .expect("seed tenant A");
    adapters::database::postgres::seed_tenant(&platform, b, &format!("kf08-{b}"), "KF08 B")
        .await
        .expect("seed tenant B");

    let tenant_pool = adapters::database::postgres::create_pool(&tenant_url, 8)
        .await
        .expect("connect restricted PostgreSQL tenant pool");
    let store = adapters::database::postgres::PgModelStore::new(tenant_pool.clone());
    let tenant_a = TenantId::from_uuid(a);
    run_shared_contract(&store, tenant_a, TenantId::from_uuid(b));

    let (model, prepared) = transaction_model_and_input(tenant_a);
    let runtime = eghil_models::ModelRuntime::new(model.clone());
    let mut session = store
        .begin_transaction(Some(tenant_a))
        .await
        .expect("begin PostgreSQL model session");
    let inserted = session
        .insert(&model, &prepared)
        .await
        .expect("transactional PostgreSQL insert");
    let id: Uuid = inserted["id"]
        .as_str()
        .expect("UUID id")
        .parse()
        .expect("valid UUID");
    let locked = session
        .find_for_update(&model, id, Some(tenant_a), false)
        .await
        .expect("locked transactional read")
        .expect("inserted row visible in transaction");
    // A second independent transaction must block until the first session
    // commits; this is the live proof that the SELECT lock outlives the method.
    let mut contender = store
        .begin_transaction(Some(tenant_a))
        .await
        .expect("begin competing model session");
    let contender_result = tokio::time::timeout(
        Duration::from_millis(150),
        contender.find_for_update(&model, id, Some(tenant_a), false),
    )
    .await;
    assert!(
        contender_result.is_err(),
        "row lock was released before transaction commit"
    );
    contender
        .rollback()
        .await
        .expect("rollback competing model session");
    let expected = locked
        .get("version")
        .and_then(Json::as_i64)
        .expect("version column");
    let mut changes = Record::new();
    changes.insert("patient".into(), json!("kf08-tx-updated"));
    let updated = session
        .update_locked(&model, id, Some(tenant_a), Some(expected), &changes)
        .await
        .expect("transactional compare-and-swap update")
        .expect("row updated");
    let _expected_after_update = updated
        .get("version")
        .and_then(Json::as_i64)
        .expect("incremented version");
    assert!(session
        .delete_locked(&model, id, Some(tenant_a))
        .await
        .expect("transactional soft delete"));
    session
        .commit()
        .await
        .expect("commit PostgreSQL model session");
    assert!(runtime
        .find(&store, id, Some(tenant_a))
        .expect("read after commit")
        .is_none());

    tenant_pool.close().await;
    platform.close().await;
}

#[cfg(feature = "mysql")]
#[tokio::test]
async fn mysql_adapter_runs_the_shared_modelstore_contract() {
    let Ok(url) = std::env::var("KELSON_TEST_MYSQL_URL") else {
        eprintln!("SKIP: KELSON_TEST_MYSQL_URL is not configured");
        return;
    };
    let root = workspace_root();
    let pool = adapters::database::mysql::create_pool(&url, 8)
        .await
        .expect("connect MySQL test pool");
    adapters::database::mysql::run_migrations(&pool, &root)
        .await
        .expect("apply MySQL migrations");
    let (a, b) = tenants();
    adapters::database::mysql::seed_tenant(&pool, a, &format!("kf08-{a}"), "KF08 A")
        .await
        .expect("seed tenant A");
    adapters::database::mysql::seed_tenant(&pool, b, &format!("kf08-{b}"), "KF08 B")
        .await
        .expect("seed tenant B");
    let store = adapters::database::mysql::MySqlModelStore::new(pool.clone());
    let tenant_a = TenantId::from_uuid(a);
    run_shared_contract(&store, tenant_a, TenantId::from_uuid(b));

    let (model, prepared) = transaction_model_and_input(tenant_a);
    let runtime = eghil_models::ModelRuntime::new(model.clone());
    let mut session = store
        .begin_transaction(Some(tenant_a))
        .await
        .expect("begin MySQL model session");
    let inserted = session
        .insert(&model, &prepared)
        .await
        .expect("transactional MySQL insert");
    let id: Uuid = inserted["id"]
        .as_str()
        .expect("UUID id")
        .parse()
        .expect("valid UUID");
    let locked = session
        .find_for_update(&model, id, Some(tenant_a), false)
        .await
        .expect("locked transactional read")
        .expect("inserted row visible in transaction");
    // A second independent transaction must block until the first session
    // commits; this is the live proof that the SELECT lock outlives the method.
    let mut contender = store
        .begin_transaction(Some(tenant_a))
        .await
        .expect("begin competing model session");
    let contender_result = tokio::time::timeout(
        Duration::from_millis(150),
        contender.find_for_update(&model, id, Some(tenant_a), false),
    )
    .await;
    assert!(
        contender_result.is_err(),
        "row lock was released before transaction commit"
    );
    contender
        .rollback()
        .await
        .expect("rollback competing model session");
    let expected = locked
        .get("version")
        .and_then(Json::as_i64)
        .expect("version column");
    let mut changes = Record::new();
    changes.insert("patient".into(), json!("kf08-tx-updated"));
    let updated = session
        .update_locked(&model, id, Some(tenant_a), Some(expected), &changes)
        .await
        .expect("transactional compare-and-swap update")
        .expect("row updated");
    let _expected_after_update = updated
        .get("version")
        .and_then(Json::as_i64)
        .expect("incremented version");
    assert!(session
        .delete_locked(&model, id, Some(tenant_a))
        .await
        .expect("transactional soft delete"));
    session.commit().await.expect("commit MySQL model session");
    assert!(runtime
        .find(&store, id, Some(tenant_a))
        .expect("read after commit")
        .is_none());
    pool.close().await;
}
