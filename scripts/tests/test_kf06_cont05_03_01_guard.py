from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from kf06_cont05_03_01_guard import run_checks  # noqa: E402


def test_kf06_cont05_03_01_source_contracts():
    report = run_checks(ROOT)
    assert report["checks"]["failed"] == 0, report["checks"]["results"]
