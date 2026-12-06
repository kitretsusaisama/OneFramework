#!/usr/bin/env python3
"""Generated-template audit (ADR-P0-06, P6 companion).

`kelson new` is the product's real consumer surface: it renders
tooling/keel-templates/{starter,project}-template and the Rust generator already
machine-checks that the rendered manifest declares exactly one dependency,
`kelson` (verify_manifest in keel-console). This script asserts the SAME
invariant from the static side, so a template edit that drifts into a multi-crate
graph fails here without needing a Rust build:

  1. every template Cargo.toml has the __KELSON_DEPENDENCY__ marker;
  2. after rendering the marker to a single `kelson = { ... }` line, the
     manifest declares exactly one dependency and it is `kelson`;
  3. every `.rs` file in the template imports only `kelson::` (and std/self/super/
     axum/external crates), never an internal keel_* crate directly.

Exit 0 clean, 1 violation, 2 config error.
"""
from __future__ import annotations
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TEMPLATES = [
    ROOT / "tooling/keel-templates/starter-template",
    ROOT / "tooling/keel-templates/project-template",
]
MARKER = "__KELSON_DEPENDENCY__"
# A rendered dependency line the generator would produce (any layout).
RENDERED_DEP = 'kelson = { path = "__KELSON_FUSED__" }'


def audit_template(tpl: Path):
    problems = []
    manifest = tpl / "Cargo.toml"
    if not manifest.exists():
        return [f"{tpl.name}: no Cargo.toml"]
    text = manifest.read_text(encoding="utf-8")
    if MARKER not in text:
        problems.append(f"{tpl.name}/Cargo.toml: missing {MARKER} placeholder")
        return problems
    rendered = text.replace(MARKER, RENDERED_DEP)
    try:
        doc = tomllib.loads(rendered)
    except Exception as e:  # noqa: BLE001
        problems.append(f"{tpl.name}/Cargo.toml: rendered manifest does not parse: {e}")
        return problems
    deps = doc.get("dependencies", {})
    if list(deps.keys()) != ["kelson"]:
        problems.append(
            f"{tpl.name}/Cargo.toml: must declare exactly one dependency `kelson`; "
            f"found {sorted(deps.keys())}"
        )
    # Source imports: only `kelson::` may name the framework.
    for rs in sorted(tpl.rglob("*.rs")):
        src = rs.read_text(encoding="utf-8")
        for m in re.finditer(r"\buse\s+([a-z_][a-z0-9_]*)::", src):
            crate = m.group(1)
            if crate.startswith("keel_") or crate in ("adapters", "platform_services", "kernel", "runtime"):
                problems.append(
                    f"{rs.relative_to(tpl)}: imports internal crate `{crate}::` "
                    f"(template must use `kelson::`)"
                )
    return problems


def main() -> int:
    all_problems = []
    for tpl in TEMPLATES:
        if not tpl.exists():
            print(f"[!!] missing template dir {tpl.relative_to(ROOT)}")
            return 2
        all_problems.extend(audit_template(tpl))
    for p in all_problems:
        print(f"[FAIL] {p}")
    print(f"template-audit: templates={len(TEMPLATES)} violations={len(all_problems)}")
    return 0 if not all_problems else 1


if __name__ == "__main__":
    sys.exit(main())
