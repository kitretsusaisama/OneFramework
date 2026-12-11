"""Architecture reconciliation: find the competing package generations.

EGHIL contains several architecture generations that coexist. This tool
measures them rather than describing them, so the "three umbrellas + 58
granular packages" claim can be checked against the tree.

Run from the repository root:

    python tools/audit/arch_audit.py
"""

from __future__ import annotations

import csv
import json
import re
import sys
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "docs"))
import doclib  # noqa: E402

OUT = ROOT / "docs" / "engineering"


def read(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return ""


def rust_files(base: Path) -> list[Path]:
    if not base.is_dir():
        return []
    return sorted(p for p in base.rglob("*.rs") if "target" not in p.parts and ".tmp" not in p.parts)


def parse_toml(path: Path) -> dict[str, object]:
    text = read(path)
    info: dict[str, object] = {"name": "", "description": "", "externals": [], "workspace_deps": []}
    if not text:
        return info
    m = re.search(r'^name\s*=\s*"([^"]*)"', text, re.M)
    if m:
        info["name"] = m.group(1)
    m = re.search(r'^description\s*=\s*"([^"]*)"', text, re.M)
    if m:
        info["description"] = m.group(1)

    in_deps = False
    ext: list[str] = []
    ws: list[str] = []
    for line in text.splitlines():
        s = line.strip()
        if s.startswith("["):
            in_deps = bool(re.match(r"^\[(?:[a-z0-9_-]+\.)?(?:dependencies|dev-dependencies)\]$", s))
            continue
        if not in_deps or not s or s.startswith("#"):
            continue
        m = re.match(r"^([A-Za-z0-9_-]+)\s*=", s)
        if not m:
            continue
        if "workspace = true" in s:
            ws.append(m.group(1))
        else:
            ext.append(m.group(1))
    info["externals"] = sorted(set(ext))
    info["workspace_deps"] = sorted(set(ws))
    return info


def packages() -> list[dict[str, object]]:
    """Every package directory with a Cargo.toml, with its generation family."""
    rows = []
    for base_rel in ("crates", "platform", "framework", "tooling", "examples", "automation", "xtask", "conformance"):
        base = ROOT / base_rel
        if not base.is_dir():
            continue
        candidates = [base] if (base / "Cargo.toml").is_file() else [
            c for c in sorted(base.iterdir()) if c.is_dir() and (c / "Cargo.toml").is_file()
        ]
        for directory in candidates:
            info = parse_toml(directory / "Cargo.toml")
            files = rust_files(directory)
            lines = sum(read(p).count("\n") for p in files)
            tests = sum(len(re.findall(r"#\[(?:tokio::)?test\]", read(p))) for p in files)
            rel = doclib.rel_posix(directory, ROOT)
            # Generation classification: the tree has three coexisting families.
            if rel.startswith("crates/"):
                generation = "umbrella (crates/*)"
            elif rel.startswith("platform/"):
                generation = "granular (platform/eghil-*)"
            elif rel.startswith("framework/"):
                generation = "facade (framework/*)"
            elif rel.startswith("tooling/"):
                generation = "tooling"
            elif rel.startswith("examples/"):
                generation = "example"
            elif rel.startswith("conformance/"):
                generation = "conformance fixture"
            elif rel.startswith("automation/"):
                generation = "automation"
            else:
                generation = "root (xtask)"
            rows.append(
                {
                    "path": rel,
                    "name": str(info["name"]),
                    "generation": generation,
                    "description": str(info["description"]),
                    "files": len(files),
                    "lines": lines,
                    "tests": tests,
                    "externals": info["externals"],
                    "workspace_deps": info["workspace_deps"],
                }
            )
    return rows


def duplicate_responsibilities(rows: list[dict[str, object]]) -> list[dict[str, object]]:
    """Find crates whose declared purpose overlaps another's.

    Overlap is detected by shared significant words between descriptions, and
    by one crate depending on another in a different generation with a similar
    name stem. This is a heuristic and is labelled as one.
    """
    STOP = {
        "the", "and", "for", "with", "that", "this", "from", "into", "only",
        "layer", "core", "contracts", "crate", "package", "eghil", "eghil",
        "a", "an", "of", "to", "in", "on", "by", "is", "it", "as", "or",
    }
    words: dict[str, set[str]] = {}
    for row in rows:
        tokens = {
            w.lower() for w in re.findall(r"[A-Za-z]{4,}", str(row["description"]))
            if w.lower() not in STOP
        }
        words[str(row["path"])] = tokens

    overlaps = []
    paths = [str(r["path"]) for r in rows]
    for i, left in enumerate(paths):
        for right in paths[i + 1:]:
            shared = words[left] & words[right]
            if len(shared) >= 3:
                overlaps.append(
                    {
                        "left": left,
                        "right": right,
                        "shared_terms": sorted(shared),
                        "overlap": len(shared),
                    }
                )
    return sorted(overlaps, key=lambda x: -x["overlap"])


def baseline_families() -> list[dict[str, object]]:
    """Crates whose names do not match the current naming convention.

    The tree uses `keel_*` for platform crates and `kelson_*` for the CLI. A
    crate whose package name starts with something else is evidence of a name
    migration in progress.
    """
    rows = []
    for base_rel in ("platform", "crates", "framework", "tooling"):
        base = ROOT / base_rel
        if not base.is_dir():
            continue
        for directory in sorted(base.iterdir()):
            manifest = directory / "Cargo.toml"
            if not manifest.is_file():
                continue
            info = parse_toml(manifest)
            name = str(info["name"])
            if not name:
                continue
            if name.startswith(("eghil-", "keel_", "eghil-")):
                continue
            rows.append(
                {
                    "path": doclib.rel_posix(directory, ROOT),
                    "package": name,
                    "directory": directory.name,
                    "mismatch": name != directory.name,
                }
            )
    return rows


def dependency_violations(rows: list[dict[str, object]]) -> list[dict[str, object]]:
    """Cross-generation dependencies, which signal an unfinished migration.

    Resolution is by EXACT package name only. An earlier version of this
    function also matched `dep in candidate_name` as a fallback, which produced
    a phantom cycle: `crates/runtime` depends on the crates.io `tracing` crate,
    and the substring match resolved that to `platform/eghil-tracing`. Only
    declared workspace dependency names that equal a workspace package name are
    real internal edges.
    """
    by_name = {str(r["name"]): r for r in rows}
    violations = []
    unresolved = []
    for row in rows:
        for dep in row["workspace_deps"]:  # type: ignore[union-attr]
            target = by_name.get(str(dep))
            if not target:
                # `dep = { workspace = true }` uses the key as the *rename* in
                # some manifests; try the underscore/hyphen swap before giving
                # up, and record anything still unmatched rather than guessing.
                alt = str(dep).replace("_", "-")
                target = by_name.get(alt)
                if not target:
                    unresolved.append({"from": row["path"], "dep": dep})
                    continue
            if target["path"] == row["path"]:
                continue
            if target["generation"] != row["generation"]:
                violations.append(
                    {
                        "from": row["path"],
                        "from_generation": row["generation"],
                        "to": target["path"],
                        "to_generation": target["generation"],
                        "dep": dep,
                    }
                )
    return violations, unresolved


def main() -> int:
    OUT.mkdir(parents=True, exist_ok=True)
    rows = packages()
    generation_counts = Counter(str(r["generation"]) for r in rows)
    overlaps = duplicate_responsibilities(rows)
    naming = baseline_families()
    crossgen, unresolved = dependency_violations(rows)

    summary = {
        "packages_measured": len(rows),
        "generations": dict(generation_counts),
        "lines_by_generation": {
            g: sum(int(r["lines"]) for r in rows if r["generation"] == g)
            for g in generation_counts
        },
        "overlapping_descriptions": len(overlaps),
        "naming_mismatches": len(naming),
        "cross_generation_dependencies": len(crossgen),
        "unresolved_workspace_deps": len(unresolved),
    }
    (OUT / "architecture-summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")

    with (OUT / "package-generations.csv").open("w", newline="", encoding="utf-8") as fh:
        w = csv.writer(fh)
        w.writerow(["path", "package", "generation", "files", "lines", "tests", "externals", "workspace_deps"])
        for r in sorted(rows, key=lambda x: (str(x["generation"]), -int(x["lines"]))):
            w.writerow([
                r["path"], r["name"], r["generation"], r["files"], r["lines"], r["tests"],
                ";".join(r["externals"]), ";".join(r["workspace_deps"]),  # type: ignore[arg-type]
            ])

    with (OUT / "architecture-conflicts.csv").open("w", newline="", encoding="utf-8") as fh:
        w = csv.writer(fh)
        w.writerow(["kind", "left", "right", "detail"])
        for o in overlaps:
            w.writerow(["description_overlap", o["left"], o["right"], ";".join(o["shared_terms"])])
        for n in naming:
            if n["mismatch"]:
                w.writerow(["package_name_vs_directory", n["path"], n["package"], n["directory"]])
        for v in crossgen:
            w.writerow(["cross_generation_dep", v["from"], v["to"], f"{v['from_generation']} -> {v['to_generation']}"])

    print(f"packages measured    {len(rows)}")
    for g, c in sorted(generation_counts.items(), key=lambda kv: -kv[1]):
        print(f"  {g:32} {c:3} packages")
    print(f"description overlaps {len(overlaps)}")
    print(f"naming mismatches    {len(naming)}")
    print(f"cross-gen deps       {len(crossgen)}")
    print(f"-> {OUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
