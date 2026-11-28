#!/usr/bin/env python3
"""KF-00 repository-integrity audit for the KEEL workspace.

This tool intentionally uses only the Python standard library so that it can run
before Cargo can resolve the workspace.  It does not infer that a package exists
from Cargo.lock, documentation, a previous audit, or a generated inventory.

Exit codes:
  0  All static repository-integrity checks passed.
  1  One or more integrity blockers were found.
  2  The audit could not run (unsupported Python or unreadable root manifest).

Python 3.11+ is required for stdlib tomllib.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Iterable

try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - exercised on unsupported Python
    tomllib = None  # type: ignore[assignment]

SCHEMA_VERSION = 1
SKIP_DIRS = {".git", "target", "graphify-out", "node_modules", ".venv", "venv", "__pycache__"}
PLACEHOLDER = re.compile(r"__[A-Z][A-Z0-9_]*__")


@dataclass(frozen=True)
class Finding:
    code: str
    severity: str  # BLOCKER | WARNING | INFO
    path: str
    message: str
    expected: str | None = None
    actual: str | None = None


@dataclass
class AuditResult:
    root: Path
    findings: list[Finding]
    facts: dict[str, Any]
    source_fingerprint: str

    @property
    def blockers(self) -> list[Finding]:
        return [item for item in self.findings if item.severity == "BLOCKER"]

    @property
    def warnings(self) -> list[Finding]:
        return [item for item in self.findings if item.severity == "WARNING"]

    @property
    def status(self) -> str:
        return "BLOCKED" if self.blockers else "PASS"

    def to_dict(self) -> dict[str, Any]:
        return {
            "schema_version": SCHEMA_VERSION,
            "phase": "KF-00",
            "title": "Repository Integrity and Evidence Reset",
            "status": self.status,
            "generated_at_utc": datetime.now(timezone.utc).isoformat(),
            "repository_root": str(self.root),
            "git_commit": git_commit(self.root),
            "source_fingerprint_sha256": self.source_fingerprint,
            "facts": self.facts,
            "summary": {
                "finding_count": len(self.findings),
                "blocker_count": len(self.blockers),
                "warning_count": len(self.warnings),
            },
            "findings": [asdict(item) for item in self.findings],
            "evidence_policy": {
                "source_of_truth": "files present in this checkout",
                "documentation_and_lockfile_are_not_source_substitutes": True,
                "runtime_or_compile_claims_made": False,
                "passing_status_requires_zero_blockers": True,
            },
        }


def _read_toml(path: Path) -> tuple[dict[str, Any] | None, str | None]:
    if tomllib is None:
        return None, "Python 3.11+ is required (stdlib tomllib is unavailable)"
    try:
        with path.open("rb") as stream:
            value = tomllib.load(stream)
        if not isinstance(value, dict):
            return None, "TOML root must be a table"
        return value, None
    except FileNotFoundError:
        return None, "file does not exist"
    except (OSError, tomllib.TOMLDecodeError) as exc:
        return None, str(exc)


def _normalise_rel(value: str) -> str:
    return value.replace("\\", "/").strip("/")


def _is_within(rel_path: str, parent: str) -> bool:
    rel_path = _normalise_rel(rel_path)
    parent = _normalise_rel(parent)
    return rel_path == parent or rel_path.startswith(parent + "/")


def _iter_manifests(root: Path) -> Iterable[Path]:
    for current, dirs, files in os.walk(root):
        dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS)
        if "Cargo.toml" in files:
            yield Path(current) / "Cargo.toml"


def _workspace_root_for(manifest: Path, root: Path) -> Path:
    """Return nearest ancestor manifest defining [workspace], else root."""
    current = manifest.parent
    while True:
        candidate = current / "Cargo.toml"
        if candidate.is_file():
            parsed, _ = _read_toml(candidate)
            if parsed and isinstance(parsed.get("workspace"), dict):
                return current
        if current == root or root not in current.parents:
            return root
        current = current.parent


def _dependency_tables(data: dict[str, Any]) -> Iterable[tuple[str, dict[str, Any]]]:
    for section in ("dependencies", "dev-dependencies", "build-dependencies"):
        value = data.get(section)
        if isinstance(value, dict):
            yield section, value
    targets = data.get("target")
    if isinstance(targets, dict):
        for target_name, target_data in targets.items():
            if not isinstance(target_data, dict):
                continue
            for section in ("dependencies", "dev-dependencies", "build-dependencies"):
                value = target_data.get(section)
                if isinstance(value, dict):
                    yield f"target.{target_name}.{section}", value


def _package_identity(data: dict[str, Any], manifest: Path, root: Path) -> tuple[str | None, str | None]:
    package = data.get("package")
    if not isinstance(package, dict):
        return None, None
    name = package.get("name")
    version_value = package.get("version")
    if isinstance(version_value, dict) and version_value.get("workspace") is True:
        ws_root = _workspace_root_for(manifest, root)
        ws_data, _ = _read_toml(ws_root / "Cargo.toml")
        ws_package = (ws_data or {}).get("workspace", {}).get("package", {})
        version_value = ws_package.get("version") if isinstance(ws_package, dict) else None
    return (name if isinstance(name, str) else None,
            version_value if isinstance(version_value, str) else None)


def _is_expected_template(manifest: Path, root: Path, excludes: list[str], raw: str) -> bool:
    rel = manifest.parent.relative_to(root).as_posix()
    explicitly_excluded = any(_is_within(rel, item) for item in excludes)
    return explicitly_excluded and bool(PLACEHOLDER.search(raw))


def _source_files_for_fingerprint(root: Path) -> list[Path]:
    files: list[Path] = []
    for current, dirs, names in os.walk(root):
        dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS and d != "storage" and d != "dist")
        for name in names:
            if name == ".env":
                continue
            path = Path(current) / name
            if path.is_file():
                files.append(path)
    return sorted(files, key=lambda p: p.relative_to(root).as_posix())


def _fingerprint(root: Path) -> str:
    """Hash the complete source checkout, excluding generated/private output."""
    digest = hashlib.sha256()
    for path in _source_files_for_fingerprint(root):
        rel = path.relative_to(root).as_posix().encode("utf-8")
        digest.update(len(rel).to_bytes(8, "big"))
        digest.update(rel)
        size = path.stat().st_size
        digest.update(size.to_bytes(8, "big"))
        with path.open("rb") as stream:
            for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(chunk)
    return digest.hexdigest()


def git_commit(root: Path) -> str | None:
    if not (root / ".git").exists():
        return None
    try:
        completed = subprocess.run(
            ["git", "-C", str(root), "rev-parse", "HEAD"],
            check=True, capture_output=True, text=True, timeout=5,
        )
        return completed.stdout.strip() or None
    except (OSError, subprocess.SubprocessError):
        return None


def audit_repository(root: Path) -> AuditResult:
    root = root.resolve()
    findings: list[Finding] = []

    def add(code: str, severity: str, path: str, message: str,
            expected: str | None = None, actual: str | None = None) -> None:
        findings.append(Finding(code, severity, path, message, expected, actual))

    root_manifest = root / "Cargo.toml"
    root_data, parse_error = _read_toml(root_manifest)
    if root_data is None:
        add("KF00-001", "BLOCKER", "Cargo.toml",
            f"Root manifest cannot be parsed: {parse_error}")
        return AuditResult(root, findings, {}, _fingerprint(root))

    workspace = root_data.get("workspace")
    if not isinstance(workspace, dict):
        add("KF00-002", "BLOCKER", "Cargo.toml",
            "Root manifest does not define [workspace].")
        workspace = {}

    members = workspace.get("members", [])
    excludes = workspace.get("exclude", [])
    members = [x for x in members if isinstance(x, str)] if isinstance(members, list) else []
    excludes = [x for x in excludes if isinstance(x, str)] if isinstance(excludes, list) else []
    members_norm = [_normalise_rel(x) for x in members]
    excludes_norm = [_normalise_rel(x) for x in excludes]

    if len(members_norm) != len(set(members_norm)):
        add("KF00-003", "BLOCKER", "Cargo.toml",
            "Workspace member list contains duplicate paths.")

    for member in members_norm:
        member_manifest = root / member / "Cargo.toml"
        parsed, err = _read_toml(member_manifest)
        if parsed is None:
            add("KF00-004", "BLOCKER", f"{member}/Cargo.toml",
                f"Declared workspace member is missing or invalid: {err}",
                expected="A valid package manifest at the declared path")
            continue
        if not isinstance(parsed.get("package"), dict):
            add("KF00-005", "BLOCKER", f"{member}/Cargo.toml",
                "Workspace member does not define [package].")
        if any(_is_within(member, ex) for ex in excludes_norm):
            add("KF00-006", "BLOCKER", "Cargo.toml",
                f"Workspace member `{member}` is also covered by workspace.exclude.")

    workspace_package = workspace.get("package", {})
    if not isinstance(workspace_package, dict):
        workspace_package = {}

    root_readme = workspace_package.get("readme")
    if isinstance(root_readme, str):
        path = (root / root_readme).resolve()
        if not path.is_file():
            add("KF00-007", "BLOCKER", "Cargo.toml",
                f"workspace.package.readme points to missing file `{root_readme}`.",
                expected=root_readme, actual="missing")
    else:
        add("KF00-008", "WARNING", "Cargo.toml",
            "workspace.package.readme is not a string path; verify publishing intent.")

    # Parse every manifest. Excluded code-generation templates may intentionally
    # contain non-TOML substitution markers; only those explicitly documented in
    # workspace.exclude are exempted from parse errors.
    parsed_manifests: list[tuple[Path, dict[str, Any]]] = []
    expected_templates: list[str] = []
    manifest_parse_errors: list[str] = []
    for manifest in sorted(_iter_manifests(root)):
        try:
            raw = manifest.read_text(encoding="utf-8")
        except OSError as exc:
            add("KF00-009", "BLOCKER", manifest.relative_to(root).as_posix(),
                f"Manifest cannot be read: {exc}")
            continue
        parsed, err = _read_toml(manifest)
        if parsed is None:
            if _is_expected_template(manifest, root, excludes_norm, raw):
                expected_templates.append(manifest.relative_to(root).as_posix())
                continue
            rel = manifest.relative_to(root).as_posix()
            manifest_parse_errors.append(rel)
            add("KF00-010", "BLOCKER", rel,
                f"Cargo manifest is invalid TOML: {err}")
            continue
        parsed_manifests.append((manifest, parsed))

    # Workspace dependency path targets are authoritative for dependencies which
    # use `workspace = true` in their member manifests.
    workspace_deps = workspace.get("dependencies", {})
    if not isinstance(workspace_deps, dict):
        workspace_deps = {}

    def validate_path_dependency(manifest: Path, dep_name: str, spec: Any,
                                 section: str) -> None:
        if not isinstance(spec, dict):
            return
        path_value = spec.get("path")
        if not isinstance(path_value, str):
            return
        target_dir = (manifest.parent / path_value).resolve()
        target_manifest = target_dir / "Cargo.toml"
        rel_manifest = manifest.relative_to(root).as_posix()
        if not target_manifest.is_file():
            add("KF00-011", "BLOCKER", rel_manifest,
                f"Local path dependency `{dep_name}` in [{section}] points to missing `{path_value}`.",
                expected=str(target_manifest), actual="missing Cargo.toml")
            return
        target_data, target_error = _read_toml(target_manifest)
        if target_data is None:
            add("KF00-012", "BLOCKER", target_manifest.relative_to(root).as_posix(),
                f"Local dependency manifest for `{dep_name}` is invalid: {target_error}")
            return
        expected_name = spec.get("package", dep_name)
        actual_name, _ = _package_identity(target_data, target_manifest, root)
        if isinstance(expected_name, str) and actual_name and expected_name != actual_name:
            add("KF00-013", "BLOCKER", rel_manifest,
                f"Local dependency `{dep_name}` expects package `{expected_name}` but path contains `{actual_name}`.",
                expected=expected_name, actual=actual_name)

    for dep_name, spec in workspace_deps.items():
        validate_path_dependency(root_manifest, dep_name, spec, "workspace.dependencies")

    for manifest, data in parsed_manifests:
        ws_root = _workspace_root_for(manifest, root)
        ws_manifest = ws_root / "Cargo.toml"
        ws_data, _ = _read_toml(ws_manifest)
        ws_deps = (ws_data or {}).get("workspace", {}).get("dependencies", {})
        if not isinstance(ws_deps, dict):
            ws_deps = {}
        for section, deps in _dependency_tables(data):
            for dep_name, spec in deps.items():
                if isinstance(spec, dict) and spec.get("workspace") is True:
                    if dep_name not in ws_deps:
                        add("KF00-014", "BLOCKER", manifest.relative_to(root).as_posix(),
                            f"Dependency `{dep_name}` requests workspace inheritance but is absent from `{ws_manifest.relative_to(root).as_posix()}`.")
                validate_path_dependency(manifest, dep_name, spec, section)

        package = data.get("package", {})
        if not isinstance(package, dict):
            continue
        package_readme = package.get("readme")
        if isinstance(package_readme, str):
            readme_path = (manifest.parent / package_readme).resolve()
            if not readme_path.is_file():
                add("KF00-015", "BLOCKER", manifest.relative_to(root).as_posix(),
                    f"Package readme `{package_readme}` is missing.",
                    expected=str(readme_path), actual="missing")
        elif isinstance(package_readme, dict) and package_readme.get("workspace") is True:
            ws_root = _workspace_root_for(manifest, root)
            ws_data, _ = _read_toml(ws_root / "Cargo.toml")
            ws_package = (ws_data or {}).get("workspace", {}).get("package", {})
            inherited = ws_package.get("readme") if isinstance(ws_package, dict) else None
            if isinstance(inherited, str) and not (ws_root / inherited).is_file():
                add("KF00-016", "BLOCKER", manifest.relative_to(root).as_posix(),
                    f"Package inherits missing workspace readme `{inherited}` from `{ws_root.relative_to(root).as_posix() or '.'}`.")
            elif not isinstance(inherited, str):
                add("KF00-027", "BLOCKER", manifest.relative_to(root).as_posix(),
                    "Package sets readme.workspace=true but the owning workspace has no string workspace.package.readme.")
        elif package_readme is True:
            if not (manifest.parent / "README.md").is_file():
                add("KF00-017", "BLOCKER", manifest.relative_to(root).as_posix(),
                    "package.readme=true but package README.md is missing.")

    # The lockfile's path packages must have a corresponding source manifest.
    lock_path = root / "Cargo.lock"
    lock_data, lock_error = _read_toml(lock_path)
    local_package_identities: set[tuple[str, str]] = set()
    for manifest, data in parsed_manifests:
        name, version = _package_identity(data, manifest, root)
        if name and version:
            local_package_identities.add((name, version))
    orphan_lock_packages: list[str] = []
    if lock_data is None:
        add("KF00-018", "BLOCKER", "Cargo.lock",
            f"Cargo.lock is missing or invalid: {lock_error}")
    else:
        lock_packages = lock_data.get("package", [])
        if isinstance(lock_packages, list):
            for package in lock_packages:
                if not isinstance(package, dict) or package.get("source") is not None:
                    continue
                name, version = package.get("name"), package.get("version")
                if isinstance(name, str) and isinstance(version, str):
                    if (name, version) not in local_package_identities:
                        orphan_lock_packages.append(f"{name}@{version}")
        for orphan in sorted(set(orphan_lock_packages)):
            add("KF00-019", "BLOCKER", "Cargo.lock",
                f"Lockfile contains a local package with no matching manifest: `{orphan}`.")

    # Toolchain policy: the rust-toolchain pin and workspace MSRV must agree.
    msrv = workspace_package.get("rust-version")
    toolchain_data, toolchain_error = _read_toml(root / "rust-toolchain.toml")
    channel = None
    if toolchain_data is None:
        add("KF00-020", "BLOCKER", "rust-toolchain.toml",
            f"Toolchain manifest is missing or invalid: {toolchain_error}")
    else:
        toolchain = toolchain_data.get("toolchain", {})
        channel = toolchain.get("channel") if isinstance(toolchain, dict) else None
        if not isinstance(channel, str):
            add("KF00-021", "BLOCKER", "rust-toolchain.toml",
                "toolchain.channel is missing or not a string.")
        elif not isinstance(msrv, str):
            add("KF00-022", "BLOCKER", "Cargo.toml",
                "workspace.package.rust-version is missing or not a string.")
        else:
            normalise = lambda x: x[:-2] if x.endswith(".0") else x
            if normalise(channel) != normalise(msrv):
                add("KF00-023", "BLOCKER", "rust-toolchain.toml",
                    f"Pinned toolchain `{channel}` differs from workspace MSRV `{msrv}`.",
                    expected=msrv, actual=channel)

    if not lock_path.is_file():
        # Already reported by parsing, but this fact remains useful in the report.
        pass

    if not (root / ".git").exists():
        add("KF00-024", "WARNING", ".git",
            "No Git metadata is present; commit-bound evidence cannot be generated from this archive.")
    if shutil.which("cargo") is None:
        add("KF00-025", "WARNING", "toolchain",
            "Cargo is unavailable in this execution environment; compilation and tests were not run.")
    if shutil.which("rustc") is None:
        add("KF00-026", "WARNING", "toolchain",
            "rustc is unavailable in this execution environment; compiler validation was not run.")

    facts = {
        "workspace_member_count": len(members_norm),
        "workspace_exclude_count": len(excludes_norm),
        "parsed_manifest_count": len(parsed_manifests),
        "expected_template_manifest_count": len(expected_templates),
        "expected_template_manifests": expected_templates,
        "manifest_parse_error_count": len(manifest_parse_errors),
        "workspace_msrv": msrv,
        "toolchain_channel": channel,
        "cargo_available": shutil.which("cargo") is not None,
        "rustc_available": shutil.which("rustc") is not None,
        "git_metadata_available": (root / ".git").exists(),
        "orphan_lock_packages": sorted(set(orphan_lock_packages)),
    }
    findings.sort(key=lambda item: (item.severity != "BLOCKER", item.code, item.path))
    return AuditResult(root, findings, facts, _fingerprint(root))


def print_report(result: AuditResult) -> None:
    print(f"KF-00 repository audit: {result.status}")
    print(f"Workspace members: {result.facts.get('workspace_member_count', 0)}")
    print(f"Parsed manifests: {result.facts.get('parsed_manifest_count', 0)}")
    print(f"Source fingerprint: {result.source_fingerprint}")
    if not result.findings:
        print("No repository-integrity findings.")
        return
    for finding in result.findings:
        print(f"[{finding.severity}] {finding.code} {finding.path}: {finding.message}")
    print(f"Summary: {len(result.blockers)} blocker(s), {len(result.warnings)} warning(s)")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1],
                        help="repository root (defaults to this script's parent repository)")
    parser.add_argument("--report", type=Path,
                        help="write a machine-readable JSON report to this path")
    parser.add_argument("--json", action="store_true", help="print JSON instead of the text summary")
    args = parser.parse_args(argv)

    if tomllib is None:
        print("KF-00 cannot run: Python 3.11+ is required.", file=sys.stderr)
        return 2
    root = args.root.resolve()
    result = audit_repository(root)
    report = result.to_dict()

    if args.report:
        out = args.report if args.report.is_absolute() else root / args.report
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")

    if args.json:
        print(json.dumps(report, indent=2, sort_keys=True))
    else:
        print_report(result)
        if args.report:
            print(f"JSON report: {out}")
    return 1 if result.blockers else 0


if __name__ == "__main__":
    raise SystemExit(main())
