from __future__ import annotations

import csv
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from p0_package_evidence import build_inventory, dependency_rows


class PackageEvidenceDependencyParserTests(unittest.TestCase):
    def test_target_specific_package_override_resolves_real_package_name(self):
        manifest = {
            "target": {
                "cfg(unix)": {
                    "dependencies": {
                        "contracts_alias": {
                            "package": "keel-contracts",
                            "version": "1",
                        }
                    }
                }
            }
        }

        rows = dependency_rows(manifest)

        self.assertEqual(
            rows,
            [(
                "contracts_alias",
                "keel-contracts",
                "normal",
                False,
                "target.cfg(unix).dependencies",
            )],
        )

    def test_optional_target_specific_dependency_is_preserved(self):
        manifest = {
            "target": {
                "cfg(windows)": {
                    "build-dependencies": {
                        "platform_probe": {
                            "package": "keel-platform-probe",
                            "version": "2",
                            "optional": True,
                        }
                    }
                }
            }
        }

        rows = dependency_rows(manifest)

        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0][0:4], (
            "platform_probe",
            "keel-platform-probe",
            "build",
            True,
        ))
        self.assertEqual(rows[0][4], "target.cfg(windows).build-dependencies")

    def test_plain_dependency_and_workspace_alias_are_not_rewritten(self):
        manifest = {
            "dependencies": {
                "serde": "1",
                "local_contract": {"workspace": True},
            }
        }

        rows = dependency_rows(manifest)

        self.assertEqual(rows, [
            ("serde", "serde", "normal", False, "dependencies"),
            ("local_contract", "local_contract", "normal", False, "dependencies"),
        ])

    def test_workspace_dependency_alias_resolves_package_override(self):
        manifest = {
            "dependencies": {
                "contracts_alias": {"workspace": True},
            }
        }
        workspace_dependencies = {
            "contracts_alias": {
                "package": "keel-contracts",
                "version": "1",
            }
        }

        rows = dependency_rows(manifest, workspace_dependencies=workspace_dependencies)

        self.assertEqual(rows, [(
            "contracts_alias",
            "keel-contracts",
            "normal",
            False,
            "dependencies",
        )])

    def test_nested_dependency_like_metadata_is_not_misclassified(self):
        manifest = {
            "package": {
                "metadata": {
                    "dependencies": {"not_a_cargo_dependency": {"package": "fake"}}
                }
            }
        }

        self.assertEqual(dependency_rows(manifest), [])


REGISTER_HEADER = [
    "package_name",
    "workspace_member_path",
    "topology_class",
    "proposed_ownership_domain",
    "accountable_owner",
    "owner_approval_state",
    "canonicality",
    "canonicality_approval_state",
    "target_disposition",
]


class PackageEvidenceGovernanceStateTests(unittest.TestCase):
    """RF08-003: the inventory must *preserve* governance states, never approve them.

    The generator's own docstring says it "deliberately does not assign owners or
    approve package dispositions". The five parser tests above cover dependency
    resolution; none covered that promise. These do.
    """

    def setUp(self):
        self._temp = tempfile.TemporaryDirectory(prefix="p0-evidence-")
        self.root = Path(self._temp.name)
        (self.root / "docs/architecture/constitution/v2").mkdir(parents=True)

    def tearDown(self):
        self._temp.cleanup()

    def _write_register(self, rows):
        path = self.root / "docs/architecture/constitution/v2/package-ownership.csv"
        with path.open("w", newline="", encoding="utf-8") as stream:
            writer = csv.writer(stream)
            writer.writerow(REGISTER_HEADER)
            writer.writerows(rows)

    def _package(self, report, name):
        return next(p for p in report["packages"] if p["package_name"] == name)

    def test_unassigned_and_unassessed_states_are_preserved_not_defaulted_to_approved(self):
        self._write_register([
            ["alpha", "crates/alpha", "kernel", "CORE", "UNASSIGNED",
             "NOT_APPROVED", "NOT_ASSESSED", "NOT_ASSESSED", "REVIEW_REQUIRED"],
        ])

        report = build_inventory(self.root)
        package = self._package(report, "alpha")

        # The inventory records the *open* state verbatim...
        self.assertEqual(package["owner_state"], "UNASSIGNED")
        self.assertEqual(package["owner_approval_state"], "NOT_APPROVED")
        self.assertEqual(package["canonicality"], "NOT_ASSESSED")
        self.assertEqual(package["canonicality_approval_state"], "NOT_ASSESSED")
        # ...and the roll-up counts it, so an unreviewed tree cannot look approved.
        self.assertEqual(report["unassigned_owners"], 1)
        self.assertEqual(report["unapproved_owners"], 1)
        self.assertEqual(report["unassessed_canonicality"], 1)

    def test_an_approved_row_is_reported_verbatim_and_not_flattened_to_a_default(self):
        # A guard that hard-coded NOT_ASSESSED everywhere would pass the test
        # above. This pins the other direction: a decided row survives as decided.
        self._write_register([
            ["beta", "crates/beta", "facade", "CORE", "team-core",
             "APPROVED", "CANONICAL", "APPROVED", "ACCEPTED"],
        ])

        report = build_inventory(self.root)
        package = self._package(report, "beta")

        self.assertEqual(package["owner_state"], "team-core")
        self.assertEqual(package["owner_approval_state"], "APPROVED")
        self.assertEqual(package["canonicality"], "CANONICAL")
        self.assertEqual(package["canonicality_approval_state"], "APPROVED")
        self.assertEqual(report["unassigned_owners"], 0)
        self.assertEqual(report["unapproved_owners"], 0)
        self.assertEqual(report["unassessed_canonicality"], 0)


if __name__ == "__main__":
    unittest.main()
