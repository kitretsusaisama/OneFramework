"""Static release guards for KF08 persistence repairs.

These tests validate source invariants and migration packaging only. They do
NOT replace Rust compilation or live PostgreSQL/MySQL conformance tests.
"""
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[2]


def source(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")


def test_manifest_is_authoritative_and_all_pair_files_are_referenced():
    manifest_path = ROOT / "database/migrations-pairs/manifest.toml"
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    assert manifest["schema_version"] == 1
    entries = manifest["migration"]
    names = [entry["name"] for entry in entries]
    assert len(entries) == len(names) >= 45
    assert len(names) == len(set(names))
    allowlist = set(manifest["allowlist_irreversible"]["migrations"])
    assert len(allowlist) == 24
    assert len(set(names) & allowlist) == len(allowlist)
    active_entries = [entry for entry in entries if entry["name"] not in allowlist]
    assert len(active_entries) > 0
    assert sum("mysql_up" in entry for entry in entries) == len(active_entries)
    for entry in entries:
        assert (manifest_path.parent / entry["up"]).is_file()
        assert (manifest_path.parent / entry["down"]).is_file()
        assert ("mysql_up" in entry) == ("mysql_down" in entry)
        if "mysql_up" in entry:
            assert (manifest_path.parent / entry["mysql_up"]).is_file()
            assert (manifest_path.parent / entry["mysql_down"]).is_file()


def test_both_runtime_scanners_use_the_shared_dialect_resolver():
    pg = source("crates/adapters/src/database/postgres/pairs.rs")
    my = source("crates/adapters/src/database/mysql/pairs.rs")
    assert "pair_manifest::scan" in pg
    assert "MigrationDialect::Postgres" in pg
    assert "pair_manifest::scan" in my
    assert "MigrationDialect::MySql" in my


def test_manifest_resolver_rejects_unreferenced_and_unsafe_files():
    resolver = source("crates/adapters/src/database/pair_manifest.rs")
    assert "toml::from_str" in resolver
    assert "path.components().count() != 1" in resolver
    assert "path.is_symlink()" in resolver
    assert "not referenced by" in resolver
    assert "checksum_sha256" in resolver


def test_raw_query_surface_is_bounded_and_single_source_only():
    select = source("platform/eghil-query/src/select.rs")
    assert "pub fn is_single_source_read" in select
    assert "self.joins.is_empty()" in select
    assert "self.ctes.is_empty()" in select
    assert "self.from_exprs.is_empty()" in select
    assert "self.unions.is_empty()" in select
    assert "self.expr_projections.is_empty()" in select
    assert "self.expr_conditions.is_empty()" in select
    assert "pub fn limit_at_most" in select
    for driver in ("postgres", "mysql"):
        store = source(f"crates/adapters/src/database/{driver}/modelstore.rs")
        assert "MAX_RAW_QUERY_ROWS: u64 = 500" in store
        assert "MAX_RAW_QUERY_OFFSET: u64 = 10_000" in store
        assert "is_single_source_read()" in store
        assert "limit_at_most(MAX_RAW_QUERY_ROWS)" in store


def test_postgres_orm_sets_transaction_local_rls_context():
    pg = source("crates/adapters/src/database/postgres/modelstore.rs")
    assert "set_config('eghil.tenant_id', $1, true)" in pg
    assert "pub async fn begin_transaction" in pg
    assert "pub struct PgModelTransaction" in pg
    assert "pub async fn find_for_update" in pg
    assert "pub async fn update_locked" in pg
    assert "fetch_optional(&mut **self.transaction()?)" in pg


def test_mysql_orm_has_a_transaction_bound_lock_and_update_session():
    mysql = source("crates/adapters/src/database/mysql/modelstore.rs")
    assert "pub async fn begin_transaction" in mysql
    assert "pub struct MySqlModelTransaction" in mysql
    assert "pub async fn find_for_update" in mysql
    assert "pub async fn update_locked" in mysql
    assert "fetch_optional(&mut **self.transaction()?)" in mysql
    assert "expected_version" in mysql


def test_mysql_upsert_does_not_use_ambiguous_duplicate_key_update():
    mysql = source("crates/adapters/src/database/mysql/modelstore.rs")
    start = mysql.index("    fn upsert(")
    end = mysql.index("    fn aggregate(", start)
    upsert = mysql[start:end]
    assert ".lock_for_update()" in upsert
    assert "ON DUPLICATE KEY UPDATE" not in upsert
    assert ".on_conflict(" not in upsert
    assert "for attempt in 0..3" in upsert


def test_mysql_online_migration_fails_closed_without_copy_fallback():
    online = source("crates/adapters/src/database/mysql/online.rs")
    assert "apply_online" in online
    assert "ALGORITHM=INSTANT" in online
    assert "shadow-copy migration is disabled" in online
    assert "copy_rows" not in online
    assert "RENAME TABLE" not in online


def test_mysql_pool_sets_bounded_select_and_lock_wait_defaults():
    mysql = source("crates/adapters/src/database/mysql/mod.rs")
    assert "SET SESSION max_execution_time = 30000" in mysql
    assert "SET SESSION innodb_lock_wait_timeout = 30" in mysql
    assert "universal deadline" in mysql


def test_migration_checksums_fail_closed_for_legacy_or_missing_history():
    for driver in ("postgres", "mysql"):
        pairs = source(f"crates/adapters/src/database/{driver}/pairs.rs")
        assert "legacy applied migration without a recorded checksum" in pairs
        assert "applied but its dialect pair is missing" in pairs
        assert "checksum drift" in pairs


def test_mysql_ddl_attempt_journal_blocks_ambiguous_restart():
    mysql = source("crates/adapters/src/database/mysql/pairs.rs")
    assert "CREATE TABLE IF NOT EXISTS eghil_migration_attempts" in mysql
    assert "verify_no_incomplete_attempts" in mysql
    assert "state IN ('started', 'failed')" in mysql
    assert "automatic migration is blocked" in mysql
    assert "UPDATE eghil_migration_attempts SET state = 'completed'" in mysql
    assert "start_attempt(&mut conn" in mysql


def test_mysql_versioned_transaction_update_detects_cas_miss():
    mysql = source("crates/adapters/src/database/mysql/modelstore.rs")
    assert "let write_result = bind_params" in mysql
    assert "model.version_column.is_some() && write_result.rows_affected() == 0" in mysql
    assert "self.identity_map.remove(&(model.name.clone(), model.table.clone(), id))" in mysql


def test_legacy_find_for_update_does_not_claim_a_lock_past_return():
    for driver in ("postgres", "mysql"):
        store = source(f"crates/adapters/src/database/{driver}/modelstore.rs")
        impl = store[store.index("impl ModelStore for "):]
        start = impl.index("    fn find_for_update(")
        end = impl.index("    fn insert_or_ignore(", start)
        method = impl[start:end]
        assert "lock_for_update" not in method
        assert "transaction-bound model session" in method


def test_raw_single_source_gate_rejects_raw_order_expressions():
    select = source("platform/eghil-query/src/select.rs")
    assert "&& self.expr_order.is_empty()" in select


def test_mysql_instant_ddl_parser_rejects_statement_injection():
    online = source("crates/adapters/src/database/mysql/online.rs")
    assert "fn take_ddl_word" in online
    assert "ALLOWED_TYPES" in online
    assert "';' => return false" in online or "'`' | '#' | ';' => return false" in online
    assert "',' if depth == 0 => return false" in online
    assert "DROP COLUMN tenant_id" in online


def test_manifest_rejects_empty_malformed_and_symlinked_authority_files():
    resolver = source("crates/adapters/src/database/pair_manifest.rs")
    assert "entries.is_empty()" in resolver
    assert "manifest_path.is_symlink()" in resolver
    assert "mysql_up must be a string" in resolver
    assert "mysql_down must be a string" in resolver
    assert "unknown field" in resolver


def test_mysql_upgrade_path_cannot_bypass_attempt_and_checksum_ledgers():
    upgrade = source("crates/adapters/src/database/mysql/upgrade.rs")
    assert "verify_no_incomplete_attempts" in upgrade
    assert "verify_recorded_checksums" in upgrade
    assert "start_attempt" in upgrade
    assert "mark_attempt_failed" in upgrade
    assert "complete_up_attempt" in upgrade
    assert "upgrade_pairs_held" in upgrade
    mysql_mod = source("crates/adapters/src/database/mysql/mod.rs")
    assert "upgrade::prepare_ordered_run(conn, &all_pair_migrations).await?" in mysql_mod
    assert "upgrade::upgrade_pairs_selected_held(conn, std::slice::from_ref(&pair), &all_pair_migrations, Some(pair_batch))" in mysql_mod


def test_mysql_upgrade_lock_is_reacquired_after_waiting_for_previous_owner():
    mysql = source("crates/adapters/src/database/mysql/mod.rs")
    wait = mysql.index("if !wait_for_lock_release")
    reacquire = mysql.index("acquire_migration_lock(&mut *conn).await?", wait)
    run = mysql.index("run_migrations_held(&mut *conn, root).await", reacquire)
    assert wait < reacquire < run


def test_schema_readiness_propagates_storage_errors_and_authenticates_pair_checksums():
    for driver in ("postgres", "mysql"):
        upgrade = source(f"crates/adapters/src/database/{driver}/upgrade.rs")
        assert "fn is_missing_table" in upgrade
        assert "schema state: read" in upgrade
        assert "verify_recorded_checksums" in upgrade
        assert "schema state: verify pair history" in upgrade
        assert ".unwrap_or_default()" not in upgrade
        assert "if let Ok(rows)" not in upgrade


def test_mysql_rollback_authenticates_all_selected_pairs_before_first_down_ddl():
    mysql = source("crates/adapters/src/database/mysql/pairs.rs")
    preflight = mysql.index("// Authenticate the complete rollback batch")
    loop = mysql.index("for name in &order", preflight)
    down = mysql.index("sqlx::raw_sql(&pair.down_sql)", loop)
    assert preflight < loop < down


def test_mysql_online_instant_report_does_not_claim_shadow_swap():
    online = source("crates/adapters/src/database/mysql/online.rs")
    assert "swapped: false" in online
    assert "ALGORITHM=INSTANT" in online
    upgrade = source("crates/adapters/src/database/mysql/upgrade.rs")
    assert "primary_key_of(conn" not in upgrade


def test_runtime_partitions_legacy_singles_from_reversible_pair_migrations():
    manifest = tomllib.loads((ROOT / "database/migrations-pairs/manifest.toml").read_text(encoding="utf-8"))
    pair_names = {entry["name"] for entry in manifest["migration"]}
    irreversible = set(manifest["allowlist_irreversible"]["migrations"])
    reversible = pair_names - irreversible
    active_entries = [entry for entry in manifest["migration"] if entry["name"] not in irreversible]
    assert len(reversible) == len(active_entries) > 0
    assert len(irreversible) == len(manifest["allowlist_irreversible"]["migrations"]) == 24
    assert all(entry.get("mysql_up") and entry.get("mysql_down") for entry in active_entries)
    for driver in ("postgres", "mysql"):
        module = source(f"crates/adapters/src/database/{driver}/mod.rs")
        assert "active_pair_versions(root)" in module
        assert "filter_pair_owned_migrations" in module
        assert "!pair_versions.contains(&migration.version)" in module
    resolver = source("crates/adapters/src/database/pair_manifest.rs")
    assert "allowlist_irreversible" in resolver
    assert "Declared irreversible" in resolver
    assert "legacy irreversible migration" in resolver


def test_all_active_pair_migrations_have_explicit_mysql_dialect_files():
    manifest_path = ROOT / "database/migrations-pairs/manifest.toml"
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    allowlist = set(manifest["allowlist_irreversible"]["migrations"])
    active = [entry for entry in manifest["migration"] if entry["name"] not in allowlist]
    assert len(active) > 0
    assert len(active) == sum(bool(entry.get("mysql_up") and entry.get("mysql_down")) for entry in active)
    for entry in active:
        assert entry.get("mysql_up") and entry.get("mysql_down"), entry["name"]
        for key in ("up", "down", "mysql_up", "mysql_down"):
            assert (manifest_path.parent / entry[key]).is_file(), (entry["name"], key)


def test_sqlx_pair_transition_is_checksum_authenticated_and_rollback_safe():
    for driver in ("postgres", "mysql"):
        pairs = source(f"crates/adapters/src/database/{driver}/pairs.rs")
        assert "Sha384" in pairs
        assert "_sqlx_migrations" in pairs
        assert "success" in pairs
        assert "source_checksum_sha384" in pairs
        assert "rolled_back" in pairs
        assert "reapplied" in pairs
        assert "pair ledger is missing but adoption state" in pairs
    mysql_upgrade = source("crates/adapters/src/database/mysql/upgrade.rs")
    assert "adopt_sqlx_pairs" in mysql_upgrade


def test_dialect_pair_up_files_match_the_sqlx_owned_migration_bytes():
    manifest_path = ROOT / "database/migrations-pairs/manifest.toml"
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    allowlist = set(manifest["allowlist_irreversible"]["migrations"])
    for entry in manifest["migration"]:
        if entry["name"] in allowlist:
            continue
        name = entry["name"]
        pg_source = ROOT / "database/migrations" / f"{name}.sql"
        mysql_source = ROOT / "database/migrations-mysql" / f"{name}.sql"
        pg_pair = manifest_path.parent / entry["up"]
        mysql_pair = manifest_path.parent / entry["mysql_up"]
        assert pg_source.read_bytes() == pg_pair.read_bytes(), name
        assert mysql_source.read_bytes() == mysql_pair.read_bytes(), name


def test_xtask_pair_gate_understands_mysql_pair_suffixes_and_manifest_ownership():
    gate = source("xtask/src/db_gates.rs")
    assert "MigrationManifestEntry" in gate
    assert "mysql_up: Option<String>" in gate
    assert "mysql.down.sql" in gate
    assert "let mut mysql_ups" in gate
    assert "expected_mysql" in gate


def test_postgres_and_mysql_transaction_sessions_cover_insert_lock_update_delete():
    for driver in ("postgres", "mysql"):
        store = source(f"crates/adapters/src/database/{driver}/modelstore.rs")
        session_start = store.index("pub struct PgModelTransaction") if driver == "postgres" else store.index("pub struct MySqlModelTransaction")
        session_end = store.index("impl ModelStore for ", session_start)
        session = store[session_start:session_end]
        for method in ("find_for_update", "insert", "update_locked", "delete_locked", "commit", "rollback"):
            assert f"pub async fn {method}" in session, (driver, method)
        assert "identity_map" in session
        assert "insert tenant does not match model transaction tenant" in session


def test_migration_orchestrators_interleave_sqlx_and_pair_versions_without_reordering():
    for driver in ("postgres", "mysql"):
        module = source(f"crates/adapters/src/database/{driver}/mod.rs")
        assert "enum Event" in module
        assert "Event::Single" in module
        assert "Event::Pair" in module
        assert "events.sort_by_key(|(version, _)| *version)" in module
        assert "duplicate migration version" in module
    pg_pairs = source("crates/adapters/src/database/postgres/pairs.rs")
    my_upgrade = source("crates/adapters/src/database/mysql/upgrade.rs")
    assert "pub async fn apply_selected" in pg_pairs
    assert "all_scanned" in pg_pairs
    assert "upgrade_pairs_selected_held" in my_upgrade
    assert "all_scanned" in my_upgrade



def test_ordered_migration_run_reserves_one_pair_batch_for_all_new_pairs():
    pg = source("crates/adapters/src/database/postgres/mod.rs")
    mysql = source("crates/adapters/src/database/mysql/mod.rs")
    pg_pairs = source("crates/adapters/src/database/postgres/pairs.rs")
    mysql_upgrade = source("crates/adapters/src/database/mysql/upgrade.rs")
    for module, prepare, apply in (
        (pg, "pairs::prepare_ordered_run(conn, &all_pair_migrations).await?", "Some(pair_batch)"),
        (mysql, "upgrade::prepare_ordered_run(conn, &all_pair_migrations).await?", "Some(pair_batch)"),
    ):
        assert prepare in module
        assert apply in module
    assert "batch_override: Option<i32>" in pg_pairs
    assert "batch_override: Option<i32>" in mysql_upgrade
    assert "migration batch override must be positive" in pg_pairs
    assert "migration batch override must be positive" in mysql_upgrade

def test_manifest_rejects_duplicate_numeric_versions_even_with_distinct_names():
    resolver = source("crates/adapters/src/database/pair_manifest.rs")
    assert "let mut logical_versions = BTreeSet::new()" in resolver
    assert "duplicate numeric migration version" in resolver
    assert "timestamp must fit SQLx i64 version" in resolver


def test_runtime_scanner_validates_both_engine_variants_on_every_boot():
    resolver = source("crates/adapters/src/database/pair_manifest.rs")
    assert "Validate every declared dialect variant" in resolver
    assert "empty PostgreSQL up/down SQL" in resolver
    assert "empty MySQL up/down SQL" in resolver


def test_live_adapter_conformance_lanes_cover_both_sql_stores_and_transaction_sessions():
    tests = source("crates/adapters/tests/kf08_sql_adapter_conformance.rs")
    for marker in (
        "EGHIL_TEST_POSTGRES_PLATFORM_URL",
        "EGHIL_TEST_POSTGRES_TENANT_URL",
        "EGHIL_TEST_MYSQL_URL",
        "postgres_adapter_runs_the_shared_modelstore_contract",
        "mysql_adapter_runs_the_shared_modelstore_contract",
        "run_shared_contract(&store",
        "session.find_for_update",
        "session.update_locked",
        "session.delete_locked",
    ):
        assert marker in tests


def test_pair_rollback_refuses_to_cross_later_forward_only_sqlx_migrations():
    pg = source("crates/adapters/src/database/postgres/pairs.rs")
    my = source("crates/adapters/src/database/mysql/pairs.rs")
    for driver, text in (("postgres", pg), ("mysql", my)):
        assert "rollback_floor" in text, driver
        assert "pair_versions" in text, driver
        assert "later forward-only SQLx migration" in text, driver
        assert "Use a reviewed restore/rebuild plan" in text, driver
    assert "to_regclass('_sqlx_migrations')" in pg
    assert "information_schema.tables" in my


def test_transactional_insert_establishes_session_lock_authority():
    for driver, struct_name in (("postgres", "PgModelTransaction"), ("mysql", "MySqlModelTransaction")):
        text = source(f"crates/adapters/src/database/{driver}/modelstore.rs")
        start = text.index(f"impl {struct_name}")
        end = text.index("impl ModelStore for ", start)
        session = text[start:end]
        insert_start = session.index("pub async fn insert(")
        insert_end = session.index("pub async fn delete_locked(", insert_start)
        insert = session[insert_start:insert_end]
        assert "self.locked_rows.insert((model.table.clone(), id))" in insert, driver
        assert "self.identity_map.insert" in insert, driver


def test_migration_docs_do_not_claim_unsafe_mysql_shadow_copy_is_enabled():
    upgrade = source("crates/adapters/src/database/mysql/upgrade.rs")
    guarded = source("crates/adapters/src/database/mysql/guarded.rs")
    online = source("crates/adapters/src/database/mysql/online.rs")
    assert "no shadow-copy fallback" in upgrade
    assert "fail closed until a" in guarded
    assert "shadow-copy migration is disabled" in online


def test_generic_mysql_upsert_builder_refuses_unsupported_conflict_target_semantics():
    dialect = source("platform/eghil-query/src/dialect.rs")
    insert = source("platform/eghil-query/src/insert.rs")
    assert "pub unsupported: Option<String>" in dialect
    assert "MySQL cannot guarantee an explicit upsert conflict target" in dialect
    assert "if let Some(reason) = rendered.unsupported" in insert
    assert "mysql_upsert_do_update_fails_closed_when_target_cannot_be_honored" in insert
    mysql_impl = dialect.split("impl Dialect for MySqlDialect", 1)[1].split("/// The Postgres dialect", 1)[0]
    assert 'clause: Some(format!("ON DUPLICATE KEY UPDATE' not in mysql_impl


def test_migration_manifest_is_closed_world_at_root_and_directory_level():
    resolver = source("crates/adapters/src/database/pair_manifest.rs")
    assert '"schema_version" | "migration" | "allowlist_irreversible"' in resolver
    assert 'unknown top-level field' in resolver
    assert 'migration directory file' in resolver
    assert 'rejects_any_unmanifested_directory_file' in resolver


def test_pair_rollback_adopts_legacy_sqlx_rows_and_preserves_later_pair_dependencies():
    for driver in ("postgres", "mysql"):
        pairs = source(f"crates/adapters/src/database/{driver}/pairs.rs")
        rollback_start = pairs.index("pub async fn rollback<")
        rollback_section = pairs[rollback_start:]
        assert "adopt_sqlx_pairs(&mut *conn, &scanned, &initial_applied).await?" in rollback_section, driver
        assert "rollback_names" in rollback_section, driver
        assert "later pair migration" in rollback_section, driver
