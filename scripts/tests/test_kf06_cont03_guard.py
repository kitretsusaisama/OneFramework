from pathlib import Path
import importlib.util

ROOT=Path(__file__).resolve().parents[2]
spec=importlib.util.spec_from_file_location("kf06_cont03_guard",ROOT/"scripts/kf06_cont03_guard.py")
module=importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

def test_kf06_cont03_source_contract():
    result=module.run_checks(ROOT)
    assert result["checks"]["failed"] == 0, result["checks"]["results"]


def test_kf06_cont03_does_not_claim_runtime_acceptance():
    result=module.run_checks(ROOT)
    assert result["status"] == "SOURCE_CONFORMANCE_ONLY"
    assert result["runtime_gates"]["rust_build"] == "NOT_RUN_TOOLCHAIN_UNAVAILABLE"
