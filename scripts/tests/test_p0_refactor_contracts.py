from __future__ import annotations

import csv
import tempfile
import unittest
from pathlib import Path

import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import p0_refactor_contract_guard

ROOT = Path(__file__).resolve().parents[2]


class P0RefactorContractTests(unittest.TestCase):
    def test_nine_umbrella_packages_are_real_workspace_members(self):
        result = p0_refactor_contract_guard.audit(ROOT)
        umbrella = [f for f in result["findings"] if f["code"].startswith("P0-UMBRELLA-")]
        self.assertEqual(len(umbrella), 9)
        self.assertTrue(all(f["status"] == "PASS" for f in umbrella), umbrella)

    def test_public_facade_identity_is_preserved(self):
        result = p0_refactor_contract_guard.audit(ROOT)
        self.assertIn("P0-FACADE-IDENTITY", {f["code"] for f in result["findings"]})
        self.assertTrue(next(f for f in result["findings"] if f["code"] == "P0-FACADE-IDENTITY")["status"] == "PASS")

    def test_facade_does_not_pull_concrete_database_adapters(self):
        result = p0_refactor_contract_guard.audit(ROOT)
        self.assertEqual(next(f for f in result["findings"] if f["code"] == "P0-FACADE-NO-ADAPTER-ENGINE")["status"], "PASS")

    def test_kernel_stays_free_of_forbidden_runtime_and_infrastructure_dependencies(self):
        result = p0_refactor_contract_guard.audit(ROOT)
        self.assertEqual(next(f for f in result["findings"] if f["code"] == "P0-KERNEL-DEPENDENCY-BOUNDARY")["status"], "PASS")

    def test_facade_prepare_uses_real_module_discovery(self):
        result = p0_refactor_contract_guard.audit(ROOT)
        self.assertEqual(next(f for f in result["findings"] if f["code"] == "P0-APP-DISCOVERY-WIRED")["status"], "PASS")

    def test_facade_prepare_fails_closed_on_graph_errors(self):
        result = p0_refactor_contract_guard.audit(ROOT)
        codes = {f["code"]: f["status"] for f in result["findings"]}
        self.assertEqual(codes["P0-APP-GRAPH-FAIL-CLOSED"], "PASS")
        self.assertEqual(codes["P0-APP-ROOT-VALIDATED"], "PASS")
        self.assertEqual(codes["P0-APP-NO-EMPTY-GRAPH-FALLBACK"], "PASS")

    def test_module_and_route_discovery_enforce_path_containment(self):
        result = p0_refactor_contract_guard.audit(ROOT)
        self.assertEqual(next(f for f in result["findings"] if f["code"] == "P0-DISCOVERY-PATH-CONTAINMENT")["status"], "PASS")

    def test_legacy_http_and_observability_noops_are_explicitly_deprecated(self):
        result = p0_refactor_contract_guard.audit(ROOT)
        self.assertEqual(next(f for f in result["findings"] if f["code"] == "P0-APP-LEGACY-FLAGS-EXPLICIT")["status"], "PASS")

    def test_ownership_register_covers_all_members_without_fabricated_approval(self):
        result = p0_refactor_contract_guard.audit(ROOT)
        self.assertEqual(next(f for f in result["findings"] if f["code"] == "P0-OWNERSHIP-COVERAGE")["status"], "PASS")
        self.assertEqual(next(f for f in result["findings"] if f["code"] == "P0-OWNERSHIP-NOT-FABRICATED")["status"], "PASS")

    def test_disposition_proposals_are_not_approvals(self):
        result = p0_refactor_contract_guard.audit(ROOT)
        self.assertEqual(next(f for f in result["findings"] if f["code"] == "P0-PROPOSAL-NOT-APPROVAL")["status"], "PASS")

    def test_proposal_register_has_79_unique_package_rows(self):
        path = ROOT / "docs/refactor/P0/RF03/PACKAGE-DISPOSITION-PROPOSAL.csv"
        with path.open(newline="", encoding="utf-8") as f:
            rows = list(csv.DictReader(f))
        self.assertEqual(len(rows), 79)
        self.assertEqual(len({r["package_name"] for r in rows}), 79)
        self.assertTrue(all(r["proposal_status"] == "PROPOSAL_ONLY_NOT_APPROVED" for r in rows))

    def test_kf01_review_covers_all_initial_dependency_blockers(self):
        path = ROOT / "docs/refactor/P0/RF07/KF01-DEPENDENCY-EDGE-REVIEW.csv"
        with path.open(newline="", encoding="utf-8") as f:
            rows = list(csv.DictReader(f))
        self.assertEqual(len(rows), 22)
        self.assertEqual(len({r["edge"] for r in rows}), 22)
        decisions = [r["review_disposition"] for r in rows]
        self.assertEqual(decisions.count("ALLOWLISTED_SOURCE_REVIEW"), 20)
        self.assertEqual(decisions.count("REMOVED_UNREFERENCED"), 1)
        self.assertEqual(decisions.count("REFACTORED_TO_FOUNDATION_CONTRACT"), 1)

    def test_forbidden_adapter_to_application_edge_is_removed(self):
        import tomllib
        policy = tomllib.loads((ROOT / "deps-policy.toml").read_text(encoding="utf-8"))["allow"]
        self.assertNotIn("keel-runtime-control", policy["adapters"]["platform"])
        manifest = tomllib.loads((ROOT / "crates/adapters/Cargo.toml").read_text(encoding="utf-8"))
        self.assertNotIn("keel-runtime-control", manifest["dependencies"])
        self.assertNotIn("dep:keel-runtime-control", str(manifest.get("features", {})))
        contract = (ROOT / "platform/keel-contracts/src/key_agent.rs").read_text(encoding="utf-8")
        self.assertIn("pub trait ArtifactKeyAgentReplayLedger", contract)
        self.assertIn("pub struct KeyAgentPeerScope", contract)
        self.assertIn("NOT evidence of authentication", contract)

    def test_rf08_package_inventory_is_complete_without_fabricated_approvals(self):
        import json
        path = ROOT / "docs/refactor/P0/RF08/PACKAGE-EVIDENCE.json"
        evidence = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(evidence["package_count"], 79)
        self.assertEqual(len(evidence["packages"]), 79)
        self.assertEqual(evidence["unassigned_owners"], 79)
        self.assertEqual(evidence["unassessed_canonicality"], 79)

    def test_rf08_to_rf18_have_explicit_workstream_acceptance_criteria(self):
        for number in range(8, 19):
            path = ROOT / f"docs/refactor/P0/RF{number:02d}/README.md"
            self.assertTrue(path.is_file(), path)
            self.assertIn("## Acceptance", path.read_text(encoding="utf-8"))

    def test_rf10_duplicate_service_and_dynamic_phase_regressions_are_guarded(self):
        source = (ROOT / "platform/keel-lifecycle/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("contains_key(&type_id)", source)
        self.assertIn("DynamicPhaseRegression", source)
        self.assertIn("self.providers[index].ready(&self.registry).await", source)
        self.assertIn("pub async fn shutdown(&mut self)", source)

    def test_rf10_host_readiness_tracks_shutdown(self):
        source = (ROOT / "platform/keel-application-host/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("booted: Arc<AtomicBool>", source)
        self.assertIn("self.shared.booted.store(false, Ordering::Release)", source)
        self.assertIn("readiness_and_module_endpoint_reflect_host_shutdown", source)

    def test_rf11_command_bus_duplicate_rejection_is_non_destructive(self):
        source = (ROOT / "platform/keel-command/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn("if self.handlers.contains_key(&op)", source)
        self.assertIn("duplicate_registration_rejected_without_replacing_original_handler", source)

    def test_rf11_command_bus_can_close_declared_plan_operations_exactly(self):
        # The closure is enforced by an explicit missing/extra set comparison,
        # not a `.difference(&provided)` call (that spelling was refactored away
        # in 95775a3 while the property still held). Assert the behaviour and
        # the tests that pin it, not one line's spelling.
        source = (ROOT / "platform/keel-command/src/lib.rs").read_text(encoding="utf-8")
        for token in (
            "pub fn from_declared_operations(",
            "let mut missing",
            "let mut extra",
            "if !missing.is_empty() || !extra.is_empty()",
            "command handler closure differs from ApplicationPlan",
            "declared_operation_set_requires_an_exact_handler_closure",
            "declared_operation_set_rejects_missing_handler",
            "declared_operation_set_rejects_undeclared_handler",
            "declared_operation_set_rejects_duplicate_plan_entries",
        ):
            self.assertIn(token, source)

    def test_rf11_application_plan_is_injected_before_provider_initialization(self):
        host = (ROOT / "platform/keel-application-host/src/lib.rs").read_text(encoding="utf-8")
        lifecycle = (ROOT / "platform/keel-lifecycle/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn('lifecycle.insert_bootstrap_service("application.plan"', host)
        self.assertIn("pub fn insert_bootstrap_service<", lifecycle)
        self.assertIn("attached_application_plan_is_available_during_provider_initialization", host)

    def test_rf11_demo_compares_final_graph_plan_with_live_handler_bus_before_publish(self):
        demo = (ROOT / "examples/keel-host-demo/src/lib.rs").read_text(encoding="utf-8")
        validate = demo.index("validate_declared_operations(&declared_operations)")
        publish = demo.index("host.attach_plan(boot_plan)")
        self.assertLess(validate, publish)
        self.assertIn("application plan/handler closure rejected", demo)

    def test_rf15_forgeable_serving_principal_gap_is_not_silently_hidden(self):
        # The gap was closed (RF15-001 seal, RF15-004 cross-plane issuer check).
        # The guard now pins the *closed* property and the evidence for it, so a
        # refactor that re-exposes the fields or erases the rationale still trips.
        result = p0_refactor_contract_guard.audit(ROOT)
        finding = next(f for f in result["findings"] if f["code"] == "P0-RF15-TRUST-GAP-EXPLICIT")
        self.assertEqual(finding["status"], "PASS")
        source = (ROOT / "docs/refactor/P0/RF15/README.md").read_text(encoding="utf-8")
        self.assertIn("no longer publicly constructible", source)
        self.assertIn("ERR_PRINCIPAL_FOREIGN_ISSUER", source)

    def test_release_does_not_retain_unused_direct_ring_dependency(self):
        import tomllib
        manifest = tomllib.loads((ROOT / "crates/release/Cargo.toml").read_text(encoding="utf-8"))
        self.assertNotIn("ring", manifest.get("dependencies", {}))


if __name__ == "__main__":
    unittest.main()
