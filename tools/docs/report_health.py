#!/usr/bin/env python3
"""Aggregate every documentation metric into documentation-health.json.

Usage::

    python tools/docs/report_health.py [--out PATH]

This is the single file a dashboard should read. It contains measured facts
only, plus an explicit statement of what it does **not** measure.

It shells out to the other validators and records their exit status, so a
green health file cannot coexist with a failing validator without saying so.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import doclib as lib  # noqa: E402

#: The validators this report summarises, in dependency order.
VALIDATORS = (
    ("metadata", "validate_metadata.py"),
    ("links", "check_links.py"),
    ("ids", "check_duplicate_ids.py"),
    ("registry", "check_registry.py"),
    ("traceability", "check_traceability.py"),
    ("coverage", "check_coverage.py"),
    ("documents_registry", "gen_documents_registry.py"),
)


def run_validator(root: Path, script: str) -> tuple[int, str]:
    """Run one validator, returning ``(exit_code, last non-empty stdout line)``."""
    extra: list[str] = []
    if script == "gen_documents_registry.py":
        extra = ["--check"]
    if script == "check_links.py":
        extra = ["--quiet"]
    if script in ("validate_metadata.py", "check_duplicate_ids.py"):
        extra = ["--quiet"]

    try:
        result = subprocess.run(
            [sys.executable, str(root / "tools" / "docs" / script), *extra],
            cwd=root,
            capture_output=True,
            text=True,
            timeout=600,
            check=False,
        )
    except (OSError, subprocess.SubprocessError) as error:
        return 2, f"could not run: {type(error).__name__}"

    text = (result.stdout or "") + (result.stderr or "")
    tail = [line for line in text.strip().splitlines() if line.strip()]
    return result.returncode, (tail[-1] if tail else "")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out",
        type=Path,
        default=None,
        help="report path (default: docs/documentation-audit/documentation-health.json)",
    )
    parser.add_argument(
        "--skip-validators",
        action="store_true",
        help="read existing audit artifacts instead of re-running validators",
    )
    args = parser.parse_args(argv)

    root = lib.repo_root()
    out = args.out or root / "docs" / "documentation-audit" / "documentation-health.json"

    audit = root / "docs" / "documentation-audit"
    inventory_health: dict = {}
    inventory_path = audit / "inventory.json"
    if inventory_path.is_file():
        try:
            inventory = json.loads(inventory_path.read_text(encoding="utf-8"))
            documents = inventory.get("documents", [])
            inventory_health = {
                "documents": len(documents),
                "with_frontmatter": sum(1 for d in documents if d.get("has_frontmatter")),
                "with_owner": sum(
                    1
                    for d in documents
                    if d.get("owner") not in ("UNASSIGNED", "", None)
                ),
                "source_commit": inventory.get("source_commit", ""),
            }
        except json.JSONDecodeError:
            inventory_health = {"error": "inventory.json is not valid JSON"}

    validator_results = {}
    if not args.skip_validators:
        for label, script in VALIDATORS:
            code, message = run_validator(root, script)
            validator_results[label] = {
                "exit_code": code,
                "state": "PASS" if code == 0 else "FAIL",
                "last_line": message,
            }

    failing = [k for k, v in validator_results.items() if v["state"] == "FAIL"]

    payload = {
        "generated_utc": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "generated_by": "tools/docs/report_health.py",
        "inventory": inventory_health,
        "validators": validator_results,
        "summary": {
            "validators_run": len(validator_results),
            "validators_failing": len(failing),
            "failing": sorted(failing),
        },
        "does_not_measure": [
            "whether any documented claim is true",
            "whether the workspace compiles or its tests pass",
            "whether any capability is qualified for production",
            "whether any document has been reviewed or approved by a person",
            "whether documentation checks run in CI (they do not)",
        ],
        "note": (
            "A health score here measures metadata and inventory completeness "
            "only. It is a navigation aid, not a certification. Engineering "
            "maturity is tracked separately and is NOT_ASSESSED by this file."
        ),
    }

    lib.write_text(out, json.dumps(payload, indent=2) + "\n")
    print(
        f"health: {len(validator_results)} validator(s) run, "
        f"{len(failing)} failing; inventory {inventory_health.get('documents', '?')} document(s)"
    )
    if failing:
        print(f"health [!!]: failing validators: {', '.join(sorted(failing))}")
    print(f"health: report -> {lib.rel_posix(out, root)}")
    return 0 if not failing else 1


if __name__ == "__main__":
    raise SystemExit(main())
