#!/usr/bin/env python3
"""Build a source-backed workspace package evidence inventory.

This tool deliberately does not assign owners or approve package dispositions.
It records what can be mechanically established from Cargo manifests, source,
tests and migration directories for RF08 review.
"""
from __future__ import annotations

import argparse
import csv
import hashlib
import json
import re
import sys
import tomllib
from collections import defaultdict
from pathlib import Path
from typing import Any

DEPENDENCY_TABLES = {"dependencies", "dev-dependencies", "build-dependencies"}
PUBLIC_RE = re.compile(r"^\s*pub(?:\([^)]*\))?\s+(?:async\s+)?(?:fn|struct|enum|trait|type|const|static|mod|use)\b", re.M)
TEST_RE = re.compile(r"#\s*\[\s*(?:tokio::)?test\s*\]")


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def dependency_rows(
    value: Any,
    table_path: str = "",
    workspace_dependencies: dict[str, Any] | None = None,
) -> list[tuple[str, str, str, bool, str]]:
    """Return alias, Cargo package name, kind, optional and source table.

    Only Cargo's real dependency locations are traversed: package-level
    dependency tables and each ``[target.<triple-or-cfg]`` dependency table.
    Arbitrary metadata tables may contain a key named ``dependencies`` and
    must never be interpreted as build edges. Inherited workspace aliases are
    resolved against ``[workspace.dependencies]`` when that mapping is given.
    """
    if not isinstance(value, dict):
        return []

    workspace_dependencies = workspace_dependencies or {}
    rows: list[tuple[str, str, str, bool, str]] = []

    def append_tables(container: dict[str, Any], prefix: str) -> None:
        for key in DEPENDENCY_TABLES:
            child = container.get(key)
            if not isinstance(child, dict):
                continue
            kind = {
                "dependencies": "normal",
                "dev-dependencies": "dev",
                "build-dependencies": "build",
            }[key]
            source = f"{prefix}.{key}" if prefix else key
            for alias, spec in child.items():
                inherited = workspace_dependencies.get(alias, {})
                if isinstance(spec, dict):
                    base = inherited if spec.get("workspace") is True and isinstance(inherited, dict) else {}
                    package = spec.get("package", base.get("package", alias))
                    optional = bool(spec.get("optional", base.get("optional", False)))
                else:
                    package = alias
                    optional = False
                rows.append((alias, package, kind, optional, source))

    append_tables(value, table_path)

    # Target-specific dependencies live exactly one structural layer below
    # `[target]`; do not recursively traverse package metadata, examples, or
    # other arbitrary TOML content.
    if not table_path:
        targets = value.get("target")
        if isinstance(targets, dict):
            for target_name, target_spec in targets.items():
                if isinstance(target_spec, dict):
                    append_tables(target_spec, f"target.{target_name}")
    return rows


def collect_files(path: Path, suffixes: set[str]) -> list[Path]:
    if not path.exists():
        return []
    return sorted(file for file in path.rglob("*") if file.is_file() and file.suffix.lower() in suffixes)


def build_inventory(root: Path) -> dict[str, Any]:
    register_path = root / "docs/architecture/constitution/v2/package-ownership.csv"
    if not register_path.is_file():
        raise FileNotFoundError(f"missing ownership register: {register_path}")

    with register_path.open(newline="", encoding="utf-8") as stream:
        register = list(csv.DictReader(stream))
    if not register:
        raise ValueError("package ownership register is empty")

    known_names = {row["package_name"] for row in register}
    workspace_manifest_path = root / "Cargo.toml"
    workspace_manifest = (
        tomllib.loads(workspace_manifest_path.read_text(encoding="utf-8"))
        if workspace_manifest_path.is_file()
        else {}
    )
    workspace_dependencies = workspace_manifest.get("workspace", {}).get("dependencies", {})
    packages: dict[str, dict[str, Any]] = {}
    reverse: dict[str, set[str]] = defaultdict(set)

    for row in register:
        name = row["package_name"]
        rel = Path(row["workspace_member_path"])
        package_root = root / rel
        manifest_path = package_root / "Cargo.toml"
        record: dict[str, Any] = {
            "package_name": name,
            "workspace_member_path": rel.as_posix(),
            "topology_class": row.get("topology_class", ""),
            "proposed_ownership_domain": row.get("proposed_ownership_domain", ""),
            "owner_state": row.get("accountable_owner", "UNASSIGNED"),
            "owner_approval_state": row.get("owner_approval_state", "NOT_APPROVED"),
            "canonicality": row.get("canonicality", "NOT_ASSESSED"),
            "canonicality_approval_state": row.get("canonicality_approval_state", "NOT_ASSESSED"),
            "target_disposition": row.get("target_disposition", "REVIEW_REQUIRED"),
            "manifest_present": manifest_path.is_file(),
            "manifest_sha256": sha256(manifest_path) if manifest_path.is_file() else None,
            "version": None,
            "publish": None,
            "features": [],
            "dependencies": [],
            "internal_dependencies": [],
            "external_dependencies": [],
            "reverse_internal_consumers": [],
            "source_files": 0,
            "rust_test_files": 0,
            "rust_test_attributes": 0,
            "public_declaration_lines": 0,
            "sql_migration_files": 0,
            "has_readme": (package_root / "README.md").is_file(),
        }
        if manifest_path.is_file():
            manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
            package = manifest.get("package", {})
            record["version"] = package.get("version", "WORKSPACE_INHERITED")
            record["publish"] = package.get("publish", "UNSPECIFIED")
            record["features"] = sorted(manifest.get("features", {}).keys())
            deps = dependency_rows(manifest, workspace_dependencies=workspace_dependencies)
            normalized: list[dict[str, Any]] = []
            for alias, actual_name, kind, optional, table in deps:
                internal = actual_name in known_names
                item = {"alias": alias, "package": actual_name, "kind": kind, "optional": optional, "table": table, "internal": internal}
                normalized.append(item)
                if internal:
                    reverse[actual_name].add(name)
            # Capture target-specific aliases/package overrides as a second pass.
            # `dependency_rows` already includes them; unresolved alias overrides remain conservatively recorded as alias.
            record["dependencies"] = normalized
            record["internal_dependencies"] = sorted({d["package"] for d in normalized if d["internal"]})
            record["external_dependencies"] = sorted({d["package"] for d in normalized if not d["internal"]})

        rust_files = collect_files(package_root / "src", {".rs"})
        test_files = collect_files(package_root / "tests", {".rs"})
        all_rust = rust_files + [file for file in test_files if file not in rust_files]
        record["source_files"] = len(rust_files)
        record["rust_test_files"] = len(test_files)
        for file in all_rust:
            text = file.read_text(encoding="utf-8", errors="replace")
            record["rust_test_attributes"] += len(TEST_RE.findall(text))
            record["public_declaration_lines"] += len(PUBLIC_RE.findall(text))
        migrations = [
            file for file in collect_files(package_root, {".sql"})
            if any(part.lower() in {"migrations", "migration", "schema", "schemas"} for part in file.parts)
        ]
        record["sql_migration_files"] = len(migrations)
        packages[name] = record

    for name, record in packages.items():
        record["reverse_internal_consumers"] = sorted(reverse.get(name, set()))

    members = len(register)
    return {
        "schema": "kelson.p0.package-evidence/1",
        "root": ".",
        "package_count": members,
        "manifest_count": sum(1 for p in packages.values() if p["manifest_present"]),
        "unassigned_owners": sum(1 for p in packages.values() if p["owner_state"] in {"", "UNASSIGNED"}),
        "unapproved_owners": sum(1 for p in packages.values() if p["owner_approval_state"] != "APPROVED"),
        "unassessed_canonicality": sum(1 for p in packages.values() if p["canonicality"] in {"", "NOT_ASSESSED"}),
        "packages_with_no_rust_tests": sum(1 for p in packages.values() if p["rust_test_files"] == 0),
        "total_source_files": sum(p["source_files"] for p in packages.values()),
        "total_rust_test_files": sum(p["rust_test_files"] for p in packages.values()),
        "total_rust_test_attributes": sum(p["rust_test_attributes"] for p in packages.values()),
        "packages": [packages[name] for name in sorted(packages)],
    }


def write_csv(report: dict[str, Any], path: Path) -> None:
    fields = [
        "package_name", "workspace_member_path", "topology_class", "proposed_ownership_domain",
        "owner_state", "owner_approval_state", "canonicality", "canonicality_approval_state",
        "target_disposition", "manifest_present", "manifest_sha256", "version", "publish",
        "features", "internal_dependencies", "external_dependencies", "reverse_internal_consumers",
        "source_files", "rust_test_files", "rust_test_attributes", "public_declaration_lines",
        "sql_migration_files", "has_readme",
    ]
    with path.open("w", newline="", encoding="utf-8") as stream:
        writer = csv.DictWriter(stream, fieldnames=fields)
        writer.writeheader()
        for package in report["packages"]:
            row = dict(package)
            for field in ("features", "internal_dependencies", "external_dependencies", "reverse_internal_consumers"):
                row[field] = ";".join(row[field])
            writer.writerow({field: row.get(field) for field in fields})


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--json", type=Path, required=True)
    parser.add_argument("--csv", type=Path, required=True)
    args = parser.parse_args()
    try:
        report = build_inventory(args.root.resolve())
        args.json.parent.mkdir(parents=True, exist_ok=True)
        args.csv.parent.mkdir(parents=True, exist_ok=True)
        args.json.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n", encoding="utf-8")
        write_csv(report, args.csv)
    except (OSError, ValueError, tomllib.TOMLDecodeError) as error:
        print(f"P0 package evidence inventory failed: {error}", file=sys.stderr)
        return 2
    print(f"RF08 package evidence: {report['package_count']} packages, {report['manifest_count']} manifests")
    print(f"Owners unassigned: {report['unassigned_owners']}; canonicality unassessed: {report['unassessed_canonicality']}")
    print(f"Rust test files: {report['total_rust_test_files']}; test attributes: {report['total_rust_test_attributes']}")
    print(f"JSON: {args.json}\nCSV: {args.csv}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
