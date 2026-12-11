from pathlib import Path
import shutil

from scripts.kf06_cont05_04_02_02_01_guard import run_checks

ROOT = Path(__file__).resolve().parents[2]


def test_kf06_cont05_04_02_02_01_source_conformance_passes():
    report = run_checks(ROOT)
    assert report["increment"] == "CONT-05-04-02-02-01+02"
    assert report["checks"]["failed"] == 0, report["checks"]["results"]
    assert report["runtime_gates"]["production_release_acceptance"] == "BLOCKED"
    assert report["runtime_gates"]["postgres_mysql_atomic_commit_store_adapters"] == "IMPLEMENTED_SOURCE_NOT_RUN"


def test_guard_detects_missing_mysql_source_store(tmp_path):
    for rel in [
        "crates/platform-services/src/workflows/operator_recovery_handlers.rs",
        "crates/platform-services/src/workflows/operator_recovery_execution.rs",
        "crates/platform-services/src/workflows/mod.rs",
        "crates/adapters/src/database/postgres/workflow_storage/operator_recovery.rs",
        "crates/adapters/src/database/mysql/workflow_storage/operator_recovery.rs",
        "crates/adapters/src/database/postgres/workflow_storage/operator_recovery/commit.rs",
        "crates/adapters/src/database/mysql/workflow_storage/operator_recovery/commit.rs",
        "crates/adapters/src/database/recovery_commit.rs",
        "examples/eghil-host-worker/src/main.rs",
        "BACKLOG.md",
        "docs/engineering/KF06_CONT05_04_02_02_01_OPERATION_HANDLERS.md",
        "docs/engineering/KF06_CONT05_04_02_02_01_QUALIFICATION.md",
        "docs/runbooks/KF06_RECOVERY_OPERATION_HANDLERS.md",
    ]:
        source = ROOT / rel
        target = tmp_path / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)
    mysql = tmp_path / "crates/adapters/src/database/mysql/workflow_storage/operator_recovery.rs"
    mysql.write_text(mysql.read_text().replace(
        "impl WorkflowRecoverySourceStore for MySqlWorkflowStorage",
        "impl MissingSourceStore for MySqlWorkflowStorage",
    ))
    report = run_checks(tmp_path)
    assert not report["checks"]["results"]["mysql_event_source_read_uses_all_scope_keys"]
