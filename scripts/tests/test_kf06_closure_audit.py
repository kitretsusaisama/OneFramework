from __future__ import annotations

import importlib.util
import sys
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "kf06_closure_audit.py"
SPEC = importlib.util.spec_from_file_location("kf06_closure_audit", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
AUDIT = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = AUDIT
SPEC.loader.exec_module(AUDIT)

ROOT = Path(__file__).resolve().parents[2]


def test_audit_reports_restored_workspace_build_package_without_acceptance():
    report = AUDIT.audit_repository(ROOT)
    assert "crates/build" not in report["workspace_integrity"]["missing_members"]
    assert not any(row["path"] == "crates/build"
                   for row in report["workspace_integrity"]["missing_workspace_path_dependencies"])
    assert report["overall_status"] == "NOT_ACCEPTED_BLOCKED"


def test_audit_detects_both_recovery_commit_adapters_without_claiming_acceptance():
    report = AUDIT.audit_repository(ROOT)
    assert report["recovery_commit_store"]["trait_defined"] is True
    assert report["recovery_commit_store"]["postgres_implemented"] is True
    assert report["recovery_commit_store"]["mysql_implemented"] is True
    assert report["runtime_qualification"]["native_rust"] == "NOT_RUN"


def test_audit_preserves_runtime_gates_as_not_run():
    report = AUDIT.audit_repository(ROOT)
    assert report["runtime_qualification"]["native_rust"] == "NOT_RUN"
    assert report["runtime_qualification"]["postgresql_live"] == "NOT_RUN"
    assert report["runtime_qualification"]["multi_process_chaos"] == "NOT_RUN"
