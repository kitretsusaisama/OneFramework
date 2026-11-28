import json
from pathlib import Path
import subprocess
import sys
import unittest


class Kf05CoordinationGuardTests(unittest.TestCase):
    def test_cont01_source_contract_passes_without_claiming_runtime_acceptance(self):
        root = Path(__file__).resolve().parents[2]
        completed = subprocess.run(
            [sys.executable, str(root / "scripts/kf05_coordination_guard.py")],
            cwd=root,
            check=False,
            capture_output=True,
            text=True,
        )
        self.assertEqual(completed.returncode, 0, completed.stderr + completed.stdout)
        report = json.loads(completed.stdout)
        self.assertEqual(report["status"], "SOURCE_PASS")
        self.assertEqual(report["checks_passed"], report["checks_total"])
        self.assertTrue(any("do not prove Rust compilation" in item for item in report["limitations"]))


if __name__ == "__main__":
    unittest.main()
