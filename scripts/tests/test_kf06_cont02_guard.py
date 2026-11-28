from pathlib import Path

from scripts.kf06_cont02_guard import run_checks


def test_kf06_cont02_source_conformance():
    root = Path(__file__).resolve().parents[2]
    report = run_checks(root)
    assert report["checks_passed"] == report["checks_total"], report["checks"]
    assert report["runtime_status"] == "NOT_RUN"
    assert report["status"] == "SOURCE_PASS_RUNTIME_NOT_RUN"


def test_kf06_cont02_keeps_production_acceptance_blocked():
    root = Path(__file__).resolve().parents[2]
    report = run_checks(root)
    assert any("do not compile Rust" in limitation for limitation in report["limitations"])
    assert any("not production accepted" in limitation for limitation in report["limitations"])
