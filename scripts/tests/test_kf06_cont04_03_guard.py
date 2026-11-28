from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

from kf06_cont04_03_guard import run_checks  # noqa: E402


def test_kf06_cont04_03_source_conformance():
    report = run_checks(ROOT)
    assert report["checks"]["failed"] == 0, report["checks"]["results"]
    assert report["runtime_gates"]["rust_build"] == "NOT_RUN_TOOLCHAIN_UNAVAILABLE"
    assert report["runtime_gates"]["production_release_acceptance"] == "BLOCKED"
