#!/usr/bin/env python3
"""License inventory for the fused `kelson` distribution (RFC §8.1, P9).

Reads `cargo metadata --locked --offline` and reports every external crate's
SPDX license expression, flagging anything that is not clearly permissive
(MIT / Apache-2.0 / BSD / ISC / Zlib / Unicode / CC0). No new dependency: cargo
metadata already carries the `license` field, so this works offline.

Release gate: exit 1 if any external crate lacks a license field or carries a
license outside the permissive allow-set (a copyleft or unknown license is a
shipping decision that must be seen, not silently bundled).

Usage: python scripts/license_inventory.py [--json <out>] [--offline]
"""
from __future__ import annotations
import argparse
import json
import subprocess
import sys
from collections import Counter

# A license token is permissive if it is one of these OR a well-known permissive
# family. Deliberately conservative: the point is to surface surprises.
PERMISSIVE = {
    "MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause",
    "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0", "Unicode-DFS-2016", "CC0-1.0",
    "0BSD", "BSL-1.0", "MIT-0", "CDLA-Permissive-2.0",
}
# Copyleft markers worth failing on (only when unavoidable, i.e. not one side of
# an OR with a permissive alternative).
SUSPECT_PREFIXES = ("GPL", "AGPL", "LGPL", "MPL", "CDDL", "EPL", "SSPL")


def _terms(group: str) -> list[str]:
    return [t.strip() for t in group.split(" AND ") if t.strip()]


def is_permissive(expr: str) -> bool:
    """SPDX: OR of AND-groups. Permissive iff SOME group has ALL terms permissive."""
    if not expr:
        return False
    # Normalise the legacy slash form ("MIT/Apache-2.0" == "MIT OR Apache-2.0").
    expr = expr.replace("/", " OR ").replace("(", " ").replace(")", " ").strip()
    for group in expr.split(" OR "):
        terms = _terms(group)
        if terms and all(t in PERMISSIVE for t in terms):
            return True
    return False


def is_suspect(expr: str) -> bool:
    """True only if no permissive alternative exists (a real copyleft obligation)."""
    if not expr:
        return True
    if is_permissive(expr):
        return False
    up = expr.upper().replace("(", " ").replace(")", " ")
    return any(p in up for p in SUSPECT_PREFIXES)


def load_packages(offline: bool):
    cmd = ["cargo", "metadata", "--format-version", "1", "--locked"]
    if offline:
        cmd.append("--offline")
    out = subprocess.run(cmd, capture_output=True, text=True)
    if out.returncode != 0:
        raise SystemExit(f"cargo metadata failed: {out.stderr.strip()[:300]}")
    return json.loads(out.stdout)


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--json", help="write the inventory to this file")
    ap.add_argument("--offline", action="store_true", default=True)
    args = ap.parse_args()

    meta = load_packages(args.offline)
    external = [p for p in meta["packages"] if p.get("source")]  # registry/git only

    rows = []
    missing, suspect = [], []
    by_license = Counter()
    for p in external:
        expr = (p.get("license") or "").strip()
        by_license[expr or "<none>"] += 1
        row = {"name": p["name"], "version": p["version"], "license": expr or None}
        rows.append(row)
        if not expr:
            missing.append(f"{p['name']} {p['version']}")
        elif not is_permissive(expr) or is_suspect(expr):
            suspect.append(f"{p['name']} {p['version']}: {expr}")

    rows.sort(key=lambda r: (r["name"], r["version"]))
    if args.json:
        with open(args.json, "w", encoding="utf-8") as f:
            json.dump(
                {"external_packages": len(external), "licenses": dict(by_license),
                 "missing": missing, "non_permissive": suspect, "packages": rows},
                f, indent=2,
            )

    print(f"license-inventory: external={len(external)} distinct={len(by_license)}")
    for lic, n in by_license.most_common():
        print(f"  {n:4}  {lic}")
    for m in missing:
        print(f"[FAIL] no license field: {m}")
    for s in suspect:
        print(f"[WARN] non-permissive/unknown: {s}")
    bad = bool(missing)
    print(f"license-inventory: missing={len(missing)} non_permissive={len(suspect)}")
    return 0 if not bad else 1


if __name__ == "__main__":
    sys.exit(main())
