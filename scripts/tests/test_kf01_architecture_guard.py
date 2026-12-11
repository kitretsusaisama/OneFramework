from __future__ import annotations

import csv
import importlib.util
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "kf01_architecture_guard.py"
SPEC = importlib.util.spec_from_file_location("kf01_architecture_guard", SCRIPT)
assert SPEC and SPEC.loader
MODULE = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = MODULE
SPEC.loader.exec_module(MODULE)


class Kf01ArchitectureGuardTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        (self.root / "crates/core").mkdir(parents=True)
        (self.root / "crates/app").mkdir(parents=True)
        (self.root / "Cargo.toml").write_text(
            '''[workspace]\nmembers = ["crates/core", "crates/app"]\n\n[workspace.dependencies]\ncore-api = { package = "core-lib", path = "crates/core" }\nserde = { version = "1" }\n''',
            encoding="utf-8",
        )
        policy_root = self.root / "docs/architecture/constitution/v2"
        policy_root.mkdir(parents=True, exist_ok=True)
        source_policy = Path(__file__).resolve().parents[2] / "docs/architecture/constitution/v2/architecture-policy.toml"
        policy_text = source_policy.read_text(encoding="utf-8")
        policy_data = tomllib.loads(policy_text)
        for source_path in policy_data["authorities"].values():
            target = self.root / source_path
            if target in {self.root / "Cargo.toml", self.root / "deps-policy.toml"}:
                continue
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text("test fixture\n", encoding="utf-8")
        (policy_root / "architecture-policy.toml").write_text(policy_text, encoding="utf-8")
        (self.root / "deps-policy.toml").write_text(
            '''[policy]\nexternal_cap = 3\n\n[allow."core-lib"]\nmember = "crates/core"\nclass = "foundation"\nexternals = []\nplatform = []\n\n[allow."app"]\nmember = "crates/app"\nclass = "application"\nexternals = ["serde"]\nplatform = ["core-api"]\n''',
            encoding="utf-8",
        )
        (self.root / "crates/core/Cargo.toml").write_text(
            '''[package]\nname = "core-lib"\nversion = "0.1.0"\n''', encoding="utf-8"
        )
        self.app_manifest = self.root / "crates/app/Cargo.toml"
        self.app_manifest.write_text(
            '''[package]\nname = "app"\nversion = "0.1.0"\n\n[dependencies]\ncore-api = { workspace = true }\nserde = { workspace = true }\n''',
            encoding="utf-8",
        )
        self.registry = self.root / "package-ownership.csv"
        self._write_registry()
        self.findings = self.root / "finding-disposition.csv"
        self._write_csv(self.findings, [
            {"finding_id": "TEST-001", "decision_state": "APPROVED", "owner": "Framework Architecture",
             "decision_reference": "ADR-TEST-001", "decision_approver": "Architecture Board"}
        ])
        self.exceptions = self.root / "transitional-edge-register.csv"
        self._write_csv(self.exceptions, [{
            "exception_id": "TEST-EXC-001", "from_package": "app",
            "from_path": "crates/app", "to_dependency": "core-api",
            "owner": "Framework Architecture", "expiry_phase": "KF-02", "expiry_basis": "test phase gate",
            "approval_state": "APPROVED", "state": "MIGRATION_TRACKED",
            "source_record": "test fixture", "removal_acceptance": "edge removed and tests pass",
            "approved_by": "Architecture Board", "approval_reference": "ADR-TEST-002", "approved_at": "2026-11-19",
        }])

    def tearDown(self) -> None:
        self.tmp.cleanup()

    @staticmethod
    def _read_csv(path: Path) -> list[dict[str, str]]:
        with path.open(newline="", encoding="utf-8") as handle:
            return list(csv.DictReader(handle))

    @staticmethod
    def _write_csv(path: Path, rows: list[dict[str, str]]) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        with path.open("w", newline="", encoding="utf-8") as handle:
            writer = csv.DictWriter(handle, fieldnames=list(rows[0]))
            writer.writeheader()
            writer.writerows(rows)

    def _write_registry(self, owner: str = "Framework Architecture", canonicality: str = "CANONICAL") -> None:
        rows = []
        for name, member, cls in [
            ("core-lib", "crates/core", "foundation"),
            ("app", "crates/app", "application"),
        ]:
            rows.append({
                "package_name": name,
                "workspace_member_path": member,
                "topology_class": cls,
                "accountable_owner": owner,
                "owner_approval_state": "APPROVED" if owner != "UNASSIGNED" else "NOT_APPROVED",
                "owner_approval_reference": "OWNER-TEST" if owner != "UNASSIGNED" else "",
                "owner_approved_by": "Architecture Board" if owner != "UNASSIGNED" else "",
                "owner_approved_at": "2026-11-19" if owner != "UNASSIGNED" else "",
                "canonicality": canonicality,
                "canonicality_approval_state": "APPROVED" if canonicality != "NOT_ASSESSED" else "NOT_ASSESSED",
                "canonicality_decision_reference": "ADR-TEST-CANONICALITY" if canonicality != "NOT_ASSESSED" else "",
                "canonicality_approved_by": "Architecture Board" if canonicality != "NOT_ASSESSED" else "",
                "canonicality_approved_at": "2026-11-19" if canonicality != "NOT_ASSESSED" else "",
                "target_disposition": canonicality if canonicality in MODULE.ALLOWED_DISPOSITIONS else "REVIEW_REQUIRED",
            })
        self._write_csv(self.registry, rows)

    def _audit(self):
        return MODULE.audit(self.root, self.registry, self.findings, self.exceptions)

    def test_valid_workspace_registry_and_policy_pass(self) -> None:
        result = self._audit()
        self.assertEqual(result.status, "PASS", [f for f in result.findings])
        self.assertEqual(result.facts["workspace_member_count"], 2)
        self.assertEqual(result.facts["internal_dependency_edge_count"], 1)
        self.assertEqual(result.facts["external_dependency_edge_count"], 1)

    def test_missing_architecture_policy_is_blocker_without_crashing(self) -> None:
        (self.root / "docs/architecture/constitution/v2/architecture-policy.toml").unlink()
        result = self._audit()
        self.assertIn("KF01-ARCH-POLICY-MISSING", {f.code for f in result.blockers})

    def test_approved_owner_requires_decision_evidence(self) -> None:
        rows = self._read_csv(self.registry)
        rows[0]["owner_approved_at"] = ""
        self._write_csv(self.registry, rows)
        result = self._audit()
        self.assertIn("KF01-OWNER-APPROVAL-EVIDENCE-INCOMPLETE", {f.code for f in result.blockers})

    def test_approved_canonicality_requires_decision_evidence(self) -> None:
        rows = self._read_csv(self.registry)
        rows[0]["canonicality_approved_by"] = ""
        self._write_csv(self.registry, rows)
        result = self._audit()
        self.assertIn("KF01-CANONICALITY-APPROVAL-EVIDENCE-INCOMPLETE", {f.code for f in result.blockers})

    def test_architecture_policy_cannot_redirect_authority(self) -> None:
        policy_path = self.root / "docs/architecture/constitution/v2/architecture-policy.toml"
        policy = policy_path.read_text(encoding="utf-8").replace(
            'topology_class_matrix = "automation/eghil-analyzer/src/lib.rs"',
            'topology_class_matrix = "automation/eghil-analyzer/alternate.rs"',
        )
        policy_path.write_text(policy, encoding="utf-8")
        alternate = self.root / "automation/eghil-analyzer/alternate.rs"
        alternate.parent.mkdir(parents=True, exist_ok=True)
        alternate.write_text("alternate fixture\n", encoding="utf-8")
        result = self._audit()
        self.assertIn("KF01-ARCH-POLICY-AUTHORITY-MISMATCH", {f.code for f in result.blockers})

    def test_ratified_policy_requires_ratification_evidence(self) -> None:
        policy_path = self.root / "docs/architecture/constitution/v2/architecture-policy.toml"
        policy_path.write_text(policy_path.read_text(encoding="utf-8").replace(
            'status = "DRAFT_NOT_RATIFIED"', 'status = "RATIFIED"'), encoding="utf-8")
        result = self._audit()
        self.assertIn("KF01-ARCH-POLICY-RATIFICATION-EVIDENCE", {f.code for f in result.blockers})

    def test_architecture_policy_authority_must_match_exact_source_path(self) -> None:
        policy_path = self.root / "docs/architecture/constitution/v2/architecture-policy.toml"
        policy = policy_path.read_text(encoding="utf-8").replace(
            'topology_class_matrix = "automation/eghil-analyzer/src/lib.rs"',
            'topology_class_matrix = "missing/analyzer.rs"',
        )
        policy_path.write_text(policy, encoding="utf-8")
        result = self._audit()
        self.assertIn("KF01-ARCH-POLICY-AUTHORITY-MISMATCH", {f.code for f in result.blockers})

    def test_missing_workspace_manifest_is_blocker(self) -> None:
        (self.root / "crates/core/Cargo.toml").unlink()
        result = self._audit()
        self.assertIn("KF01-MEMBER-SOURCE-MISSING", {f.code for f in result.blockers})

    def test_registry_class_drift_is_blocker(self) -> None:
        rows = [
            {"package_name": "core-lib", "workspace_member_path": "crates/core", "topology_class": "execution", "accountable_owner": "Team", "canonicality": "CANONICAL"},
            {"package_name": "app", "workspace_member_path": "crates/app", "topology_class": "application", "accountable_owner": "Team", "canonicality": "CANONICAL"},
        ]
        self._write_csv(self.registry, rows)
        result = self._audit()
        self.assertIn("KF01-OWNERSHIP-REGISTRY-DRIFT", {f.code for f in result.blockers})

    def test_unreviewed_internal_dependency_is_blocker(self) -> None:
        policy = (self.root / "deps-policy.toml").read_text(encoding="utf-8")
        (self.root / "deps-policy.toml").write_text(policy.replace('platform = ["core-api"]', 'platform = []'), encoding="utf-8")
        result = self._audit()
        self.assertIn("KF01-DEPENDENCY-EDGE-UNREVIEWED", {f.code for f in result.blockers})

    def test_unreviewed_external_dependency_is_blocker(self) -> None:
        with self.app_manifest.open("a", encoding="utf-8") as handle:
            handle.write('rand = "0.8"\n')
        result = self._audit()
        self.assertIn("KF01-EXTERNAL-DEPENDENCY-UNREVIEWED", {f.code for f in result.blockers})

    def test_missing_local_dependency_target_is_blocker(self) -> None:
        workspace = (self.root / "Cargo.toml").read_text(encoding="utf-8")
        workspace = workspace.replace('path = "crates/core"', 'path = "crates/missing"')
        (self.root / "Cargo.toml").write_text(workspace, encoding="utf-8")
        result = self._audit()
        codes = {f.code for f in result.blockers}
        self.assertTrue({"KF01-ALIAS-PATH-MISSING", "KF01-DEPENDENCY-TARGET-MISSING"} & codes)

    def test_dependency_cycle_detection(self) -> None:
        graph = {"a": {"b"}, "b": {"c"}, "c": {"a"}}
        self.assertTrue(MODULE._find_cycles(graph))

    def test_acyclic_graph_has_no_cycle(self) -> None:
        graph = {"a": {"b"}, "b": {"c"}, "c": set()}
        self.assertEqual(MODULE._find_cycles(graph), [])

    def test_unassigned_owner_never_counts_as_pass(self) -> None:
        self._write_registry(owner="UNASSIGNED", canonicality="NOT_ASSESSED")
        self._write_csv(self.findings, [{"finding_id": "TEST-001", "decision_state": "PENDING"}])
        result = self._audit()
        self.assertEqual(result.status, "REVIEW_REQUIRED")
        self.assertEqual(result.facts["accountable_owner_coverage"], 0.0)
        codes = {f.code for f in result.warnings}
        self.assertIn("KF01-OWNER-UNASSIGNED", codes)
        self.assertIn("KF01-CANONICALITY-UNASSESSED", codes)
        self.assertEqual(result.facts["approved_canonicality_coverage"], 0.0)

    def test_unclassified_source_package_is_blocker(self) -> None:
        orphan = self.root / "orphan"
        orphan.mkdir()
        (orphan / "Cargo.toml").write_text('[package]\nname="orphan"\nversion="0.1.0"\n', encoding="utf-8")
        result = self._audit()
        self.assertIn("KF01-UNCLASSIFIED-PACKAGE-MANIFEST", {f.code for f in result.blockers})


    def test_approved_exception_requires_approval_reference(self) -> None:
        rows = self._read_csv(self.exceptions)
        rows[0]["approval_reference"] = ""
        self._write_csv(self.exceptions, rows)
        result = self._audit()
        self.assertIn("KF01-EXCEPTION-APPROVAL-EVIDENCE-INCOMPLETE", {f.code for f in result.blockers})

    def test_duplicate_exception_edge_is_blocker(self) -> None:
        rows = self._read_csv(self.exceptions)
        duplicate = dict(rows[0])
        duplicate["exception_id"] = "TEST-EXC-002"
        rows.append(duplicate)
        self._write_csv(self.exceptions, rows)
        result = self._audit()
        self.assertIn("KF01-EXCEPTION-DUPLICATE-EDGE", {f.code for f in result.blockers})

    def test_invalid_package_disposition_is_blocker(self) -> None:
        rows = self._read_csv(self.registry)
        rows[0]["target_disposition"] = "MAGIC_CANONICAL"
        self._write_csv(self.registry, rows)
        result = self._audit()
        self.assertIn("KF01-TARGET-DISPOSITION-INVALID", {f.code for f in result.blockers})

    def test_approved_finding_requires_approver_and_reference(self) -> None:
        self._write_csv(self.findings, [{"finding_id": "TEST-001", "decision_state": "APPROVED"}])
        result = self._audit()
        self.assertIn("KF01-FINDING-DECISION-EVIDENCE-INCOMPLETE", {f.code for f in result.blockers})

    def test_owner_cannot_be_approved_while_unassigned(self) -> None:
        rows = self._read_csv(self.registry)
        rows[0]["accountable_owner"] = "UNASSIGNED"
        rows[0]["owner_approval_state"] = "APPROVED"
        self._write_csv(self.registry, rows)
        result = self._audit()
        self.assertIn("KF01-OWNER-APPROVAL-CONTRADICTION", {f.code for f in result.blockers})

    def test_canonicality_cannot_be_approved_while_unassessed(self) -> None:
        rows = self._read_csv(self.registry)
        rows[0]["canonicality"] = "NOT_ASSESSED"
        rows[0]["canonicality_approval_state"] = "APPROVED"
        self._write_csv(self.registry, rows)
        result = self._audit()
        self.assertIn("KF01-CANONICALITY-APPROVAL-CONTRADICTION", {f.code for f in result.blockers})

    def test_unapproved_owner_name_does_not_count_as_coverage(self) -> None:
        rows = self._read_csv(self.registry)
        rows[0]["owner_approval_state"] = "PENDING_REVIEW"
        self._write_csv(self.registry, rows)
        result = self._audit()
        self.assertEqual(result.facts["accountable_owner_coverage"], 0.5)
        self.assertIn("KF01-OWNER-APPROVAL-PENDING", {f.code for f in result.warnings})

    def test_package_manifest_under_storage_directory_is_not_silently_skipped(self) -> None:
        nested = self.root / "storage" / "plugins" / "rogue"
        nested.mkdir(parents=True)
        (nested / "Cargo.toml").write_text('[package]\nname="rogue"\nversion="0.1.0"\n', encoding="utf-8")
        result = self._audit()
        self.assertIn("KF01-UNCLASSIFIED-PACKAGE-MANIFEST", {f.code for f in result.blockers})

    def test_catalog_refresh_preserves_approved_human_decisions(self) -> None:
        rows = self._read_csv(self.registry)
        rows[0].update({
            "accountable_owner": "Persistence Team",
            "owner_approval_state": "APPROVED",
            "owner_approval_reference": "OWNERSHIP-ADR-7",
            "owner_approved_by": "Architecture Board",
            "owner_approved_at": "2026-11-19",
            "canonicality": "CANONICAL",
            "canonicality_approval_state": "APPROVED",
            "canonicality_decision_reference": "ADR-KF01-0002",
            "canonicality_approved_by": "Architecture Board",
            "canonicality_approved_at": "2026-11-19",
            "target_disposition": "CANONICAL",
            "decision_record": "ADR-KF01-0002",
            "review_notes": "Retain this human-authored decision.",
        })
        self._write_csv(self.registry, rows)
        result = self._audit()
        MODULE.write_catalog(self.root, result.packages, self.registry)
        refreshed = {r["workspace_member_path"]: r for r in self._read_csv(self.registry)}
        row = refreshed["crates/core"]
        self.assertEqual(row["accountable_owner"], "Persistence Team")
        self.assertEqual(row["canonicality_decision_reference"], "ADR-KF01-0002")
        self.assertEqual(row["review_notes"], "Retain this human-authored decision.")

    def test_catalog_refresh_refuses_to_drop_stale_human_decisions(self) -> None:
        rows = self._read_csv(self.registry)
        stale = dict(rows[0])
        stale["package_name"] = "retired-package"
        stale["workspace_member_path"] = "crates/retired-package"
        rows.append(stale)
        self._write_csv(self.registry, rows)
        result = self._audit()
        with self.assertRaisesRegex(RuntimeError, "Refusing to discard existing human package decisions"):
            MODULE.write_catalog(self.root, result.packages, self.registry)

    def test_catalog_refresh_refuses_package_identity_change(self) -> None:
        result = self._audit()
        changed = list(result.packages)
        changed[0].name = "renamed-core"
        with self.assertRaisesRegex(RuntimeError, "Package identity changed"):
            MODULE.write_catalog(self.root, changed, self.registry)

    def test_historical_findings_require_explicit_mapping(self) -> None:
        self._write_csv(self.findings, [{"finding_id": "OTHER", "decision_state": "APPROVED",
                                        "owner": "Framework Architecture", "decision_reference": "ADR-TEST",
                                        "decision_approver": "Architecture Board"}])
        result = self._audit()
        # The fixture has no historical P00 source register, so this specifically
        # checks that a non-empty disposition record is consumed without inventing IDs.
        self.assertNotIn("KF01-FINDING-DISPOSITION-MISSING", {f.code for f in result.blockers})


if __name__ == "__main__":
    unittest.main()
