from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from kf06_cont05_03_02_01_guard import run_checks  # noqa: E402


def test_kf06_cont05_03_02_01_source_contracts():
    report = run_checks(ROOT)
    assert report["checks"]["failed"] == 0, report["checks"]["results"]


def test_kf06_cont05_03_02_01_runtime_gates_are_not_misreported_as_complete():
    report = run_checks(ROOT)
    assert report["runtime_gates"]["rust_build_rustfmt_clippy_tokio"] == "NOT_RUN_TOOLCHAIN_UNAVAILABLE"
    assert report["runtime_gates"]["durable_event_wait_registration_and_signal_matching"] == "DEFERRED_TO_CONT05_03_02_02"
    assert report["runtime_gates"]["production_release_acceptance"] == "BLOCKED"
