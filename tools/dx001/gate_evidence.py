#!/usr/bin/env python3
"""DX-001 gate: a gate may not be PASSED on evidence that does not exist.

`conformance/acceptance-matrix.csv` is the repository's acceptance register. Every
row names an `Evidence-ID` -- the artifact that proves the criterion. `cargo xtask
gates` digests each row's *definition*, but nothing in the tree checked that the
evidence a row cites is actually present.

That gap made the register lie. At the DX-0 baseline commit all 69 rows were
`PASSED`, and 22 of them cited evidence that resolved to nothing on disk:

    plan.json            PLAN-001..003
    activation.json      RUN-001..006
    http.json            HTTP-001..002
    observability.json   OBS-001..002
    rls-tenancy.json     TEN-001..003
    wasm-ext.json        EXT-001..005
    unsafe-inventory.toml  SEC-002

Some of those capabilities may well be real -- the point is that nothing here
proved it. A register that marks unproven work PASSED is worse than one that says
NOT RUN, because it removes the incentive to look.

This script is the check. It exits:

    0  every PASSED row cites evidence that resolves
    2  at least one PASSED row cites evidence that does not resolve

`Owner-Task` may be set on a NOT RUN row instead of evidence: the work is then
open and owned, which is an honest state. `gates.rs` already requires that.

Reproduce:

    python tools/dx001/gate_evidence.py
"""
from __future__ import annotations

import argparse
import csv
import os
import sys

MATRIX = "conformance/acceptance-matrix.csv"

# Directories an Evidence-ID may resolve against, in order. The ID is a
# *basename* by convention (`plan.json`), so the search is by name under each
# root; a row that names a path is resolved as a path first.
EVIDENCE_ROOTS = (
    "conformance/evidence",
    "tools/dx001/receipts",
    "conformance",
    "reports",
    "artifacts",
    ".",
)

# Statuses that assert the criterion was met. These require evidence.
PASSING = frozenset({"PASSED", "PASS", "VERIFIED"})
# Statuses that legitimately carry no evidence, provided an owner is named.
OPEN = frozenset({"NOT RUN", "BLOCKED", "NOT RUNNING", "PENDING", "WAIVED"})


def resolve(root: str, evidence_id: str) -> str | None:
    """Return the path `evidence_id` names, or None if nothing resolves.

    A direct path is tried first so a row may cite `conformance/unsafe-inventory.toml`
    or just `unsafe-inventory.toml`; the basename search then covers the case where
    the register names the file and the tree keeps it under a known evidence root.
    """
    candidate = evidence_id.strip()
    if not candidate:
        return None

    direct = os.path.join(root, candidate.replace("/", os.sep))
    if os.path.exists(direct):
        return direct

    base = os.path.basename(candidate)
    for rel in EVIDENCE_ROOTS:
        for probe in (base, candidate):
            path = os.path.join(root, rel.replace("/", os.sep), probe.replace("/", os.sep))
            if os.path.exists(path):
                return path
    return None


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", default=".", help="repository root (default: cwd)")
    parser.add_argument(
        "--max-report",
        type=int,
        default=40,
        help="cap the violation list printed (default 40; all are always counted)",
    )
    args = parser.parse_args(argv)

    root = os.path.abspath(args.root)
    matrix_path = os.path.join(root, MATRIX)
    if not os.path.exists(matrix_path):
        print(f"gate_evidence: {MATRIX} not found under {root}", file=sys.stderr)
        return 2

    with open(matrix_path, newline="", encoding="utf-8") as handle:
        rows = list(csv.DictReader(handle))

    violations: list[str] = []
    missing_owner: list[str] = []
    passing = 0
    open_count = 0
    by_status: dict[str, int] = {}

    for row in rows:
        gate = (row.get("Gate ID") or "").strip()
        status = (row.get("Status") or "").strip().upper()
        evidence = (row.get("Evidence-ID") or "").strip()
        owner = (row.get("Owner-Task") or "").strip()

        if not gate:
            violations.append(f"{MATRIX}: a row has an empty Gate ID")
            continue

        by_status[status] = by_status.get(status, 0) + 1

        if status in PASSING:
            passing += 1
            if not evidence:
                violations.append(f"{gate}: status {status} cites no Evidence-ID")
                continue
            if resolve(root, evidence) is None:
                violations.append(
                    f"{gate}: status {status} cites Evidence-ID {evidence!r}, "
                    "which does not resolve under any evidence root"
                )
        elif status in OPEN:
            open_count += 1
            if not owner:
                missing_owner.append(
                    f"{gate}: status {status} has no Owner-Task (open work must be owned)"
                )
        else:
            violations.append(f"{gate}: unrecognised Status {status!r}")

    total = len(rows)
    print(f"gate_evidence: {MATRIX}")
    print(f"  rows                {total}")
    print(f"  PASSED              {passing}")
    print(f"  open (no evidence)  {open_count}")
    for status, count in sorted(by_status.items()):
        if status not in PASSING and status not in OPEN:
            print(f"  {status:<19} {count}")

    if violations:
        print(f"\n  {len(violations)} violation(s):")
        for line in violations[: args.max_report]:
            print(f"    - {line}")
        if len(violations) > args.max_report:
            print(f"    ... and {len(violations) - args.max_report} more")
    if missing_owner:
        print(f"\n  {len(missing_owner)} open row(s) without an owner:")
        for line in missing_owner[: args.max_report]:
            print(f"    - {line}")

    if violations or missing_owner:
        print(
            "\nFAIL: the register claims more than the tree can prove. "
            "Attach real evidence, or set Status to 'NOT RUN' with an Owner-Task."
        )
        return 2

    print("\nOK: every PASSED gate cites evidence that resolves.")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
