from pathlib import Path
import shutil

from scripts.kf06_cont05_04_02_01_guard import run_checks

ROOT = Path(__file__).resolve().parents[2]


def test_kf06_cont05_04_02_01_source_conformance_passes():
    report = run_checks(ROOT)
    assert report["increment"] == "CONT-05-04-02-01"
    assert report["checks"]["failed"] == 0, report["checks"]["results"]
    assert report["runtime_gates"]["production_release_acceptance"] == "BLOCKED"


def test_guard_detects_missing_attempt_history_table(tmp_path):
    for rel in [
        "crates/platform-services/src/workflows/operator_recovery_execution.rs",
        "crates/platform-services/src/workflows/mod.rs",
        "crates/adapters/src/database/postgres/workflow_storage/operator_recovery.rs",
        "crates/adapters/src/database/mysql/workflow_storage/operator_recovery.rs",
        "crates/adapters/src/database/postgres/fencing.rs",
        "crates/adapters/src/database/mysql/fencing.rs",
        "crates/adapters/src/database/postgres/workflow_storage.rs",
        "crates/adapters/src/database/mysql/workflow_storage.rs",
        "crates/platform-services/src/workflows/operator_recovery_ops.rs",
        "database/migrations-pairs/manifest.toml",
        "database/migrations-pairs/20261122000012_kf06_recovery_execution.up.sql",
        "database/migrations-pairs/20261122000012_kf06_recovery_execution.down.sql",
        "database/migrations-pairs/20261122000012_kf06_recovery_execution.mysql.up.sql",
        "database/migrations-pairs/20261122000012_kf06_recovery_execution.mysql.down.sql",
        "database/migrations/20261122000012_kf06_recovery_execution.sql",
        "database/migrations-mysql/20261122000012_kf06_recovery_execution.sql",
        "BACKLOG.md",
        "docs/engineering/KF06_CONT05_04_02_01_FENCED_EXECUTION_CLAIMS.md",
        "docs/engineering/KF06_CONT05_04_02_01_QUALIFICATION.md",
        "docs/runbooks/KF06_RECOVERY_EXECUTION.md",
    ]:
        source = ROOT / rel
        target = tmp_path / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)
    migration = tmp_path / "database/migrations-pairs/20261122000012_kf06_recovery_execution.up.sql"
    migration.write_text(migration.read_text().replace(
        "CREATE TABLE platform_workflow_recovery_execution_attempts (",
        "CREATE TABLE deleted_recovery_attempt_history (",
    ))
    report = run_checks(tmp_path)
    assert not report["checks"]["results"]["per_attempt_history_table_exists_in_both_migrations"]
