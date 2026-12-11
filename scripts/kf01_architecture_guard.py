#!/usr/bin/env python3
"""KF-01 architecture and package-governance preflight.

This is a pre-Cargo companion to automation/eghil-analyzer. It does not replace
that Rust analyzer's topology-class matrix. It validates the architecture
registry against the source manifests, reconciles shipped dependency edges with
deps-policy.toml, produces a dependency graph, and verifies that historical
findings/exceptions have explicit disposition records.

Python 3.11+; standard library only.

Exit codes:
  0: no structural blockers (review warnings may remain)
  1: architecture/governance blockers found
  2: audit could not be performed
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import json
import os
import platform
import shutil
import sys
import tomllib
from collections import defaultdict
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Iterable

SCHEMA_VERSION = 1
SKIP_DIRS = {".git", "target", "graphify-out", "node_modules", ".venv", "venv", "__pycache__"}
BASELINE_FINDINGS = "docs/audits/eghil-p00-baseline-2026-11-13/16-DUPLICATE-DISCONNECTED-UNOWNED-FINDINGS.csv"
BASELINE_EXCEPTIONS = "docs/audits/eghil-p02-governance-2026-11-13/02-DEPENDENCY-VIOLATIONS.csv"
DEFAULT_REGISTRY = "docs/architecture/constitution/v2/package-ownership.csv"
DEFAULT_FINDINGS = "docs/architecture/constitution/v2/finding-disposition.csv"
DEFAULT_EXCEPTIONS = "docs/architecture/constitution/v2/transitional-edge-register.csv"

EXPECTED_AUTHORITIES = {
    "workspace_manifest": "Cargo.toml",
    "exact_dependency_allowlist": "deps-policy.toml",
    "topology_class_matrix": "automation/eghil-analyzer/src/lib.rs",
    "public_api_registry": "platform/eghil-contracts/api-registry.toml",
    "package_ownership_registry": DEFAULT_REGISTRY,
    "architecture_constitution": "docs/architecture/constitution/v2/ARCHITECTURE_CONSTITUTION.md",
    "finding_disposition_registry": DEFAULT_FINDINGS,
    "transitional_exception_registry": DEFAULT_EXCEPTIONS,
    "pre_cargo_guard": "scripts/kf01_architecture_guard.py",
    "rust_topology_analyzer": "automation/eghil-analyzer/src/lib.rs",
}

ALLOWED_DISPOSITIONS = {
    "CANONICAL", "FACADE", "ADAPTER", "MIGRATION_BRIDGE",
    "TEST_FIXTURE", "EXAMPLE", "DEPRECATED", "DELETE_CANDIDATE", "REVIEW_REQUIRED"
}
APPROVED_FINDING_STATES = {"APPROVED", "REJECTED", "DEFERRED_WITH_RATIONALE", "MIGRATION_IN_PROGRESS", "CLOSED_WITH_EVIDENCE"}
DOMAIN_BY_CLASS = {
    "foundation": "FOUNDATION_AND_KERNEL",
    "execution": "EXECUTION_RUNTIME",
    "application": "APPLICATION_COMPOSITION",
    "web": "HTTP_AND_PRESENTATION",
    "security": "IDENTITY_AND_SECURITY",
    "data": "DATA_AND_PERSISTENCE",
    "async": "DISTRIBUTED_EXECUTION",
    "services": "PLATFORM_SERVICES",
    "observability": "OBSERVABILITY",
    "enterprise": "ENTERPRISE_CONTROL",
    "testing": "QUALITY_ENGINEERING",
    "ai": "AI_AND_AGENT_PLATFORM",
    "adapters": "INFRASTRUCTURE_ADAPTERS",
    "runtime": "RUNTIME_HOSTING",
    "tools": "DEVELOPER_EXPERIENCE_AND_TOOLING",
    "tests": "QUALITY_ENGINEERING",
    "examples": "DEVELOPER_EXPERIENCE_AND_TOOLING",
    "applications": "APPLICATION_MODULES",
    "framework": "PUBLIC_FRAMEWORK_SURFACE",
    "extension": "EXTENSION_RUNTIME",
    "templates": "DEVELOPER_EXPERIENCE_AND_TOOLING",
    "module": "MODULE_ECOSYSTEM",
    "adapter-support": "INFRASTRUCTURE_ADAPTERS",
}

@dataclass(frozen=True)
class Finding:
    code: str
    severity: str
    subject: str
    message: str
    expected: str | None = None
    actual: str | None = None

@dataclass
class Package:
    name: str
    member: str
    class_name: str
    description: str
    version: str
    manifest_present: bool
    manifest_sha256: str
    publish_setting: str
    readme_setting: str

@dataclass
class Audit:
    root: Path
    findings: list[Finding]
    packages: list[Package]
    edges: list[dict[str, str]]
    facts: dict[str, Any]
    fingerprint: str

    @property
    def blockers(self) -> list[Finding]:
        return [f for f in self.findings if f.severity == "BLOCKER"]

    @property
    def warnings(self) -> list[Finding]:
        return [f for f in self.findings if f.severity == "WARNING"]

    @property
    def status(self) -> str:
        return "BLOCKED" if self.blockers else "REVIEW_REQUIRED" if self.warnings else "PASS"

    def to_dict(self) -> dict[str, Any]:
        return {
            "schema_version": SCHEMA_VERSION,
            "phase": "KF-01",
            "title": "Architecture Constitution, Package Ownership and Dependency Governance",
            "status": self.status,
            "generated_at_utc": datetime.now(timezone.utc).isoformat(),
            "repository_root": str(self.root),
            "source_fingerprint_sha256": self.fingerprint,
            "facts": self.facts,
            "summary": {
                "package_registry_rows": len(self.packages),
                "actual_package_manifests": sum(1 for p in self.packages if p.manifest_present),
                "dependency_edges": len(self.edges),
                "blockers": len(self.blockers),
                "warnings": len(self.warnings),
            },
            "findings": [asdict(f) for f in self.findings],
            "warning_counts": _count_codes(self.warnings),
            "evidence_policy": {
                "source_of_truth": ["Cargo.toml member manifests", "deps-policy.toml", "current source files"],
                "historical_csv_is_not_current_runtime_proof": True,
                "unassigned_owners_are_not_treated_as_approved": True,
                "class_matrix_authority": "automation/eghil-analyzer/src/lib.rs; not duplicated by this preflight",
                "cargo_compile_or_runtime_claims_made": False,
            },
        }


def _count_codes(findings: list[Finding]) -> dict[str, int]:
    counts: dict[str, int] = {}
    for finding in findings:
        counts[finding.code] = counts.get(finding.code, 0) + 1
    return dict(sorted(counts.items()))

def _read_toml(path: Path) -> tuple[dict[str, Any] | None, str | None]:
    try:
        with path.open("rb") as fh:
            obj = tomllib.load(fh)
        return (obj if isinstance(obj, dict) else None), None
    except FileNotFoundError:
        return None, "file does not exist"
    except (OSError, tomllib.TOMLDecodeError) as exc:
        return None, str(exc)


def _sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def _fingerprint(root: Path) -> str:
    h = hashlib.sha256()
    files: list[Path] = []
    for current, dirs, names in os.walk(root):
        dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS and d != "dist")
        for name in names:
            if name == ".env" or name.startswith(".env."):
                continue
            p = Path(current) / name
            if p.is_file():
                files.append(p)
    for p in sorted(files, key=lambda x: x.relative_to(root).as_posix()):
        rel = p.relative_to(root).as_posix().encode()
        h.update(len(rel).to_bytes(8, "big")); h.update(rel)
        size = p.stat().st_size
        h.update(size.to_bytes(8, "big"))
        with p.open("rb") as fh:
            for chunk in iter(lambda: fh.read(1024 * 1024), b""):
                h.update(chunk)
    return h.hexdigest()


def _manifest_sections(data: dict[str, Any], include_dev: bool = False) -> Iterable[tuple[str, dict[str, Any]]]:
    names = ["dependencies", "build-dependencies"] + (["dev-dependencies"] if include_dev else [])
    for table in names:
        value = data.get(table)
        if isinstance(value, dict):
            yield table, value
    targets = data.get("target")
    if isinstance(targets, dict):
        for target, value in targets.items():
            if not isinstance(value, dict):
                continue
            for table in names:
                deps = value.get(table)
                if isinstance(deps, dict):
                    yield f"target.{target}.{table}", deps


def _normalise_path(path: Path, root: Path) -> str:
    try:
        return path.resolve().relative_to(root.resolve()).as_posix()
    except ValueError:
        return path.resolve().as_posix()


def _load_workspace(root: Path) -> tuple[dict[str, Any], dict[str, Any], list[str], dict[str, Any]]:
    root_data, error = _read_toml(root / "Cargo.toml")
    if root_data is None:
        raise RuntimeError(f"root Cargo.toml cannot be parsed: {error}")
    ws = root_data.get("workspace")
    if not isinstance(ws, dict) or not isinstance(ws.get("members"), list):
        raise RuntimeError("Cargo.toml has no valid [workspace].members array")
    members = [x.replace("\\", "/").strip("/") for x in ws["members"] if isinstance(x, str)]
    policy, error = _read_toml(root / "deps-policy.toml")
    if policy is None:
        raise RuntimeError(f"deps-policy.toml cannot be parsed: {error}")
    return root_data, policy, members, ws


def _load_architecture_policy(root: Path) -> tuple[dict[str, Any] | None, list[Finding]]:
    path = root / "docs/architecture/constitution/v2/architecture-policy.toml"
    data, error = _read_toml(path)
    findings: list[Finding] = []
    if data is None:
        return None, [Finding("KF01-ARCH-POLICY-MISSING", "BLOCKER", str(path),
                              f"Machine-readable architecture policy cannot be loaded: {error}.")]

    if data.get("schema_version") != SCHEMA_VERSION:
        findings.append(Finding("KF01-ARCH-POLICY-SCHEMA-VERSION", "BLOCKER", str(path),
                                f"Unsupported architecture policy schema version: {data.get('schema_version')!r}."))
    if data.get("policy_id") != "KEEL-ARCH-CONSTITUTION-2":
        findings.append(Finding("KF01-ARCH-POLICY-ID", "BLOCKER", str(path),
                                "Architecture policy identifier does not match this constitution version."))
    policy_status = data.get("status")
    if policy_status not in {"DRAFT_NOT_RATIFIED", "RATIFIED"}:
        findings.append(Finding("KF01-ARCH-POLICY-STATUS", "BLOCKER", str(path),
                                "Architecture policy status must be DRAFT_NOT_RATIFIED or RATIFIED."))
    if policy_status == "RATIFIED":
        ratification = data.get("ratification", {})
        missing_ratification = [key for key in ("ratification_reference", "ratified_by", "ratified_at")
                                if not isinstance(ratification, dict) or not ratification.get(key)]
        if missing_ratification:
            findings.append(Finding("KF01-ARCH-POLICY-RATIFICATION-EVIDENCE", "BLOCKER", str(path),
                                    f"RATIFIED policy lacks: {', '.join(missing_ratification)}."))

    authorities = data.get("authorities", {})
    if not isinstance(authorities, dict):
        findings.append(Finding("KF01-ARCH-POLICY-AUTHORITIES-INVALID", "BLOCKER", str(path),
                                "Architecture policy [authorities] must be a table."))
        authorities = {}
    required_authorities = {
        "workspace_manifest", "exact_dependency_allowlist", "topology_class_matrix",
        "public_api_registry", "package_ownership_registry", "architecture_constitution",
        "finding_disposition_registry", "transitional_exception_registry", "pre_cargo_guard",
        "rust_topology_analyzer",
    }
    for key in sorted(required_authorities):
        rel = authorities.get(key)
        expected_rel = EXPECTED_AUTHORITIES[key]
        if not isinstance(rel, str) or not rel:
            findings.append(Finding("KF01-ARCH-POLICY-AUTHORITY-MISSING", "BLOCKER", key,
                                    "Required authority path is absent from architecture-policy.toml."))
        elif rel != expected_rel:
            findings.append(Finding("KF01-ARCH-POLICY-AUTHORITY-MISMATCH", "BLOCKER", key,
                                    "Architecture policy points at a different authority than the source guard consumes.",
                                    expected_rel, rel))
        elif not (root / rel).is_file():
            findings.append(Finding("KF01-ARCH-POLICY-AUTHORITY-PATH-MISSING", "BLOCKER", key,
                                    f"Declared authority path does not exist: {rel}."))

    enforcement = data.get("enforcement", {})
    required_true = {
        "require_one_registry_row_per_workspace_member", "require_exact_policy_member_path",
        "require_shipped_dependencies_allowlisted", "require_acyclic_shipped_internal_graph",
        "require_historical_finding_mapping", "require_transitional_edge_register",
        "require_owner_approval_evidence", "require_canonicality_approval_evidence",
        "require_exception_approval_evidence", "require_unique_exception_edge", "require_unique_finding_id",
    }
    if not isinstance(enforcement, dict):
        findings.append(Finding("KF01-ARCH-POLICY-ENFORCEMENT-INVALID", "BLOCKER", str(path),
                                "Architecture policy [enforcement] must be a table."))
        enforcement = {}
    for key in sorted(required_true):
        if enforcement.get(key) is not True:
            findings.append(Finding("KF01-ARCH-POLICY-ENFORCEMENT-DISABLED", "BLOCKER", key,
                                    "Mandatory architecture enforcement flag must be true."))
    required_false = {"unassigned_owner_is_approved", "unassessed_canonicality_is_approved",
                      "historical_pass_status_is_current_evidence", "class_matrix_is_duplicated_in_pre_cargo_guard"}
    for key in sorted(required_false):
        if enforcement.get(key) is not False:
            findings.append(Finding("KF01-ARCH-POLICY-ENFORCEMENT-UNSAFE", "BLOCKER", key,
                                    "This architecture invariant must remain explicitly false."))

    dispositions = data.get("package_dispositions", {})
    listed = dispositions.get("allowed") if isinstance(dispositions, dict) else None
    if not isinstance(listed, list) or not listed or len(listed) != len(set(listed)):
        findings.append(Finding("KF01-ARCH-POLICY-DISPOSITIONS-INVALID", "BLOCKER", str(path),
                                "package_dispositions.allowed must be a non-empty unique string array."))
    elif set(listed) != ALLOWED_DISPOSITIONS:
        findings.append(Finding("KF01-ARCH-POLICY-DISPOSITIONS-DRIFT", "BLOCKER", str(path),
                                "Machine disposition vocabulary differs from the guard's schema contract.",
                                ",".join(sorted(ALLOWED_DISPOSITIONS)), ",".join(sorted(listed))))

    exceptions = data.get("dependency_exceptions", {})
    if not isinstance(exceptions, dict):
        findings.append(Finding("KF01-ARCH-POLICY-EXCEPTIONS-INVALID", "BLOCKER", str(path),
                                "Architecture policy [dependency_exceptions] must be a table."))
        exceptions = {}
    for key in ("require_owner", "require_approval", "require_expiry_phase"):
        if exceptions.get(key) is not True:
            findings.append(Finding("KF01-ARCH-POLICY-EXCEPTION-ENFORCEMENT", "BLOCKER", key,
                                    "Mandatory transitional exception control must be true."))
    required_fields = {"exception_id", "from_package", "from_path", "to_dependency", "owner", "expiry_phase",
                       "expiry_basis", "approval_state", "state", "removal_acceptance", "source_record"}
    configured_fields = exceptions.get("required_fields", [])
    if not isinstance(configured_fields, list) or not required_fields.issubset(set(configured_fields)):
        findings.append(Finding("KF01-ARCH-POLICY-EXCEPTION-FIELDS", "BLOCKER", str(path),
                                "Exception required_fields omits one or more mandatory lifecycle fields."))
    approval_fields = {"approved_by", "approval_reference", "approved_at"}
    configured_approval = exceptions.get("approval_fields", [])
    if not isinstance(configured_approval, list) or not approval_fields.issubset(set(configured_approval)):
        findings.append(Finding("KF01-ARCH-POLICY-EXCEPTION-APPROVAL-FIELDS", "BLOCKER", str(path),
                                "Exception approval_fields must include approver, reference and timestamp."))
    return data, findings


def _read_package(root: Path, member: str, policy_allow: dict[str, Any]) -> Package | None:
    manifest = root / member / "Cargo.toml"
    data, _ = _read_toml(manifest)
    if data is None:
        # Workspace path remains in registry, even when its source is absent.
        entry = next((v for k, v in policy_allow.items() if isinstance(v, dict) and v.get("member") == member), {})
        name = next((k for k, v in policy_allow.items() if isinstance(v, dict) and v.get("member") == member), Path(member).name)
        return Package(name, member, str(entry.get("class", "UNCLASSIFIED")), "", "", False, "", "MISSING", "MISSING")
    pkg = data.get("package", {})
    if not isinstance(pkg, dict):
        return None
    name = pkg.get("name")
    if not isinstance(name, str):
        return None
    desc = pkg.get("description") if isinstance(pkg.get("description"), str) else ""
    version = pkg.get("version")
    if isinstance(version, dict) and version.get("workspace") is True:
        version = "WORKSPACE_INHERITED"
    else:
        version = str(version) if version is not None else "WORKSPACE_INHERITED_OR_UNRESOLVED"
    pol = policy_allow.get(name, {})
    class_name = pol.get("class", "UNCLASSIFIED") if isinstance(pol, dict) else "UNCLASSIFIED"
    publish = pkg.get("publish")
    if publish is False:
        publish_setting = "DISABLED"
    elif publish is True:
        publish_setting = "ENABLED"
    elif isinstance(publish, list):
        publish_setting = "REGISTRY_ALLOWLIST"
    else:
        publish_setting = "UNSPECIFIED_CARGO_DEFAULT"
    readme = pkg.get("readme")
    if isinstance(readme, str):
        readme_setting = readme
    elif isinstance(readme, dict) and readme.get("workspace") is True:
        readme_setting = "WORKSPACE_INHERITED"
    elif readme is True:
        readme_setting = "LOCAL_README_REQUIRED"
    else:
        readme_setting = "UNSPECIFIED"
    return Package(name, member, str(class_name), desc, version, True, _sha256(manifest), publish_setting, readme_setting)


def _workspace_aliases(root: Path, root_data: dict[str, Any], package_by_path: dict[str, str]) -> tuple[dict[str, str], dict[str, str], list[Finding]]:
    aliases: dict[str, str] = {}
    path_aliases: dict[str, str] = {}
    findings: list[Finding] = []
    deps = root_data.get("workspace", {}).get("dependencies", {})
    if not isinstance(deps, dict):
        return aliases, path_aliases, findings
    for alias, raw in deps.items():
        spec = raw if isinstance(raw, dict) else {}
        package_name = spec.get("package", alias)
        if not isinstance(package_name, str):
            continue
        path_value = spec.get("path")
        if isinstance(path_value, str):
            # Only path-bearing workspace dependencies are internal package
            # aliases. Workspace-inherited crates such as serde remain external.
            target = (root / path_value).resolve()
            target_key = _normalise_path(target, root)
            aliases[alias] = package_name
            if target_key in package_by_path:
                actual_package = package_by_path[target_key]
                if actual_package != package_name:
                    findings.append(Finding("KF01-ALIAS-PACKAGE-MISMATCH", "BLOCKER", alias,
                        f"Workspace dependency alias resolves to {actual_package}, but `package` says {package_name}.", package_name, actual_package))
                path_aliases[alias] = actual_package
    return aliases, path_aliases, findings


def _resolve_dependency(root: Path, member: str, dep_alias: str, spec: Any,
                        workspace_deps: dict[str, Any], aliases: dict[str, str],
                        packages_by_name: dict[str, Package]) -> tuple[str | None, bool, str | None]:
    """Return (internal package, is_internal, unresolved local path)."""
    effective = spec
    if isinstance(spec, dict) and spec.get("workspace") is True:
        effective = workspace_deps.get(dep_alias)
        if effective is None:
            return None, False, "workspace dependency alias is missing from root manifest"
    effective_dict = effective if isinstance(effective, dict) else {}
    if isinstance(effective_dict.get("path"), str):
        if isinstance(spec, dict) and spec.get("workspace") is True:
            target = (root / effective_dict["path"]).resolve()
        else:
            # Cargo resolves a direct relative path from the member directory.
            target = (root / member / effective_dict["path"]).resolve()
        manifest, _ = _read_toml(target / "Cargo.toml")
        if manifest is None:
            return None, True, effective_dict["path"]
        pkg = manifest.get("package", {})
        target_name = pkg.get("name") if isinstance(pkg, dict) else None
        if isinstance(target_name, str):
            return target_name, True, None
        return None, True, effective_dict["path"]
    if dep_alias in aliases:
        actual = aliases[dep_alias]
        if actual in packages_by_name:
            return actual, True, None
        # `package` may name a local crate which is deliberately absent in this archive.
        return actual, True, None
    package_override = effective_dict.get("package")
    if isinstance(package_override, str) and package_override in packages_by_name:
        return package_override, True, None
    if dep_alias in packages_by_name:
        return dep_alias, True, None
    if isinstance(package_override, str) and package_override.startswith(("eghil-", "eghil-")):
        return package_override, True, None
    return None, False, None


def _find_cycles(graph: dict[str, set[str]]) -> list[list[str]]:
    color: dict[str, int] = {}
    stack: list[str] = []
    cycles: list[list[str]] = []
    seen: set[tuple[str, ...]] = set()
    def visit(node: str) -> None:
        color[node] = 1; stack.append(node)
        for nxt in sorted(graph.get(node, set())):
            if color.get(nxt, 0) == 0:
                visit(nxt)
            elif color.get(nxt) == 1:
                i = stack.index(nxt)
                cycle = tuple(stack[i:] + [nxt])
                canonical = min(tuple(cycle[j:-1] + cycle[:j] + (cycle[j],)) for j in range(len(cycle)-1))
                if canonical not in seen:
                    seen.add(canonical); cycles.append(list(canonical))
        stack.pop(); color[node] = 2
    for node in sorted(graph):
        if color.get(node, 0) == 0:
            visit(node)
    return cycles


def _read_csv(path: Path) -> list[dict[str, str]]:
    if not path.is_file():
        return []
    with path.open(newline="", encoding="utf-8-sig") as fh:
        return list(csv.DictReader(fh))


def _write_csv(path: Path, rows: list[dict[str, Any]], fields: list[str]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", newline="", encoding="utf-8") as fh:
        writer = csv.DictWriter(fh, fieldnames=fields, extrasaction="ignore")
        writer.writeheader()
        for row in rows:
            writer.writerow({k: row.get(k, "") for k in fields})


def build_catalog(root: Path, packages: list[Package]) -> list[dict[str, str]]:
    rows = []
    for p in sorted(packages, key=lambda x: x.name):
        rows.append({
            "package_name": p.name,
            "workspace_member_path": p.member,
            "topology_class": p.class_name,
            "proposed_ownership_domain": DOMAIN_BY_CLASS.get(p.class_name, "UNCLASSIFIED_REQUIRES_REVIEW"),
            "accountable_owner": "UNASSIGNED",
            "owner_approval_state": "NOT_APPROVED",
            "canonicality": "NOT_ASSESSED",
            "canonicality_approval_state": "NOT_ASSESSED",
            "target_disposition": "REVIEW_REQUIRED",
            "owner_approval_reference": "",
            "owner_approved_by": "",
            "owner_approved_at": "",
            "canonicality_decision_reference": "",
            "canonicality_approved_by": "",
            "canonicality_approved_at": "",
            "manifest_present": str(p.manifest_present).lower(),
            "manifest_sha256": p.manifest_sha256,
            "version": p.version,
            "publish_setting": p.publish_setting,
            "readme_setting": p.readme_setting,
            "description": p.description,
            "source_of_class": "deps-policy.toml",
            "decision_record": "PENDING_KF01_REVIEW",
        })
    return rows


def _within(rel: str, parent: str) -> bool:
    rel = rel.strip("/")
    parent = parent.strip("/")
    return rel == parent or rel.startswith(parent + "/")


def _source_manifest_coverage(root: Path, members: list[str], excludes: list[str]) -> list[str]:
    """Return package manifests not declared as workspace members or excludes."""
    unclassified: list[str] = []
    for current, dirs, names in os.walk(root):
        dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS and d != "dist")
        if "Cargo.toml" not in names:
            continue
        manifest_dir = Path(current)
        rel = manifest_dir.relative_to(root).as_posix()
        if rel == "." or rel in members or any(_within(rel, e) for e in excludes):
            continue
        data, _ = _read_toml(manifest_dir / "Cargo.toml")
        if data is not None and isinstance(data.get("package"), dict):
            unclassified.append(rel)
    return sorted(unclassified)


def audit(root: Path, registry_path: Path | None = None,
          findings_path: Path | None = None, exceptions_path: Path | None = None) -> Audit:
    root = root.resolve()
    findings: list[Finding] = []
    root_data, policy_data, members, workspace = _load_workspace(root)
    architecture_policy, policy_findings = _load_architecture_policy(root)
    findings.extend(policy_findings)
    allowed_dispositions = set(architecture_policy.get("package_dispositions", {}).get("allowed", [])) if architecture_policy else set(ALLOWED_DISPOSITIONS)
    excludes_raw = workspace.get("exclude", [])
    excludes = [x.replace("\\", "/").strip("/") for x in excludes_raw if isinstance(x, str)] if isinstance(excludes_raw, list) else []
    allow = policy_data.get("allow", {})
    if not isinstance(allow, dict):
        raise RuntimeError("deps-policy.toml has no valid [allow] table")

    packages: list[Package] = []
    package_by_path: dict[str, str] = {}
    package_name_to_paths: dict[str, list[str]] = defaultdict(list)
    member_to_package: dict[str, str] = {}
    for member in members:
        p = _read_package(root, member, allow)
        if p is None:
            findings.append(Finding("KF01-PACKAGE-MANIFEST-INVALID", "BLOCKER", member,
                                    "Workspace member manifest is missing, invalid or lacks [package]."))
            pol_name = next((k for k, v in allow.items() if isinstance(v, dict) and v.get("member") == member), None)
            if pol_name:
                p = Package(pol_name, member, str(allow[pol_name].get("class", "UNCLASSIFIED")), "", "", False, "", "MISSING", "MISSING")
            else:
                continue
        packages.append(p)
        member_to_package[member] = p.name
        package_name_to_paths[p.name].append(member)
        if p.manifest_present:
            package_by_path[member] = p.name
        else:
            findings.append(Finding("KF01-MEMBER-SOURCE-MISSING", "BLOCKER", member,
                                    "Workspace member has no source Cargo.toml; ownership cannot be finalized."))

    for name, paths in sorted(package_name_to_paths.items()):
        if len(paths) > 1:
            findings.append(Finding("KF01-DUPLICATE-PACKAGE-NAME", "BLOCKER", name,
                                    f"Package name appears at multiple workspace paths: {', '.join(paths)}."))

    # Package-level allowlist and class declaration completeness.
    present_names = {p.name for p in packages if p.manifest_present}
    declared_names = {p.name for p in packages}
    for p in packages:
        entry = allow.get(p.name)
        if not isinstance(entry, dict):
            findings.append(Finding("KF01-POLICY-ENTRY-MISSING", "BLOCKER", p.name,
                                    "Workspace package has no matching deps-policy.toml entry."))
            continue
        if entry.get("member") != p.member:
            findings.append(Finding("KF01-POLICY-MEMBER-MISMATCH", "BLOCKER", p.name,
                                    "deps-policy.toml member path differs from Cargo workspace path.",
                                    p.member, str(entry.get("member"))))
        if entry.get("class") != p.class_name or p.class_name not in DOMAIN_BY_CLASS:
            findings.append(Finding("KF01-POLICY-CLASS-INVALID", "BLOCKER", p.name,
                                    "Package topology class is missing or unknown.", "known class", p.class_name))
    for name, entry in allow.items():
        if name not in declared_names:
            member = entry.get("member", "") if isinstance(entry, dict) else ""
            findings.append(Finding("KF01-POLICY-ORPHAN-ENTRY", "WARNING", name,
                                    "Policy entry does not correspond to a current workspace member.", member, "no matching member"))

    # Resolve workspace dependency aliases to actual package names and inspect shipped edges.
    workspace_deps = workspace.get("dependencies", {}) if isinstance(workspace.get("dependencies", {}), dict) else {}
    aliases, path_aliases, alias_findings = _workspace_aliases(root, root_data, package_by_path)
    findings.extend(alias_findings)
    package_by_name = {p.name: p for p in packages if p.manifest_present}
    graph: dict[str, set[str]] = {name: set() for name in package_by_name}
    edges: list[dict[str, str]] = []
    for p in packages:
        if not p.manifest_present:
            continue
        manifest_data, error = _read_toml(root / p.member / "Cargo.toml")
        if manifest_data is None:
            continue
        entry = allow.get(p.name, {})
        allowed_internal = set(entry.get("platform", [])) if isinstance(entry, dict) else set()
        allowed_external = set(entry.get("externals", [])) if isinstance(entry, dict) else set()
        for section, dep_table in _manifest_sections(manifest_data):
            for dep_alias, spec in dep_table.items():
                internal_name, is_internal, missing_path = _resolve_dependency(
                    root, p.member, dep_alias, spec, workspace_deps, aliases, package_by_name
                )
                if missing_path:
                    findings.append(Finding("KF01-DEPENDENCY-TARGET-MISSING", "BLOCKER",
                        f"{p.name}:{dep_alias}", f"Local dependency target is missing: {missing_path}.",
                        missing_path, "missing"))
                    continue
                if is_internal:
                    edges.append({"from": p.name, "to": internal_name or dep_alias,
                                  "alias": dep_alias, "section": section, "kind": "internal"})
                    if internal_name in package_by_name:
                        graph[p.name].add(internal_name)
                    if section != "dev-dependencies" and not section.endswith(".dev-dependencies") and dep_alias not in allowed_internal:
                        findings.append(Finding("KF01-DEPENDENCY-EDGE-UNREVIEWED", "BLOCKER",
                            f"{p.name}->{dep_alias}", f"Shipped internal dependency `{dep_alias}` is not declared in this package's deps-policy allowlist.",
                            "listed in allow.platform", "not listed"))
                else:
                    edges.append({"from": p.name, "to": dep_alias, "alias": dep_alias,
                                  "section": section, "kind": "external"})
                    if section != "dev-dependencies" and not section.endswith(".dev-dependencies") and dep_alias not in allowed_external:
                        findings.append(Finding("KF01-EXTERNAL-DEPENDENCY-UNREVIEWED", "BLOCKER",
                            f"{p.name}->{dep_alias}", f"Shipped external dependency `{dep_alias}` is not declared in this package's deps-policy allowlist.",
                            "listed in allow.externals", "not listed"))

    dependency_cycles = _find_cycles(graph)
    for cycle in dependency_cycles:
        findings.append(Finding("KF01-DEPENDENCY-CYCLE", "BLOCKER", " -> ".join(cycle),
                                "Cycle found in direct shipped internal package dependencies."))

    unclassified_manifests = _source_manifest_coverage(root, members, excludes)
    for member_path in unclassified_manifests:
        findings.append(Finding("KF01-UNCLASSIFIED-PACKAGE-MANIFEST", "BLOCKER", member_path,
                                "Package manifest exists outside workspace.members and workspace.exclude."))

    # Validate the source-generated package ownership registry. Registry rows may
    # deliberately remain unassigned; that is a warning and an explicit gap, not PASS.
    if registry_path is None:
        registry_path = root / DEFAULT_REGISTRY
    elif not registry_path.is_absolute():
        registry_path = root / registry_path
    registry_rows = _read_csv(registry_path)
    if not registry_rows:
        findings.append(Finding("KF01-OWNERSHIP-REGISTRY-MISSING", "BLOCKER", str(registry_path.relative_to(root) if registry_path.is_relative_to(root) else registry_path),
                                "Package ownership registry is missing or empty."))
    else:
        by_member: dict[str, list[dict[str, str]]] = defaultdict(list)
        for row in registry_rows:
            by_member[row.get("workspace_member_path", "")].append(row)
        for p in packages:
            rows = by_member.get(p.member, [])
            if len(rows) != 1:
                findings.append(Finding("KF01-OWNERSHIP-REGISTRY-COVERAGE", "BLOCKER", p.member,
                                        f"Expected exactly one ownership row; found {len(rows)}."))
                continue
            row = rows[0]
            if row.get("package_name") != p.name or row.get("topology_class") != p.class_name:
                findings.append(Finding("KF01-OWNERSHIP-REGISTRY-DRIFT", "BLOCKER", p.member,
                                        "Ownership registry package/class differs from Cargo/deps-policy source.",
                                        f"{p.name}:{p.class_name}", f"{row.get('package_name')}:{row.get('topology_class')}"))
            owner = row.get("accountable_owner", "UNASSIGNED")
            owner_approval = row.get("owner_approval_state", "NOT_APPROVED")
            if owner in ("", "UNASSIGNED", "TBD"):
                findings.append(Finding("KF01-OWNER-UNASSIGNED", "WARNING", p.name,
                                        "No accountable package owner has been explicitly assigned."))
                if owner_approval == "APPROVED":
                    findings.append(Finding("KF01-OWNER-APPROVAL-CONTRADICTION", "BLOCKER", p.name,
                                            "Owner approval is marked APPROVED while no accountable owner is assigned."))
            elif owner_approval != "APPROVED":
                findings.append(Finding("KF01-OWNER-APPROVAL-PENDING", "WARNING", p.name,
                                        "An owner name is present but has no explicit approval state."))
            elif any(not row.get(key) for key in ("owner_approval_reference", "owner_approved_by", "owner_approved_at")):
                findings.append(Finding("KF01-OWNER-APPROVAL-EVIDENCE-INCOMPLETE", "BLOCKER", p.name,
                                        "Approved package owner lacks approval reference, approver or timestamp."))
            canonicality = row.get("canonicality", "NOT_ASSESSED")
            canonicality_approval = row.get("canonicality_approval_state", "NOT_ASSESSED")
            if canonicality in ("", "NOT_ASSESSED", "UNASSESSED"):
                findings.append(Finding("KF01-CANONICALITY-UNASSESSED", "WARNING", p.name,
                                        "Canonical/facade/adapter/bridge disposition has not been approved."))
                if canonicality_approval == "APPROVED":
                    findings.append(Finding("KF01-CANONICALITY-APPROVAL-CONTRADICTION", "BLOCKER", p.name,
                                            "Canonicality is unassessed while its approval state is APPROVED."))
            elif canonicality not in allowed_dispositions:
                findings.append(Finding("KF01-CANONICALITY-INVALID", "BLOCKER", p.name,
                                        "Canonicality/disposition value is not in the architecture vocabulary.",
                                        ",".join(sorted(ALLOWED_DISPOSITIONS)), canonicality))
            elif canonicality_approval != "APPROVED":
                findings.append(Finding("KF01-CANONICALITY-APPROVAL-PENDING", "WARNING", p.name,
                                        "A target disposition is proposed but not explicitly approved."))
            elif any(not row.get(key) for key in ("canonicality_decision_reference", "canonicality_approved_by", "canonicality_approved_at")):
                findings.append(Finding("KF01-CANONICALITY-APPROVAL-EVIDENCE-INCOMPLETE", "BLOCKER", p.name,
                                        "Approved package disposition lacks decision reference, approver or timestamp."))
            disposition = row.get("target_disposition", "REVIEW_REQUIRED")
            if disposition not in allowed_dispositions:
                findings.append(Finding("KF01-TARGET-DISPOSITION-INVALID", "BLOCKER", p.name,
                                        "Target disposition is outside the approved vocabulary.",
                                        ",".join(sorted(ALLOWED_DISPOSITIONS)), disposition))
        extra = sorted(set(by_member) - set(members))
        for member in extra:
            findings.append(Finding("KF01-OWNERSHIP-REGISTRY-ORPHAN", "BLOCKER", member,
                                    "Ownership registry row is not a declared workspace member."))

    # Reconcile the seven historical P00 findings. A row in this register is a
    # disposition proposal, not closure evidence.
    if findings_path is None:
        findings_path = root / DEFAULT_FINDINGS
    elif not findings_path.is_absolute():
        findings_path = root / findings_path
    disposition_rows = _read_csv(findings_path)
    if not disposition_rows:
        findings.append(Finding("KF01-FINDING-DISPOSITION-MISSING", "BLOCKER", str(findings_path),
                                "Historical duplicate/disconnected/orphan findings have no disposition register."))
    else:
        finding_ids = [r.get("finding_id", "") for r in disposition_rows]
        if len(finding_ids) != len(set(finding_ids)):
            findings.append(Finding("KF01-FINDING-DUPLICATE-ID", "BLOCKER", str(findings_path),
                                    "Finding disposition register contains duplicate finding IDs."))
        for row in disposition_rows:
            finding_id = row.get("finding_id", "unknown")
            state = row.get("decision_state", "PENDING")
            if state not in APPROVED_FINDING_STATES:
                findings.append(Finding("KF01-FINDING-DECISION-PENDING", "WARNING", finding_id,
                                        "Historical finding has a proposal but no approved architecture-board decision."))
            else:
                missing_decision = [key for key in ("owner", "decision_reference", "decision_approver") if not row.get(key)]
                if missing_decision:
                    findings.append(Finding("KF01-FINDING-DECISION-EVIDENCE-INCOMPLETE", "BLOCKER", finding_id,
                                            f"Approved finding decision lacks: {', '.join(missing_decision)}."))
        baseline_path = root / BASELINE_FINDINGS
        baseline_rows = _read_csv(baseline_path)
        expected_ids = {r.get("FindingID", "") for r in baseline_rows if r.get("FindingID")}
        registered_ids = {r.get("finding_id", "") for r in disposition_rows}
        for missing_id in sorted(expected_ids - registered_ids):
            findings.append(Finding("KF01-HISTORICAL-FINDING-UNMAPPED", "BLOCKER", missing_id,
                                    "P00 source finding has no KF-01 disposition record."))

    if exceptions_path is None:
        exceptions_path = root / DEFAULT_EXCEPTIONS
    elif not exceptions_path.is_absolute():
        exceptions_path = root / exceptions_path
    exception_rows = _read_csv(exceptions_path)
    if not exception_rows:
        findings.append(Finding("KF01-EXCEPTION-REGISTER-MISSING", "BLOCKER", str(exceptions_path),
                                "Transitional dependency exceptions have no lifecycle register."))
    else:
        exception_ids = [r.get("exception_id", "") for r in exception_rows]
        exception_edges = [(r.get("from_path", r.get("from_package", "")), r.get("to_dependency", "")) for r in exception_rows]
        if len(exception_ids) != len(set(exception_ids)):
            findings.append(Finding("KF01-EXCEPTION-DUPLICATE-ID", "BLOCKER", str(exceptions_path),
                                    "Transitional exception register contains duplicate exception IDs."))
        if len(exception_edges) != len(set(exception_edges)):
            findings.append(Finding("KF01-EXCEPTION-DUPLICATE-EDGE", "BLOCKER", str(exceptions_path),
                                    "A source-to-dependency edge has more than one exception record."))
        for row in exception_rows:
            exception_id = row.get("exception_id", "unknown")
            exception_policy = architecture_policy.get("dependency_exceptions", {}) if architecture_policy else {}
            required = exception_policy.get("required_fields", ["exception_id", "from_package", "from_path", "to_dependency", "owner", "expiry_phase", "expiry_basis", "approval_state", "state", "removal_acceptance", "source_record"])
            missing = [k for k in required if not row.get(k)]
            if missing:
                findings.append(Finding("KF01-EXCEPTION-RECORD-INCOMPLETE", "BLOCKER", exception_id,
                                        f"Exception record lacks required fields: {', '.join(missing)}."))
            owner = row.get("owner", "")
            approved = row.get("approval_state") == "APPROVED"
            if not approved or owner in {"", "UNASSIGNED", "TBD"}:
                findings.append(Finding("KF01-EXCEPTION-APPROVAL-PENDING", "WARNING", exception_id,
                                        "Transitional edge is recorded but is not owner-approved."))
                if approved and owner in {"", "UNASSIGNED", "TBD"}:
                    findings.append(Finding("KF01-EXCEPTION-APPROVAL-CONTRADICTION", "BLOCKER", exception_id,
                                            "Exception approval is marked APPROVED without an accountable owner."))
            elif any(not row.get(key) for key in (exception_policy.get("approval_fields", ["approved_by", "approval_reference", "approved_at"]))):
                findings.append(Finding("KF01-EXCEPTION-APPROVAL-EVIDENCE-INCOMPLETE", "BLOCKER", exception_id,
                                        "Approved exception must include approver, approval reference and approval timestamp."))
        baseline_path = root / BASELINE_EXCEPTIONS
        baseline_rows = _read_csv(baseline_path)
        expected_edges = {(r.get("Crate", ""), r.get("Dependency", "")) for r in baseline_rows}
        registered_edges = {(r.get("from_path", r.get("from_package", "")), r.get("to_dependency", "")) for r in exception_rows}
        for edge in sorted(expected_edges - registered_edges):
            findings.append(Finding("KF01-HISTORICAL-EDGE-UNMAPPED", "BLOCKER", f"{edge[0]}->{edge[1]}",
                                    "P02 dependency-violation source row has no transitional-edge record."))

    facts = {
        "workspace_member_count": len(members),
        "present_member_manifests": sum(1 for p in packages if p.manifest_present),
        "missing_member_manifests": [p.member for p in packages if not p.manifest_present],
        "workspace_exclude_count": len(excludes),
        "unclassified_source_manifests": unclassified_manifests,
        "policy_entry_count": len(allow),
        "package_registry_count": len(registry_rows),
        "dependency_edge_count": len(edges),
        "internal_dependency_edge_count": sum(1 for e in edges if e["kind"] == "internal"),
        "external_dependency_edge_count": sum(1 for e in edges if e["kind"] == "external"),
        "dependency_cycle_count": len(dependency_cycles),
        "unreviewed_internal_dependency_count": sum(1 for f in findings if f.code == "KF01-DEPENDENCY-EDGE-UNREVIEWED"),
        "unreviewed_external_dependency_count": sum(1 for f in findings if f.code == "KF01-EXTERNAL-DEPENDENCY-UNREVIEWED"),
        "finding_disposition_count": len(disposition_rows),
        "transitional_exception_count": len(exception_rows),
        "accountable_owner_coverage": round(sum(1 for r in registry_rows if r.get("accountable_owner") not in {"", "UNASSIGNED", "TBD"} and r.get("owner_approval_state") == "APPROVED" and all(r.get(k) for k in ("owner_approval_reference", "owner_approved_by", "owner_approved_at"))) / max(1, len(registry_rows)), 4),
        "approved_canonicality_coverage": round(sum(1 for r in registry_rows if r.get("canonicality") in allowed_dispositions and r.get("canonicality") != "REVIEW_REQUIRED" and r.get("canonicality_approval_state") == "APPROVED" and all(r.get(k) for k in ("canonicality_decision_reference", "canonicality_approved_by", "canonicality_approved_at"))) / max(1, len(registry_rows)), 4),
        "historical_findings_decided": sum(1 for r in disposition_rows if r.get("decision_state") in APPROVED_FINDING_STATES and all(r.get(k) for k in ("owner", "decision_reference", "decision_approver"))),
        "transitional_exceptions_approved": sum(1 for r in exception_rows if r.get("approval_state") == "APPROVED" and r.get("owner") not in {"", "UNASSIGNED", "TBD"} and all(r.get(k) for k in ("approved_by", "approval_reference", "approved_at", "expiry_phase", "expiry_basis", "removal_acceptance"))),
        "cargo_available": shutil.which("cargo") is not None,
        "rustc_available": shutil.which("rustc") is not None,
        "python_version": sys.version.split()[0],
        "platform": platform.platform(),
        "class_matrix_authority": "automation/eghil-analyzer/src/lib.rs",
        "architecture_policy_status": architecture_policy.get("status", "MISSING") if architecture_policy else "MISSING",
    }
    findings.sort(key=lambda f: (f.severity != "BLOCKER", f.code, f.subject))
    return Audit(root, findings, packages, edges, facts, _fingerprint(root))


def write_catalog(root: Path, packages: list[Package], registry_path: Path | None = None) -> None:
    """Refresh source-derived package facts without erasing human decisions.

    Existing owner/disposition decisions and any non-source custom columns are
    preserved by workspace member path. If a package disappears or changes
    identity, the writer refuses to discard/reassign its review record.
    """
    path = registry_path or (root / DEFAULT_REGISTRY)
    if not path.is_absolute():
        path = root / path
    generated_rows = build_catalog(root, packages)
    generated_fields = list(generated_rows[0].keys()) if generated_rows else []
    existing_rows = _read_csv(path)
    existing_by_member: dict[str, dict[str, str]] = {}
    for row in existing_rows:
        member = row.get("workspace_member_path", "")
        if not member or member in existing_by_member:
            raise RuntimeError(f"Existing ownership registry has a missing or duplicate member key: {member!r}")
        existing_by_member[member] = row

    current_members = {p.member for p in packages}
    stale_members = sorted(set(existing_by_member) - current_members)
    if stale_members:
        raise RuntimeError(
            "Refusing to discard existing human package decisions for no-longer-declared members: "
            + ", ".join(stale_members)
        )

    manual_fields = {
        "accountable_owner", "owner_approval_state", "owner_approval_reference", "owner_approved_by", "owner_approved_at",
        "canonicality", "canonicality_approval_state", "canonicality_decision_reference",
        "canonicality_approved_by", "canonicality_approved_at", "target_disposition", "decision_record",
    }
    merged_rows: list[dict[str, str]] = []
    all_fields = list(generated_fields)
    for old in existing_rows:
        for key in old:
            if key not in all_fields:
                all_fields.append(key)

    for generated in generated_rows:
        member = generated["workspace_member_path"]
        old = existing_by_member.get(member)
        merged = dict(generated)
        if old:
            if old.get("package_name") != generated["package_name"]:
                raise RuntimeError(
                    f"Package identity changed at {member}: {old.get('package_name')!r} -> "
                    f"{generated['package_name']!r}; review and migrate ownership explicitly."
                )
            for key, value in old.items():
                if key in manual_fields or key not in generated_fields:
                    merged[key] = value
        merged_rows.append(merged)

    _write_csv(path, merged_rows, all_fields)


def write_dot(path: Path, packages: list[Package], edges: list[dict[str, str]]) -> None:
    present = {p.name for p in packages if p.manifest_present}
    lines = ["digraph EGHIL_Package_Dependencies {", "  rankdir=LR;", "  graph [label=\"KF-01 shipped package dependency graph (source-derived)\", labelloc=t];"]
    for p in sorted(packages, key=lambda x: x.name):
        if p.manifest_present:
            safe = p.name.replace('"', '\\"')
            lines.append(f'  "{safe}" [label="{safe}\\n{p.class_name}"];')
    for edge in sorted(edges, key=lambda e: (e["from"], e["to"], e["section"])):
        if edge["kind"] != "internal" or edge["to"] not in present:
            continue
        lines.append(f'  "{edge["from"]}" -> "{edge["to"]}" [label="{edge["alias"]}"];')
    lines.append("}")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def print_report(a: Audit, verbose: bool = False) -> None:
    print(f"KF-01 architecture audit: {a.status}")
    print(f"Workspace members: {a.facts['workspace_member_count']} ({a.facts['present_member_manifests']} manifests present)")
    print(f"Dependency edges: {a.facts['dependency_edge_count']} ({a.facts['internal_dependency_edge_count']} internal, {a.facts['external_dependency_edge_count']} external)")
    print(f"Ownership coverage: {a.facts['accountable_owner_coverage']:.1%}; approved canonicality: {a.facts['approved_canonicality_coverage']:.1%}")
    for f in a.blockers:
        print(f"[BLOCKER] {f.code} {f.subject}: {f.message}")
    if a.warnings:
        print("Warnings by code:")
        for code, count in _count_codes(a.warnings).items():
            print(f"  {code}: {count}")
    if verbose:
        for f in a.warnings:
            print(f"[WARNING] {f.code} {f.subject}: {f.message}")
    print(f"Summary: {len(a.blockers)} blocker(s), {len(a.warnings)} warning(s)")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--report", type=Path, help="write JSON audit result")
    parser.add_argument("--dot", type=Path, help="write dependency graph in Graphviz DOT format")
    parser.add_argument("--write-catalog", action="store_true", help="regenerate source-derived package catalog")
    parser.add_argument("--json", action="store_true")
    parser.add_argument("--verbose", action="store_true", help="print every review warning")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    try:
        # --write-catalog is a deliberate, explicit write. First build package
        # inventory from manifests and policy; it does not assign human ownership.
        if args.write_catalog:
            root_data, policy_data, members, _ = _load_workspace(root)
            allow = policy_data.get("allow", {})
            packages = [_read_package(root, m, allow) for m in members]
            packages = [p for p in packages if p is not None]
            write_catalog(root, packages)
        result = audit(root)
    except Exception as exc:
        print(f"KF-01 audit could not run: {exc}", file=sys.stderr)
        return 2
    if args.report:
        out = args.report if args.report.is_absolute() else root / args.report
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps(result.to_dict(), indent=2, sort_keys=True) + "\n", encoding="utf-8")
    if args.dot:
        out_dot = args.dot if args.dot.is_absolute() else root / args.dot
        write_dot(out_dot, result.packages, result.edges)
    if args.json:
        print(json.dumps(result.to_dict(), indent=2, sort_keys=True))
    else:
        print_report(result, verbose=args.verbose)
        if args.report:
            print(f"JSON report: {out}")
        if args.dot:
            print(f"Dependency graph: {out_dot}")
    return 1 if result.blockers else 0

if __name__ == "__main__":
    raise SystemExit(main())
