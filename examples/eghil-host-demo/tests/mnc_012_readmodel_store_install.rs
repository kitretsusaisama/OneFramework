//! MNC-012's third fix, seam level (no database): the SQL read-model store
//! is INSTALLED, not dormant.
//!
//! `demo_read_models` is the one install decision every boot shares: a boot
//! that carries a SQL store hands THAT to the registry (the clinic-day page
//! then refreshes and reads through it), and a boot without one keeps the
//! in-memory demo projection -- the loud degrade `tracing::warn` names in
//! the boot log. The two stores are told apart BEHAVIOURALLY here, through
//! the same public seam the page itself uses (`registry.store(...)` plus a
//! def name): only the SQL store refuses a name outside its vetted set.
//!
//! The live half (`mnc_012_readmodel_page.rs`) proves the page answers from
//! the materialised table when the pool is real.

use std::sync::Arc;

use eghil_demo::mvvc_pages::{demo_read_models, DAILY_MODEL};
use eghil_models::readmodel::ReadModelDef;

/// A SQL store over a pool that never dials: the vetted-name gate runs
/// before any statement reaches a server, so no database is needed to prove
/// the install.
fn sql_store() -> Arc<dyn eghil_models::readmodel::ReadModelStore> {
    let pool =
        adapters::database::mysql::MySqlPool::connect_lazy("mysql://nobody@127.0.0.1:3306/nothing")
            .expect("lazy pool");
    Arc::new(adapters::database::mysql::MySqlReadModelStore::new(pool))
}

#[tokio::test]
async fn mnc_012_a_pool_backed_boot_installs_the_sql_store_not_the_demo_projection() {
    // Both a model backend AND a SQL store: the SQL store must win -- this
    // is exactly the production boot once `[database]` is configured.
    let registry = demo_read_models(
        Some(eghil_models::InMemoryModelStore::new()),
        Some(sql_store()),
    );
    let store = registry
        .store(DAILY_MODEL)
        .expect("a store installs for the report model");
    // Behavioural pin: only the SQL store refuses a name outside VETTED,
    // and it refuses BEFORE dialing (the lazy pool never connects).
    let unvetted = ReadModelDef::new("NotVetted", "anything", "prose");
    let error = store
        .refresh(&unvetted, None)
        .await
        .expect_err("the installed SQL store must refuse an unvetted name");
    assert!(
        error.public_message.contains("vetted"),
        "the registry did not hold the SQL store: {error}"
    );
}

#[tokio::test]
async fn mnc_012_a_poolless_boot_keeps_the_in_memory_projection() {
    let registry = demo_read_models(Some(eghil_models::InMemoryModelStore::new()), None);
    let store = registry
        .store(DAILY_MODEL)
        .expect("the degraded path still installs a store");
    // The demo store projects through the backend for ANY def name -- no
    // vetted-set refusal exists on this path (the contrast that proves the
    // first test was the SQL store).
    let def = ReadModelDef::new("NotVetted", "anything", "prose").source_model("Appointment");
    let tenant = eghil_foundation::TenantId::from_uuid(uuid::Uuid::new_v4());
    let result = store.refresh(&def, Some(tenant)).await;
    if let Err(error) = result {
        assert!(
            !error.public_message.contains("vetted"),
            "the in-memory demo store refused like the SQL store: {error}"
        );
    }
}

#[tokio::test]
async fn mnc_012_a_boot_with_no_store_at_all_keeps_the_declaration() {
    // No backend, no pool: the def still registers (the declaration is not
    // the store), and no store installs -- the page's honest refusal path
    // ("has no store in this boot"), never a fabricated row.
    let registry = demo_read_models(None, None);
    assert!(
        registry.get(DAILY_MODEL).is_some(),
        "the def always registers"
    );
    assert!(
        registry.store(DAILY_MODEL).is_none(),
        "a storeless boot must not install a store"
    );
}
