#!/usr/bin/env python3
"""Static closure auditor for KF06 Durable Workflow Runtime.

This tool deliberately does not execute Cargo, SQL, Redis, chaos or performance
qualification. It detects repository-level blockers and reports runtime gates as
NOT_RUN/BLOCKED; source presence is never promoted to production acceptance.
"""
from __future__ import annotations

import argparse
import json
import re
import shutil
import sys
import tomllib
from pathlib import Path
from typing import Any

COMMIT_STORE = "WorkflowRecoveryOperationCommitStore"
HOST_SERVICE_TYPES = {
    "workflow_dispatcher": "WorkflowDispatcher",
    "job_bridge": "WorkflowJobWorker",
    "timer_worker": "WorkflowTimerWorker",
    "deadline_sweeper": "WorkflowDeadlineSweeper",
    "approval_expiry_sweeper": "WorkflowApprovalExpirySweeper",
    "event_wait_service": "WorkflowEventWaitService",
    "recovery_expiry_sweeper": "WorkflowOperatorRecoveryExpirySweeper",
    "recovery_executor": "WorkflowRecoveryOperationExecutor",
    "compensation_runner": "WorkflowCompensationRunner",
}


def _read_toml(path: Path) -> dict[str, Any] | None:
    try:
        with path.open("rb") as handle:
            value = tomllib.load(handle)
        return value if isinstance(value, dict) else None
    except (OSError, tomllib.TOMLDecodeError):
        return None


def _all_rust_manifests(root: Path) -> list[Path]:
    excluded = {"target", ".git", ".venv", "node_modules"}
    found: list[Path] = []
    for path in root.rglob("Cargo.toml"):
        if any(part in excluded for part in path.relative_to(root).parts):
            continue
        found.append(path)
    return found


def _workspace_integrity(root: Path) -> dict[str, Any]:
    manifest = root / "Cargo.toml"
    parsed = _read_toml(manifest)
    if parsed is None:
        return {
            "root_manifest": "INVALID_OR_MISSING",
            "missing_members": [],
            "missing_workspace_path_dependencies": [],
            "orphan_local_lock_packages": [],
        }

    workspace = parsed.get("workspace", {})
    members = workspace.get("members", []) if isinstance(workspace, dict) else []
    missing_members: list[str] = []
    for member in members if isinstance(members, list) else []:
        if not isinstance(member, str) or any(ch in member for ch in "*?["):
            continue
        if not (root / member / "Cargo.toml").is_file():
            missing_members.append(member)

    missing_deps: list[dict[str, str]] = []
    workspace_deps = workspace.get("dependencies", {}) if isinstance(workspace, dict) else {}
    for name, value in workspace_deps.items() if isinstance(workspace_deps, dict) else []:
        if isinstance(value, dict) and isinstance(value.get("path"), str):
            target = root / value["path"]
            if not (target / "Cargo.toml").is_file():
                missing_deps.append({"dependency": name, "path": value["path"]})

    packages: set[str] = set()
    for cargo_manifest in _all_rust_manifests(root):
        data = _read_toml(cargo_manifest)
        if not data:
            continue
        package = data.get("package")
        if isinstance(package, dict) and isinstance(package.get("name"), str):
            packages.add(package["name"])
    lock = _read_toml(root / "Cargo.lock") or {}
    orphan_local: list[str] = []
    for package in lock.get("package", []) if isinstance(lock.get("package", []), list) else []:
        if isinstance(package, dict) and package.get("source") is None:
            name = package.get("name")
            if isinstance(name, str) and name not in packages:
                orphan_local.append(name)

    return {
        "root_manifest": "PRESENT",
        "workspace_member_count": len(members) if isinstance(members, list) else 0,
        "missing_members": sorted(set(missing_members)),
        "missing_workspace_path_dependencies": sorted(
            missing_deps, key=lambda row: (row["dependency"], row["path"])
        ),
        "orphan_local_lock_packages": sorted(set(orphan_local)),
    }


def _impl_exists(root: Path, engine: str) -> bool:
    base = root / "crates" / "adapters" / "src" / "database" / engine / "workflow_storage"
    if not base.is_dir():
        return False
    pattern = re.compile(
        r"impl\s+(?:[\w:<>]+\s+for\s+)?WorkflowRecoveryOperationCommitStore\s+for\s+"
        r"(?:\w+::)*\w+",
        re.MULTILINE,
    )
    return any(pattern.search(path.read_text(encoding="utf-8", errors="replace"))
               for path in base.rglob("*.rs"))


def _host_wiring(root: Path) -> dict[str, bool]:
    base = root / "examples" / "keel-host-worker" / "src"
    corpus = "\n".join(
        path.read_text(encoding="utf-8", errors="replace")
        for path in base.rglob("*.rs")
    ) if base.exists() else ""
    return {key: symbol in corpus for key, symbol in HOST_SERVICE_TYPES.items()}


def _cont06_open_items(root: Path) -> list[str]:
    path = root / "BACKLOG.md"
    if not path.is_file():
        return ["BACKLOG.md missing"]
    text = path.read_text(encoding="utf-8", errors="replace")
    start = text.find("### CONT-06 — Security, resilience, performance and operations")
    end = text.find("### KF06-FINAL — Release acceptance", start + 1)
    if start < 0 or end < 0:
        return ["CONT-06 or KF06-FINAL section missing from BACKLOG.md"]
    section = text[start:end]
    return [line.strip()[6:] for line in section.splitlines() if line.strip().startswith("- [ ] ")]


def _migration_v12(root: Path) -> dict[str, Any]:
    manifest = root / "database" / "migrations-pairs" / "manifest.toml"
    parsed = _read_toml(manifest)
    if parsed is None:
        return {"manifest": "INVALID_OR_MISSING", "v12": "NOT_CHECKED", "missing_files": []}
    entries = parsed.get("migration", [])
    target = next((item for item in entries if isinstance(item, dict)
                   and item.get("name") == "20261122000012_kf06_recovery_execution"), None)
    if target is None:
        return {"manifest": "PARSED", "v12": "NOT_REGISTERED", "missing_files": []}
    names = [target.get(k) for k in ("up", "down", "mysql_up", "mysql_down")]
    missing = [name for name in names if not isinstance(name, str)
               or not (manifest.parent / name).is_file()]
    return {
        "manifest": "PARSED",
        "v12": "REGISTERED" if not missing else "INCOMPLETE",
        "missing_files": missing,
    }


def audit_repository(root: Path) -> dict[str, Any]:
    root = root.resolve()
    workspace = _workspace_integrity(root)
    host = _host_wiring(root)
    pg_commit = _impl_exists(root, "postgres")
    mysql_commit = _impl_exists(root, "mysql")
    cont06_open = _cont06_open_items(root)
    cargo_tools = {name: shutil.which(name) is not None for name in ("cargo", "rustc", "rustfmt")}
    db_tools = {name: shutil.which(name) is not None for name in ("psql", "mysql", "redis-server")}
    fixture_dir = root / "conformance" / "kf06" / "fixtures"

    blockers: list[dict[str, str]] = []
    if workspace["missing_members"]:
        blockers.append({
            "id": "KF06-BLOCK-WORKSPACE-MISSING-MEMBER",
            "severity": "CRITICAL",
            "status": "BLOCKED",
            "detail": ", ".join(workspace["missing_members"]),
        })
    if workspace["missing_workspace_path_dependencies"]:
        blockers.append({
            "id": "KF06-BLOCK-WORKSPACE-PATH-DEPENDENCY",
            "severity": "CRITICAL",
            "status": "BLOCKED",
            "detail": json.dumps(workspace["missing_workspace_path_dependencies"], sort_keys=True),
        })
    if workspace["orphan_local_lock_packages"]:
        blockers.append({
            "id": "KF06-BLOCK-LOCKFILE-ORPHAN-PACKAGE",
            "severity": "HIGH",
            "status": "BLOCKED",
            "detail": ", ".join(workspace["orphan_local_lock_packages"]),
        })
    if not all(cargo_tools.values()):
        blockers.append({
            "id": "KF06-BLOCK-NATIVE-TOOLCHAIN",
            "severity": "CRITICAL",
            "status": "NOT_RUN",
            "detail": "Cargo/rustc/rustfmt are not all available in this execution environment.",
        })
    if not pg_commit or not mysql_commit:
        blockers.append({
            "id": "KF06-BLOCK-RECOVERY-ATOMIC-COMMIT",
            "severity": "CRITICAL",
            "status": "NOT_IMPLEMENTED",
            "detail": f"PostgreSQL implementation={pg_commit}; MySQL implementation={mysql_commit}.",
        })
    missing_host = [key for key, present in host.items() if not present]
    if missing_host:
        blockers.append({
            "id": "KF06-BLOCK-HOST-SUPERVISED-SERVICES",
            "severity": "HIGH",
            "status": "NOT_WIRED",
            "detail": ", ".join(missing_host),
        })
    if not fixture_dir.is_dir() or not any(fixture_dir.rglob("*")):
        blockers.append({
            "id": "KF06-BLOCK-CROSS-ADAPTER-FIXTURES",
            "severity": "HIGH",
            "status": "NOT_IMPLEMENTED",
            "detail": "No reusable conformance/kf06/fixtures corpus exists in this archive.",
        })
    if cont06_open:
        blockers.append({
            "id": "KF06-BLOCK-CONT06-QUALIFICATION",
            "severity": "HIGH",
            "status": "OPEN",
            "detail": f"{len(cont06_open)} CONT-06 checklist items remain unchecked.",
        })

    return {
        "schema": "kelson.kf06.closure-audit.v1",
        "repository_root": str(root),
        "assessment_type": "STATIC_SOURCE_AUDIT_ONLY",
        "overall_status": "NOT_ACCEPTED_BLOCKED" if blockers else "STATIC_GATES_CLEAR_RUNTIME_NOT_RUN",
        "workspace_integrity": workspace,
        "recovery_commit_store": {
            "trait_defined": COMMIT_STORE in (
                root / "crates/platform-services/src/workflows/operator_recovery_handlers.rs"
            ).read_text(encoding="utf-8", errors="replace"),
            "postgres_implemented": pg_commit,
            "mysql_implemented": mysql_commit,
        },
        "host_supervised_service_symbols": host,
        "cross_adapter_fixture_directory": fixture_dir.is_dir(),
        "cont06_open_items": cont06_open,
        "migration_v12": _migration_v12(root),
        "toolchain_available": cargo_tools,
        "database_tools_available": db_tools,
        "runtime_qualification": {
            "native_rust": "NOT_RUN",
            "postgresql_live": "NOT_RUN",
            "mysql_live": "NOT_RUN",
            "redis_live": "NOT_RUN",
            "multi_process_chaos": "NOT_RUN",
            "performance_benchmarks": "NOT_RUN",
            "production_observability": "NOT_QUALIFIED",
        },
        "blockers": blockers,
        "non_claims": [
            "This script does not compile or execute Rust.",
            "This script does not connect to PostgreSQL, MySQL or Redis.",
            "Source presence does not prove transaction, isolation, failover or performance behavior.",
            "The KF06 phase cannot be production accepted while any blocker remains.",
        ],
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--report", type=Path)
    args = parser.parse_args(argv)
    report = audit_repository(args.root)
    rendered = json.dumps(report, indent=2, sort_keys=True) + "\n"
    if args.report:
        target = args.report if args.report.is_absolute() else args.root / args.report
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(rendered, encoding="utf-8")
    print(rendered, end="")
    return 0 if report["overall_status"] == "STATIC_GATES_CLEAR_RUNTIME_NOT_RUN" else 2


if __name__ == "__main__":
    raise SystemExit(main())
