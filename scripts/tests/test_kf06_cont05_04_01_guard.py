from pathlib import Path

from scripts.kf06_cont05_04_01_guard import run_checks

ROOT = Path(__file__).resolve().parents[2]


def test_kf06_cont05_04_01_source_conformance_passes():
    report = run_checks(ROOT)
    assert report["increment"] == "CONT-05-04-01"
    assert report["checks"]["failed"] == 0, report["checks"]["results"]
    assert report["runtime_gates"]["production_release_acceptance"] == "BLOCKED"


def test_guard_detects_missing_action_parent_unique_composite(tmp_path):
    import shutil

    for rel in [
        "crates/platform-services/src/workflows/operator_recovery_ops.rs",
        "crates/platform-services/src/workflows/mod.rs",
        "crates/platform-services/src/lib.rs",
        "crates/adapters/src/database/postgres/workflow_storage/operator_recovery.rs",
        "crates/adapters/src/database/mysql/workflow_storage/operator_recovery.rs",
        "crates/adapters/src/database/postgres/workflow_storage.rs",
        "crates/adapters/src/database/mysql/workflow_storage.rs",
        "database/migrations-pairs/manifest.toml",
        "database/migrations-pairs/20261121000011_kf06_operator_recovery.up.sql",
        "database/migrations-pairs/20261121000011_kf06_operator_recovery.down.sql",
        "database/migrations-pairs/20261121000011_kf06_operator_recovery.mysql.up.sql",
        "database/migrations-pairs/20261121000011_kf06_operator_recovery.mysql.down.sql",
        "database/migrations/20261121000011_kf06_operator_recovery.sql",
        "database/migrations-mysql/20261121000011_kf06_operator_recovery.sql",
        "BACKLOG.md",
        "docs/engineering/KF06_CONT05_04_01_GOVERNED_OPERATOR_RECOVERY.md",
        "docs/engineering/KF06_CONT05_04_01_QUALIFICATION.md",
        "docs/runbooks/KF06_OPERATOR_RECOVERY.md",
    ]:
        src = ROOT / rel
        dst = tmp_path / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dst)

    my_sql = tmp_path / "database/migrations-pairs/20261121000011_kf06_operator_recovery.mysql.up.sql"
    my_sql.write_text(my_sql.read_text().replace(
        " UNIQUE KEY uq_kf06_recovery_action_instance(scope_kind,tenant_scope_id,instance_id,action_id),\n", ""
    ))
    pg_sql = tmp_path / "database/migrations-pairs/20261121000011_kf06_operator_recovery.up.sql"
    pg_sql.write_text(pg_sql.read_text().replace(
        "    UNIQUE (scope_kind, tenant_scope_id, instance_id, action_id),\n", ""
    ))

    report = run_checks(tmp_path)
    assert not report["checks"]["results"]["child_foreign_keys_reference_exact_unique_parent_composite"]
