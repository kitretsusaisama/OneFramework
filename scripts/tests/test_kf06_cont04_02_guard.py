from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

from kf06_cont04_02_guard import run_checks  # noqa: E402


def test_kf06_cont04_02_source_conformance():
    report = run_checks(ROOT)
    assert report["checks"]["failed"] == 0, report["checks"]["results"]
    assert report["runtime_gates"]["rust_build"] == "NOT_RUN_TOOLCHAIN_UNAVAILABLE"
    assert report["runtime_gates"]["kf04_inbox_handoff_and_wakeup_repump"] == "SOURCE_IMPLEMENTED_CONT_04_03_RUNTIME_NOT_RUN"
