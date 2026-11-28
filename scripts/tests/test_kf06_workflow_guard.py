from pathlib import Path

from scripts.kf06_workflow_guard import run_checks


def test_kf06_cont01_source_conformance():
    root = Path(__file__).resolve().parents[2]
    report = run_checks(root)
    assert report["checks_passed"] == report["checks_total"], report["checks"]
    assert report["runtime_status"] == "NOT_RUN"
    assert report["status"] == "SOURCE_PASS_RUNTIME_NOT_RUN"


def test_kf06_contract_prohibits_exactly_once_claims():
    root = Path(__file__).resolve().parents[2]
    contract = (root / "conformance/kf06/acceptance-contract.json").read_text(encoding="utf-8")
    assert "does not guarantee exactly-once side effects" in contract
    assert "not production accepted" in contract
