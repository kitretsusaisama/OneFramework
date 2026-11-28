from pathlib import Path

from scripts.kf06_cont05_03_02_02_guard import run_checks

ROOT = Path(__file__).resolve().parents[2]


def test_kf06_cont05_03_02_02_source_conformance_passes():
    report = run_checks(ROOT)
    assert report["increment"] == "CONT-05-03-02-02"
    assert report["checks"]["failed"] == 0, report["checks"]["results"]
    assert report["runtime_gates"]["production_release_acceptance"] == "BLOCKED"


def test_kf06_cont05_03_02_02_guard_detects_lock_order_regression(tmp_path):
    # Copy only the files needed by the guard, then deliberately remove the timer-before-wait
    # ordering marker from the PostgreSQL adapter. The guard must fail closed.
    import shutil

    for rel in [
        "crates/platform-services/src/workflows/contracts.rs",
        "crates/platform-services/src/workflows/event_wait_ops.rs",
        "crates/platform-services/src/workflows/mod.rs",
        "crates/platform-services/src/lib.rs",
        "crates/adapters/src/database/postgres/workflow_storage.rs",
        "crates/adapters/src/database/mysql/workflow_storage.rs",
        "BACKLOG.md",
        "docs/engineering/KF06_CONT05_03_02_02_EVENT_WAIT_SIGNAL_OPERATIONS.md",
        "docs/engineering/KF06_CONT05_03_02_02_QUALIFICATION.md",
        "docs/runbooks/KF06_EVENT_WAIT_OPERATIONS.md",
        "database/migrations-pairs/manifest.toml",
        "database/migrations-pairs/20261121000010_kf06_event_wait_signals.up.sql",
        "database/migrations-pairs/20261121000010_kf06_event_wait_signals.down.sql",
        "database/migrations-pairs/20261121000010_kf06_event_wait_signals.mysql.up.sql",
        "database/migrations-pairs/20261121000010_kf06_event_wait_signals.mysql.down.sql",
        "database/migrations/20261121000010_kf06_event_wait_signals.sql",
        "database/migrations-mysql/20261121000010_kf06_event_wait_signals.sql",
    ]:
        source = ROOT / rel
        target = tmp_path / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source, target)
    pg_path = tmp_path / "crates/adapters/src/database/postgres/workflow_storage.rs"
    source = pg_path.read_text(encoding="utf-8")
    source = source.replace("// Global lock order for signal/timeout races is instance -> timer -> wait.", "// marker intentionally removed")
    pg_path.write_text(source, encoding="utf-8")
    report = run_checks(tmp_path)
    assert report["checks"]["results"]["postgres_signal_timeout_wait_lock_order_is_instance_timer_wait"] is False
