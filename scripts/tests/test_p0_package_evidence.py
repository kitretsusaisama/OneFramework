from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from p0_package_evidence import dependency_rows


class PackageEvidenceDependencyParserTests(unittest.TestCase):
    def test_target_specific_package_override_resolves_real_package_name(self):
        manifest = {
            "target": {
                "cfg(unix)": {
                    "dependencies": {
                        "contracts_alias": {
                            "package": "eghil-contracts",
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
                "eghil-contracts",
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
                            "package": "eghil-platform-probe",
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
            "eghil-platform-probe",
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
                "package": "eghil-contracts",
                "version": "1",
            }
        }

        rows = dependency_rows(manifest, workspace_dependencies=workspace_dependencies)

        self.assertEqual(rows, [(
            "contracts_alias",
            "eghil-contracts",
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


if __name__ == "__main__":
    unittest.main()
