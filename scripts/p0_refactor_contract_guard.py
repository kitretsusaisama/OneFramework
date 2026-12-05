#!/usr/bin/env python3
"""P0 source-level regression guard for the KELSON unified-framework direction.

This is deliberately a static source guard. It does not replace cargo metadata,
Rust compilation, runtime integration, security tests or governance approval.
"""
from __future__ import annotations

import argparse
import csv
import json
import tomllib
from pathlib import Path

UMBRELLAS = {
    "kernel": "crates/kernel",
    "runtime": "crates/runtime",
    "platform-services": "crates/platform-services",
    "application": "crates/application",
    "build": "crates/build",
    "control": "crates/control",
    "release": "crates/release",
    "adapters": "crates/adapters",
    "testkit": "crates/testkit",
}
FORBIDDEN_KERNEL_DEPS = {
    "tokio", "axum", "sqlx", "redis", "wasmtime", "reqwest", "hyper",
    "aws-config", "aws-sdk-s3", "azure_core",
}


def audit(root: Path) -> dict:
    root = root.resolve()
    findings: list[dict[str, str]] = []

    def check(code: str, condition: bool, message: str) -> None:
        findings.append({"code": code, "status": "PASS" if condition else "FAIL", "message": message})

    cargo = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    members = set(cargo["workspace"]["members"])
    for name, path in UMBRELLAS.items():
        check(f"P0-UMBRELLA-{name}", path in members and (root / path / "Cargo.toml").is_file(),
              f"Umbrella {name} is an explicit member with a manifest at {path}.")

    facade_manifest = tomllib.loads((root / "framework/keel/Cargo.toml").read_text(encoding="utf-8"))
    facade_pkg = facade_manifest["package"]["name"]
    facade_lib = facade_manifest.get("lib", {}).get("name")
    facade_deps = set(facade_manifest.get("dependencies", {}))
    check("P0-FACADE-IDENTITY", facade_pkg == "keel" and facade_lib == "keel_framework",
          "The public facade keeps the package/library identity keel/keel_framework.")
    check("P0-FACADE-NO-ADAPTER-ENGINE", "adapters" not in facade_deps and "keel-postgres" not in facade_deps and "keel-mysql" not in facade_deps,
          "The public facade does not directly depend on concrete database adapter packages.")

    kernel_manifest = tomllib.loads((root / "crates/kernel/Cargo.toml").read_text(encoding="utf-8"))
    kernel_deps = set(kernel_manifest.get("dependencies", {}))
    forbidden = sorted(kernel_deps & FORBIDDEN_KERNEL_DEPS)
    check("P0-KERNEL-DEPENDENCY-BOUNDARY", not forbidden,
          "Kernel has no forbidden infrastructure/runtime dependencies: " + (", ".join(forbidden) or "none found") + ".")

    builder = (root / "framework/keel/src/builder.rs").read_text(encoding="utf-8")
    check("P0-APP-DISCOVERY-WIRED", "keel_registry::discover_manifests(&self.application_root)" in builder,
          "Facade prepare() calls the canonical manifest discovery implementation.")
    check("P0-APP-GRAPH-FAIL-CLOSED", "PlatformGraph::compile(manifests)" in builder and "application module graph rejected" in builder,
          "Facade prepare() compiles discovered manifests and refuses graph violations.")
    check("P0-APP-ROOT-VALIDATED", "self.application_root.is_dir()" in builder,
          "Facade prepare() refuses a missing or non-directory application root.")
    check("P0-APP-NO-EMPTY-GRAPH-FALLBACK", "PlatformGraph::compile(Vec::new())" not in builder,
          "Facade builder does not silently replace discovery with an empty graph.")
    check("P0-APP-LEGACY-FLAGS-EXPLICIT", "HTTP ingress is already enabled by the current host" in builder and
          "This method does not install observability providers" in builder and
          "enable_http" not in builder and "enable_observability" not in builder,
          "No-op HTTP/observability compatibility methods are deprecated and do not imply unimplemented wiring.")
    discovery = (root / "platform/keel-registry/src/discovery.rs").read_text(encoding="utf-8")
    check("P0-DISCOVERY-PATH-CONTAINMENT", "resolve_contained(root, base)" in discovery and
          "read_optional_contained_file(root, &relative)" in discovery and
          "a_module_directory_symlink_that_escapes_root_is_rejected" in discovery and
          "a_route_file_symlink_that_escapes_root_is_rejected" in discovery,
          "Module-directory and route-file discovery use the root-containment gate and have symlink-escape regressions.")

    ownership_path = root / "docs/architecture/constitution/v2/package-ownership.csv"
    with ownership_path.open(newline="", encoding="utf-8") as f:
        ownership = list(csv.DictReader(f))
    check("P0-OWNERSHIP-COVERAGE", len(ownership) == len(members) and len({r["package_name"] for r in ownership}) == len(ownership),
          f"Ownership registry has one unique row per workspace member ({len(ownership)} rows / {len(members)} members).")
    check("P0-OWNERSHIP-NOT-FABRICATED", all(r["owner_approval_state"] != "APPROVED" or r["owner_approval_reference"] for r in ownership),
          "No package owner is treated as approved without approval evidence.")

    proposal_path = root / "docs/refactor/P0/RF03/PACKAGE-DISPOSITION-PROPOSAL.csv"
    if proposal_path.is_file():
        with proposal_path.open(newline="", encoding="utf-8") as f:
            proposals = list(csv.DictReader(f))
        check("P0-PROPOSAL-NOT-APPROVAL", len(proposals) == len(members) and all(r["proposal_status"] == "PROPOSAL_ONLY_NOT_APPROVED" for r in proposals),
              "Disposition proposals cover the workspace without fabricating approval.")
    else:
        check("P0-PROPOSAL-NOT-APPROVAL", False, "Disposition proposal register is missing.")

    dependency_policy = tomllib.loads((root / "deps-policy.toml").read_text(encoding="utf-8"))["allow"]
    adapter_policy = dependency_policy["adapters"]
    adapter_manifest = tomllib.loads((root / "crates/adapters/Cargo.toml").read_text(encoding="utf-8"))
    check("P0-ADAPTER-SCHEDULER-EDGE-REVIEWED", "keel-scheduling" in adapter_policy.get("platform", []),
          "The adapter-to-scheduler edge is source-backed and explicitly allowlisted (Adapters -> Async).")
    check("P0-ADAPTER-APPLICATION-EDGE-INVERTED", "keel-runtime-control" not in adapter_policy.get("platform", []) and
          "keel-runtime-control" not in adapter_manifest.get("dependencies", {}) and
          "dep:keel-runtime-control" not in str(adapter_manifest.get("features", {})),
          "Adapters no longer depend on Application for KF23 persistence ports.")
    key_agent_contract = root / "platform/keel-contracts/src/key_agent.rs"
    adapter_pg = (root / "crates/adapters/src/database/postgres/hpke_key_agent.rs").read_text(encoding="utf-8")
    adapter_my = (root / "crates/adapters/src/database/mysql/hpke_key_agent.rs").read_text(encoding="utf-8")
    key_agent_source = key_agent_contract.read_text(encoding="utf-8") if key_agent_contract.is_file() else ""
    check("P0-KF23-PORTS-OWNED-BY-CONTRACTS", key_agent_contract.is_file() and
          "pub trait ArtifactKeyAgentReplayLedger" in key_agent_source and
          "pub struct KeyAgentPeerScope" in key_agent_source and
          "keel_contracts::key_agent" in adapter_pg and "keel_contracts::key_agent" in adapter_my and
          "AuthenticatedKeyAgentPeer" not in adapter_pg and "AuthenticatedKeyAgentPeer" not in adapter_my,
          "KF23 persistence DTOs/ports are in Foundation; adapters consume contracts, not runtime-control.")
    check("P0-KF23-AUTHENTICATION-REMAINS-APPLICATION",
          "pub(crate) fn from_verified_mtls" in (root / "platform/keel-runtime-control/src/hpke_key_agent_server.rs").read_text(encoding="utf-8") and
          "pub fn scope(&self) -> Result<KeyAgentPeerScope, KeyAgentServiceError>" in (root / "platform/keel-runtime-control/src/hpke_key_agent_server.rs").read_text(encoding="utf-8") and
          "NOT evidence of authentication" in key_agent_source,
          "mTLS proof remains inside runtime-control; the foundation scope is explicitly non-authoritative.")
    release_manifest = tomllib.loads((root / "crates/release/Cargo.toml").read_text(encoding="utf-8"))
    check("P0-RELEASE-NO-UNUSED-RING", "ring" not in release_manifest.get("dependencies", {}),
          "Release does not carry a redundant direct ring dependency; cryptographic implementation is delegated to keel-integrity.")
    edge_review_path = root / "docs/refactor/P0/RF07/KF01-DEPENDENCY-EDGE-REVIEW.csv"
    if edge_review_path.is_file():
        with edge_review_path.open(newline="", encoding="utf-8") as f:
            edge_rows = list(csv.DictReader(f))
        dispositions = [r.get("review_disposition") for r in edge_rows]
        check("P0-KF01-EDGE-REVIEW-COVERAGE", len(edge_rows) == 22 and len({r.get("edge") for r in edge_rows}) == 22,
              f"KF01 edge review covers all 22 initial blockers exactly once ({len(edge_rows)} rows).")
        check("P0-KF01-EDGE-REVIEW-DECISIONS", dispositions.count("ALLOWLISTED_SOURCE_REVIEW") == 20 and
              dispositions.count("REMOVED_UNREFERENCED") == 1 and dispositions.count("REFACTORED_TO_FOUNDATION_CONTRACT") == 1,
              "Edge dispositions distinguish 20 source-reviewed allowed edges, one removed unused dependency and one completed downward contract inversion.")
    else:
        check("P0-KF01-EDGE-REVIEW-COVERAGE", False, "KF01 dependency edge review register is missing.")

    # RF08 package evidence is generated from the actual workspace and the
    # ownership register. Its output must not silently convert proposals into
    # approved ownership/canonicality decisions.
    package_evidence_json = root / "docs/refactor/P0/RF08/PACKAGE-EVIDENCE.json"
    package_evidence_csv = root / "docs/refactor/P0/RF08/PACKAGE-EVIDENCE.csv"
    try:
        package_evidence = json.loads(package_evidence_json.read_text(encoding="utf-8"))
        package_evidence_ok = (
            package_evidence.get("package_count") == len(members)
            and len(package_evidence.get("packages", [])) == len(members)
            and package_evidence.get("unassigned_owners") == len(members)
            and package_evidence.get("unassessed_canonicality") == len(members)
            and package_evidence_csv.is_file()
        )
    except (OSError, json.JSONDecodeError):
        package_evidence_ok = False
    check("P0-RF08-PACKAGE-EVIDENCE", package_evidence_ok,
          "RF08 inventory covers the registered packages without fabricating owner or canonicality approval.")

    workstream_docs = [root / f"docs/refactor/P0/RF{i:02d}/README.md" for i in range(8, 19)]
    workstream_docs_ok = all(path.is_file() and "## Acceptance" in path.read_text(encoding="utf-8")
                             for path in workstream_docs)
    check("P0-RF08-RF18-WORKSTREAM-TRACEABILITY", workstream_docs_ok,
          "RF08–RF18 each have a source-backed workstream record and explicit acceptance criteria.")

    lifecycle_source = (root / "platform/keel-lifecycle/src/lib.rs").read_text(encoding="utf-8")
    host_source = (root / "platform/keel-application-host/src/lib.rs").read_text(encoding="utf-8")
    framework_builder = (root / "framework/keel/src/builder.rs").read_text(encoding="utf-8")
    check("P0-RF10-LIFECYCLE-INVARIANTS", "self.providers[index].ready(&self.registry).await" in lifecycle_source
          and "pub async fn shutdown(&mut self)" in lifecycle_source
          and "staging_clone()" in lifecycle_source
          and "DynamicPhaseRegression" in lifecycle_source
          and "contains_key(&type_id)" in lifecycle_source,
          "RF10 lifecycle calls readiness, supports reverse teardown and staged dynamic registration, prevents phase regression and preserves duplicate service values.")
    check("P0-RF10-HOST-SHUTDOWN-PUBLICATION", "booted: Arc<AtomicBool>" in host_source
          and "self.shared.booted.store(false, Ordering::Release)" in host_source
          and "readiness_and_module_endpoint_reflect_host_shutdown" in host_source
          and "into_router_with_host" in host_source
          and "host.shutdown().await" in framework_builder,
          "Host shutdown is observable, a lifecycle owner can be transferred with its router, and the facade's serving path shuts providers down after ingress.")

    command_source = (root / "platform/keel-command/src/lib.rs").read_text(encoding="utf-8")
    check("P0-RF11-COMMAND-REGISTRATION-ATOMIC", "if self.handlers.contains_key(&op)" in command_source
          and "self.handlers.insert(op, handler);" in command_source,
          "CommandBus refuses duplicate operation handlers before mutation, preserving the original executable handler.")
    # The property is "an exact handler closure against the plan". An earlier
    # form grepped for `.difference(&provided)`, an implementation detail that
    # was refactored into an explicit missing/extra set comparison (95775a3),
    # which left the guard red while the property still held. Check the
    # behaviour (both set differences computed and the mismatch refused) plus
    # the tests that pin it, not one line's spelling.
    check("P0-RF11-DECLARED-HANDLER-CLOSURE",
          "pub fn from_declared_operations(" in command_source
          and "pub fn validate_declared_operations(" in command_source
          and "handler {operation} is not declared by the application plan" in command_source
          and "let mut missing" in command_source
          and "let mut extra" in command_source
          and "if !missing.is_empty() || !extra.is_empty()" in command_source
          and "command handler closure differs from ApplicationPlan" in command_source
          and all(token in command_source for token in (
              "fn declared_operation_set_requires_an_exact_handler_closure",
              "fn declared_operation_set_rejects_missing_handler",
              "fn declared_operation_set_rejects_undeclared_handler",
              "fn declared_operation_set_rejects_duplicate_plan_entries",
          )),
          "CommandBus can construct or validate an exact handler closure against the compiled plan's operation set.")
    check("P0-RF11-PLAN-BOOTSTRAP-AVAILABLE", "lifecycle.insert_bootstrap_service(\"application.plan\"" in host_source
          and "pub fn insert_bootstrap_service<" in lifecycle_source
          and "attached_application_plan_is_available_during_provider_initialization" in host_source,
          "An ApplicationPlan attached before boot is available to provider init as an immutable typed bootstrap service.")
    demo_boot_source = (root / "examples/keel-host-demo/src/lib.rs").read_text(encoding="utf-8")
    check("P0-RF11-FINAL-PLAN-CLOSURE-BEFORE-PUBLISH", "validate_declared_operations(&declared_operations)" in demo_boot_source
          and demo_boot_source.index("validate_declared_operations(&declared_operations)") < demo_boot_source.index("host.attach_plan(boot_plan)"),
          "The real demo boot validates the post-provider compiled operation table against the assembled CommandBus before publishing the ApplicationPlan.")

    rf15_doc = (root / "docs/refactor/P0/RF15/README.md").read_text(encoding="utf-8")
    # The gap has since been closed, so the doc must not still read as if the
    # principal were publicly forgeable, and the immutable-property evidence must
    # remain. (Before RF15-001 this checked for a "Critical gap" heading; the fix
    # landing is exactly why that heading was removed.)
    check("P0-RF15-TRUST-GAP-EXPLICIT",
          "publicly constructible" in rf15_doc
          and "no longer publicly constructible" in rf15_doc
          and "ERR_PRINCIPAL_FOREIGN_ISSUER" in rf15_doc,
          "The serving principal's trust projection is recorded as an immutable property (no longer publicly constructible), and the cross-plane issuer refusal that closed the residual is documented.")

    status = "PASS" if all(f["status"] == "PASS" for f in findings) else "FAIL"
    return {"phase": "P0-RF01-RF18", "status": status, "checks": len(findings),
            "passed": sum(f["status"] == "PASS" for f in findings),
            "failed": sum(f["status"] == "FAIL" for f in findings), "findings": findings,
            "scope_note": "Static source checks only; no Rust compilation/runtime qualification or architecture approval is implied."}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--report", type=Path)
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    result = audit(args.root)
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
    if args.json:
        print(json.dumps(result, indent=2))
    else:
        print(f"P0 source contract guard: {result['status']} ({result['passed']}/{result['checks']} checks)")
        for finding in result["findings"]:
            print(f"[{finding['status']}] {finding['code']}: {finding['message']}")
    return 0 if result["status"] == "PASS" else 1


if __name__ == "__main__":
    raise SystemExit(main())
