#!/usr/bin/env python3
"""Evaluate the end-to-end traceability chain and emit a report.

Usage::

    python tools/docs/check_traceability.py [--out PATH] [--json]

Walks ``docs/registry/requirements.json``, ``tests.json``, ``evidence.json``
and ``runbooks.json`` and classifies every requirement chain as:

    chain_complete   every link present and resolving
    chain_partial    at least one link present
    chain_absent     requirement recorded, nothing links from it
    blocked_by_owner the next link cannot exist because no owner is assigned

A single "coverage percentage" is deliberately not produced. On a tree where
every package is unowned, such a number measures the checker rather than the
repository, and a high one would be actively misleading.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import doclib as lib  # noqa: E402

REFUSALS = (
    "TRACE-REQ-ORPHAN-BUSINESS",
    "TRACE-REQ-UNVERIFIED",
    "TRACE-REQ-NO-IMPLEMENTATION",
    "TRACE-ADR-NO-STATUS",
    "TRACE-ADR-MISSING-DOCUMENT",
    "TRACE-API-NO-PATH",
    "TRACE-PKG-NO-OWNER",
    "TRACE-SEC-UNVERIFIED",
    "TRACE-REL-EVIDENCE-MISSING",
    "TRACE-OPS-NO-OWNER",
)


def load(root: Path, name: str, key: str) -> list[dict]:
    path = root / "docs" / "registry" / name
    if not path.is_file():
        return []
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError:
        return []
    value = data.get(key, [])
    return value if isinstance(value, list) else []


def adr_statuses(root: Path) -> dict[str, str]:
    """``{ADR-NNNN: status}`` derived from the citation matrix."""
    path = root / "docs" / "documentation-audit" / "adr-citation-matrix.csv"
    if not path.is_file():
        return {}
    import csv

    with path.open(encoding="utf-8", newline="") as handle:
        return {
            row["adr_id"]: row["status"] for row in csv.DictReader(handle)
        }


def package_owners(root: Path) -> dict[str, str]:
    """``{package_name: accountable_owner}`` from the ownership register."""
    path = (
        root
        / "docs"
        / "architecture"
        / "constitution"
        / "v2"
        / "package-ownership.csv"
    )
    if not path.is_file():
        return {}
    import csv

    with path.open(encoding="utf-8", newline="") as handle:
        return {
            row["package_name"]: row.get("accountable_owner", "")
            for row in csv.DictReader(handle)
        }


def analyse(root: Path) -> dict:
    requirements = load(root, "requirements.json", "requirements")
    tests = load(root, "tests.json", "tests")
    evidence = load(root, "evidence.json", "evidence")
    runbooks = load(root, "runbooks.json", "runbooks")
    adrs = adr_statuses(root)
    owners = package_owners(root)

    test_by_name = {t.get("name", ""): t for t in tests}
    evidence_ids = {e.get("id", "") for e in evidence}

    chains = []
    for requirement in requirements:
        identifier = requirement.get("id", "")
        problems: list[str] = []
        blocked_by_owner = False

        has_tests = bool(requirement.get("related_tests"))
        has_packages = bool(requirement.get("related_packages"))

        if not has_tests:
            problems.append("TRACE-REQ-UNVERIFIED")
        if not has_packages:
            problems.append("TRACE-REQ-NO-IMPLEMENTATION")

        for test_name in requirement.get("related_tests", []):
            record = test_by_name.get(test_name)
            if record is None:
                problems.append(f"TRACE-TEST-NOT-REGISTERED ({test_name})")
                continue
            if record.get("status") == "SOURCE_PRESENT":
                problems.append(f"TRACE-TEST-SOURCE-ONLY ({test_name})")
            if record.get("evidence") and record["evidence"] not in evidence_ids:
                problems.append(f"TRACE-TEST-EVIDENCE-MISSING ({test_name})")

        for package in requirement.get("related_packages", []):
            owner = owners.get(package, "UNASSIGNED")
            if owner in ("", "UNASSIGNED"):
                blocked_by_owner = True

        for adr in requirement.get("related_adrs", []):
            state = adrs.get(adr, "MISSING_DOCUMENT")
            if state == "MISSING_DOCUMENT":
                problems.append(f"TRACE-ADR-MISSING-DOCUMENT ({adr})")

        if requirement.get("level") == "system" and not requirement.get("parent"):
            problems.append("TRACE-REQ-ORPHAN-BUSINESS")

        if not problems:
            state = "chain_complete"
        elif blocked_by_owner and not has_tests:
            state = "blocked_by_owner"
        elif has_tests or has_packages:
            state = "chain_partial"
        else:
            state = "chain_absent"

        chains.append(
            {
                "id": identifier,
                "level": requirement.get("level", ""),
                "statement": requirement.get("statement", ""),
                "state": state,
                "problems": problems,
                "blocked_by_owner": blocked_by_owner,
            }
        )

    runbook_gaps = [
        r.get("id", "")
        for r in runbooks
        if r.get("owner", "UNASSIGNED") in ("", "UNASSIGNED")
    ]

    summary = {
        "requirements": len(chains),
        "chain_complete": sum(1 for c in chains if c["state"] == "chain_complete"),
        "chain_partial": sum(1 for c in chains if c["state"] == "chain_partial"),
        "chain_absent": sum(1 for c in chains if c["state"] == "chain_absent"),
        "blocked_by_owner": sum(1 for c in chains if c["state"] == "blocked_by_owner"),
        "runbooks_without_owner": len(runbook_gaps),
        "adr_citations_missing_document": sum(
            1 for status in adrs.values() if status == "MISSING_DOCUMENT"
        ),
        "packages_without_owner": sum(
            1 for owner in owners.values() if owner in ("", "UNASSIGNED")
        ),
    }

    return {"summary": summary, "chains": chains}


def render(report: dict, commit: str) -> str:
    summary = report["summary"]
    out = [
        "# Traceability report",
        "",
        f"**Source commit:** `{commit}`  ",
        "**Generated by:** `python tools/docs/check_traceability.py`",
        "",
        "> Derived output. A complete chain of `SOURCE_PRESENT` links proves",
        "> traceability, not correctness. No percentage is reported because a",
        "> single number would hide which link is missing.",
        "",
        "## Summary",
        "",
        "| Measure | Value |",
        "|---|---:|",
        f"| Requirements recorded | {summary['requirements']} |",
        f"| Chain complete | {summary['chain_complete']} |",
        f"| Chain partial | {summary['chain_partial']} |",
        f"| Chain absent | {summary['chain_absent']} |",
        f"| Blocked by missing owner | {summary['blocked_by_owner']} |",
        f"| Runbooks without owner | {summary['runbooks_without_owner']} |",
        f"| ADR citations with no document | {summary['adr_citations_missing_document']} |",
        f"| Packages without owner | {summary['packages_without_owner']} |",
        "",
        "## Chains",
        "",
        "| Requirement | State | Problems |",
        "|---|---|---|",
    ]
    for chain in report["chains"]:
        problems = ", ".join(chain["problems"]) if chain["problems"] else "—"
        out.append(f"| `{chain['id']}` | {chain['state']} | {problems} |")

    out += [
        "",
        "## What the states mean",
        "",
        "| State | Meaning |",
        "|---|---|",
        "| `chain_complete` | Every declared link exists and resolves |",
        "| `chain_partial` | At least one link present, at least one missing |",
        "| `chain_absent` | Requirement recorded, nothing links from it |",
        "| `blocked_by_owner` | The next link cannot exist without an assigned owner |",
        "",
        "The last state is the dominant one in this repository: with every",
        "package unowned, most chains cannot be completed by engineering work",
        "alone.",
        "",
    ]
    return "\n".join(out)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--json", action="store_true", help="emit JSON")
    parser.add_argument(
        "--out",
        type=Path,
        default=None,
        help="report path (default: docs/documentation-audit/traceability-report.md)",
    )
    parser.add_argument(
        "--strict",
        action="store_true",
        help="exit non-zero when any chain is incomplete",
    )
    args = parser.parse_args(argv)

    root = lib.repo_root()
    report = analyse(root)
    out = args.out or root / "docs" / "documentation-audit" / "traceability-report.md"

    try:
        import subprocess

        commit = subprocess.run(
            ["git", "rev-parse", "HEAD"],
            cwd=root, capture_output=True, text=True, timeout=20, check=False,
        ).stdout.strip() or "UNKNOWN"
    except (OSError, subprocess.SubprocessError):
        commit = "UNKNOWN"

    if args.json:
        print(json.dumps({"summary": report["summary"]}, indent=2))
    lib.write_text(out, render(report, commit))
    summary = report["summary"]
    print(
        f"traceability: {summary['requirements']} requirement(s): "
        f"{summary['chain_complete']} complete, {summary['chain_partial']} partial, "
        f"{summary['chain_absent']} absent, {summary['blocked_by_owner']} blocked by owner"
    )
    print(f"traceability: report -> {lib.rel_posix(out, root)}")

    if args.strict and summary["chain_complete"] != summary["requirements"]:
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
