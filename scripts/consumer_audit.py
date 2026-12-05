#!/usr/bin/env python3
"""Consumer dependency audit (ADR-P0-06, P4). Static; parses manifests, no build.

A consumer root (distribution.toml [consumer].roots) may depend only on packages
whose distribution class is public or non-internal. Every dependency -- normal,
dev, build, target-specific, workspace-inherited, renamed -- is resolved to a
*package identity* and checked.

Workspace-inherited (`{ workspace = true }`) deps are resolved against the
enclosing [workspace.dependencies], including renames, because a leaf key like
`kelson-postgres` hides an internal package `adapters` behind it. A path/git dep
on an internal package fails even if it is not a member on this machine.

Exit 0 = clean, 1 = violation(s), 2 = registry/config error.
"""
from __future__ import annotations
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def load(p: Path) -> dict:
    with open(p, "rb") as f:
        return tomllib.load(f)


def enclosing_workspace(manifest: Path) -> dict:
    """Nearest ancestor Cargo.toml with [workspace.dependencies]."""
    for parent in [manifest.parent, *manifest.parent.parents]:
        c = parent / "Cargo.toml"
        if c.exists():
            try:
                doc = load(c)
            except Exception:  # noqa: BLE001
                continue
            wd = doc.get("workspace", {}).get("dependencies")
            if isinstance(wd, dict):
                return wd
            if doc.get("workspace") is not None and parent == manifest.parent:
                continue
    return {}


def dep_sections(doc: dict):
    for s in ("dependencies", "dev-dependencies", "build-dependencies"):
        if isinstance(doc.get(s), dict):
            yield s, doc[s]
    tgt = doc.get("target")
    if isinstance(tgt, dict):
        for name, spec in tgt.items():
            if not isinstance(spec, dict):
                continue
            for s in ("dependencies", "dev-dependencies", "build-dependencies"):
                if isinstance(spec.get(s), dict):
                    yield f"target.{name}.{s}", spec[s]


def resolve(key: str, spec, ws_deps: dict) -> str:
    """Package identity for a dependency entry."""
    if isinstance(spec, dict) and spec.get("workspace") is True:
        spec = ws_deps.get(key, {})
    if isinstance(spec, dict):
        pkg = spec.get("package")
        if isinstance(pkg, str):
            return pkg
    return key


def main() -> int:
    try:
        cfg = load(ROOT / "distribution.toml")
    except Exception as e:  # noqa: BLE001
        print(f"consumer-audit [!!]: cannot read distribution.toml: {e}")
        return 2
    internal = set(cfg.get("classes", {}).get("internal", []))
    public = set(cfg.get("classes", {}).get("public", []))
    root_cfg = cfg.get("consumer", {})
    roots = root_cfg.get("roots", [])
    exempt = [e.get("path", "") for e in root_cfg.get("exempt", [])]

    def is_publicish(pid: str) -> bool:
        return pid in public or pid == "kelson" or pid == "keel" or pid not in internal

    def under_exempt(rel: str) -> bool:
        r = rel.replace("\\", "/")
        return any(r == e or r.startswith(e.rstrip("/") + "/") for e in exempt)

    violations = []
    checked = 0
    for r in roots:
        base = ROOT / r
        if not base.exists():
            continue
        for manifest in sorted(base.rglob("Cargo.toml")):
            rel = manifest.parent.relative_to(ROOT).as_posix()
            if under_exempt(rel):
                continue
            try:
                doc = load(manifest)
            except Exception as e:  # noqa: BLE001
                violations.append((rel, "<parse>", f"cannot parse: {e}"))
                continue
            ws_deps = enclosing_workspace(manifest)
            for section, table in dep_sections(doc):
                for key, spec in table.items():
                    pid = resolve(key, spec, ws_deps)
                    checked += 1
                    if not is_publicish(pid):
                        violations.append(
                            (rel, key, f"{section}: '{key}' resolves to internal package '{pid}'"))

    for rel, key, why in violations:
        print(f"[FAIL] {rel}: {key}: {why}")
    print(f"consumer-audit: roots={len(roots)} deps_checked={checked} violations={len(violations)}")
    if not roots:
        print("consumer-audit [!!]: distribution.toml declares no [consumer].roots")
        return 2
    return 0 if not violations else 1


if __name__ == "__main__":
    sys.exit(main())
