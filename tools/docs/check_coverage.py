#!/usr/bin/env python3
"""Measure documentation coverage and write the coverage report.

Usage::

    python tools/docs/check_coverage.py [--out PATH]

Coverage is reported across seven independent dimensions. They are kept
separate on purpose: a folder existing, a file existing, a file being accurate,
a file having an owner and a file being approved are five different facts, and
averaging them into one number destroys the only information a reader needs.
"""

from __future__ import annotations

import argparse
import csv
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import doclib as lib  # noqa: E402

DOMAINS = (
    "project", "architecture", "kernel", "specification", "subsystem",
    "developer-experience", "api", "database", "security", "quality",
    "build-release", "operations", "compatibility", "governance",
)

DOMAIN_DIRS = {
    "project": "docs/00-project",
    "architecture": "docs/architecture",
    "kernel": "docs/kernel",
    "specification": "docs/specifications",
    "subsystem": "docs/subsystems",
    "developer-experience": "docs/developer-guide",
    "api": "docs/api",
    "database": "docs/database",
    "security": "docs/security",
    "quality": "docs/quality",
    "build-release": "docs/build-release",
    "operations": "docs/operations",
    "compatibility": "docs/compatibility",
    "governance": "docs/governance",
}


def measure_domains(root: Path) -> list[dict]:
    rows = []
    by_domain: dict[str, list[Path]] = {d: [] for d in DOMAINS}
    for domain, directory in DOMAIN_DIRS.items():
        base = root / directory
        if not base.is_dir():
            continue
        for path in base.rglob("*.md"):
            by_domain[domain].append(path)

    for domain in DOMAINS:
        paths = by_domain[domain]
        with_metadata = 0
        with_owner = 0
        published = 0
        implemented_evidence = 0
        for path in paths:
            text = path.read_text(encoding="utf-8", errors="replace")
            frontmatter = lib.parse_frontmatter(text)
            if frontmatter.present:
                with_metadata += 1
            owner = frontmatter.get_str("owner", "")
            if owner and owner != "UNASSIGNED":
                with_owner += 1
            if frontmatter.get_str("status") in ("APPROVED", "PUBLISHED"):
                published += 1
            if frontmatter.get_str("implementation_status"):
                implemented_evidence += 1

        rows.append(
            {
                "domain": domain,
                "canonical_directory": DOMAIN_DIRS[domain],
                "documents": len(paths),
                "with_metadata": with_metadata,
                "with_owner": with_owner,
                "approved_or_published": published,
                "with_implementation_status": implemented_evidence,
                "state": (
                    "ABSENT" if not paths
                    else "UNMETADATAED" if with_metadata == 0
                    else "PARTIAL"
                ),
            }
        )
    return rows


def measure_packages(root: Path) -> list[dict]:
    policy = lib.read_toml(root / "deps-policy.toml").get("allow", {})
    rows = []
    for member in lib.workspace_members(root):
        directory = root / member
        manifest = directory / "Cargo.toml"
        if not manifest.is_file():
            continue
        data = lib.read_toml(manifest)
        package = data.get("package", {})
        name = package.get("name", Path(member).name)
        readme = directory / "README.md"
        publishable = package.get("publish", "UNSPECIFIED")
        rows.append(
            {
                "package": name,
                "member_path": member,
                "topology_class": (policy.get(name) or {}).get("class", "not-registered"),
                "publish": str(publishable),
                "has_readme": readme.is_file(),
                "has_description": bool(package.get("description")),
            }
        )
    rows.sort(key=lambda r: str(r["package"]))
    return rows


def measure_apis(root: Path) -> dict:
    data = lib.read_toml(root / "platform" / "eghil-contracts" / "api-registry.toml")
    entries = [e for e in data.get("api", []) if isinstance(e, dict)]
    with_path = sum(1 for e in entries if e.get("path"))
    with_tier = sum(1 for e in entries if e.get("stability"))
    deprecated = [e for e in entries if e.get("stability") == "deprecated"]
    deprecated_with_rule = sum(1 for e in deprecated if e.get("adaptations"))
    return {
        "entries": len(entries),
        "with_api_path": with_path,
        "with_stability_tier": with_tier,
        "deprecated": len(deprecated),
        "deprecated_with_adaptation_rule": deprecated_with_rule,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out",
        type=Path,
        default=None,
        help="report path (default: docs/documentation-audit/coverage-report.md)",
    )
    args = parser.parse_args(argv)

    root = lib.repo_root()
    domains = measure_domains(root)
    packages = measure_packages(root)
    apis = measure_apis(root)

    out = args.out or root / "docs" / "documentation-audit" / "coverage-report.md"

    lines = [
        "# Documentation coverage report",
        "",
        "**Generated by:** `python tools/docs/check_coverage.py`",
        "",
        "> Derived output. Seven independent dimensions are reported separately.",
        "> A single coverage percentage would let a folder full of unowned,",
        "> unapproved, unverified pages read as progress.",
        "",
        "## 1. Domain coverage",
        "",
        "| Domain | Directory | Docs | Metadata | Owner | Approved | State |",
        "|---|---|---:|---:|---:|---:|---|",
    ]
    for row in domains:
        lines.append(
            f"| `{row['domain']}` | `{row['canonical_directory']}` "
            f"| {row['documents']} | {row['with_metadata']} | {row['with_owner']} "
            f"| {row['approved_or_published']} | {row['state']} |"
        )

    documented = sum(1 for p in packages if p["has_readme"])
    lines += [
        "",
        "## 2. Package coverage",
        "",
        f"{documented} of {len(packages)} workspace members carry a `README.md`.",
        "",
        "A README is the minimum, not the goal: it must state purpose, public",
        "surface and stability to count as package documentation.",
        "",
        "| Measure | Value |",
        "|---|---:|",
        f"| Workspace members | {len(packages)} |",
        f"| With README | {documented} |",
        f"| With a description | {sum(1 for p in packages if p['has_description'])} |",
        f"| Publishable (`publish = false` absent) | "
        f"{sum(1 for p in packages if p['publish'] not in ('false', '[]'))} |",
        "",
        "## 3. Public API coverage",
        "",
        "| Measure | Value |",
        "|---|---:|",
        f"| Registered entries | {apis['entries']} |",
        f"| With an API path | {apis['with_api_path']} |",
        f"| With a stability tier | {apis['with_stability_tier']} |",
        f"| Deprecated | {apis['deprecated']} |",
        f"| Deprecated with an adaptation rule | {apis['deprecated_with_adaptation_rule']} |",
        "",
        "The registry is authoritative at",
        "`platform/eghil-contracts/api-registry.toml`; `cargo xtask surface`",
        "validates it. These counts are read from that file, not maintained here.",
        "",
        "## 4. What coverage does not mean",
        "",
        "| A document exists | It is accurate |",
        "|---|---|",
        "| It has an owner | It is approved |",
        "| It is approved | It is published |",
        "| It is published | It matches a release |",
        "| It cites a test | The test ran |",
        "",
        "Every one of those is a separate question, and this report answers only",
        "the first column.",
        "",
    ]

    lib.write_text(out, "\n".join(lines))

    absent = [d for d in domains if d["state"] == "ABSENT"]
    print(
        f"coverage: {len(domains)} domain(s), {len(absent)} absent; "
        f"{documented}/{len(packages)} package README(s); "
        f"{apis['entries']} API entry/entries"
    )
    for row in domains:
        print(
            f"coverage:   {row['domain']:<22} docs={row['documents']:<4} "
            f"metadata={row['with_metadata']:<4} owner={row['with_owner']:<4} "
            f"{row['state']}"
        )
    print(f"coverage: report -> {lib.rel_posix(out, root)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
