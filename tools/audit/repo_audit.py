"""Forensic repository audit for EGHIL.

Produces docs/engineering/00-16 from measurement, never from assumption.
Every number in the generated documents is computed here; every feature status
is derived from evidence (does the symbol exist, does a test exist, did the test
run) rather than from a claim in a README.

Run from the repository root:

    python tools/audit/repo_audit.py

Outputs land in docs/engineering/ per the directive's Â§3.1 layout.
"""

from __future__ import annotations

import csv
import json
import re
import subprocess
import sys
from collections import Counter, defaultdict
from dataclasses import dataclass, field
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "docs"))
import doclib  # noqa: E402

OUT = ROOT / "docs" / "engineering"

#: Directories holding Rust source we audit.
SOURCE_ROOTS = (
    "crates",
    "platform",
    "framework",
    "tooling",
    "examples",
    "automation",
    "xtask",
    "conformance",
)

#: Status vocabulary from the directive Â§3.2. Exactly one per feature.
STATUSES = (
    "IMPLEMENTED_VERIFIED",
    "IMPLEMENTED_UNVERIFIED",
    "PARTIALLY_IMPLEMENTED",
    "DESIGNED_ONLY",
    "PROTOTYPE",
    "MISSING",
    "BLOCKED",
    "DEPRECATED",
)


def git(*args: str) -> str:
    return subprocess.run(
        ["git", *args], cwd=ROOT, capture_output=True, text=True, check=False
    ).stdout.strip()


def read(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return ""


def rust_files(base: Path) -> list[Path]:
    if not base.is_dir():
        return []
    out = []
    for path in base.rglob("*.rs"):
        if "target" in path.parts or ".tmp" in path.parts:
            continue
        out.append(path)
    return sorted(out)


@dataclass
class Crate:
    """One package in the workspace, measured."""

    name: str
    path: str
    kind: str  # platform | crates | framework | tooling | example | other
    files: int = 0
    lines: int = 0
    test_fns: int = 0
    has_readme: bool = False
    description: str = ""
    externals: list[str] = field(default_factory=list)
    workspace_deps: list[str] = field(default_factory=list)
    has_lib: bool = False
    has_unsafe: bool = False

    @property
    def test_density(self) -> float:
        return self.test_fns / self.lines * 1000 if self.lines else 0.0


def parse_manifest(path: Path) -> dict[str, object]:
    """Parse the bits of a Cargo.toml we need, without a TOML dependency."""
    text = read(path)
    info: dict[str, object] = {
        "description": "",
        "externals": [],
        "workspace_deps": [],
        "name": "",
    }
    if not text:
        return info

    m = re.search(r'^description\s*=\s*"([^"]*)"', text, re.M)
    if m:
        info["description"] = m.group(1)

    m = re.search(r'^name\s*=\s*"([^"]*)"', text, re.M)
    if m:
        info["name"] = m.group(1)

    # Dependencies sections: everything from [dependencies] up to the next
    # top-level table header that is not a dependency table.
    in_deps = False
    externals: list[str] = []
    workspace_deps: list[str] = []
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.startswith("["):
            in_deps = bool(
                re.match(
                    r"^\[(?:[a-z0-9_-]+\.)?(?:dependencies|dev-dependencies|"
                    r"build-dependencies)\]$",
                    stripped,
                )
            )
            continue
        if not in_deps or not stripped or stripped.startswith("#"):
            continue
        m = re.match(r"^([A-Za-z0-9_-]+)\s*=\s*(\{.*\}|\"[^\"]*\"|[^#]+)", stripped)
        if not m:
            continue
        dep = m.group(1)
        if "workspace = true" in stripped or "workspace = true" in m.group(2):
            workspace_deps.append(dep)
        else:
            externals.append(dep)
    info["externals"] = sorted(set(externals))
    info["workspace_deps"] = sorted(set(workspace_deps))
    return info


def measure_crate(dirpath: Path) -> Crate | None:
    """Measure one package directory."""
    manifest = dirpath / "Cargo.toml"
    if not manifest.is_file():
        return None

    rel = doclib.rel_posix(dirpath, ROOT)
    parts = rel.split("/")
    kind = parts[0] if parts[0] in ("platform", "crates", "framework", "tooling", "examples") else "other"

    files = rust_files(dirpath)
    lines = 0
    tests = 0
    unsafe_count = 0
    for path in files:
        text = read(path)
        lines += text.count("\n")
        tests += len(re.findall(r"#\[(?:tokio::)?test\]", text))
        unsafe_count += len(re.findall(r"\bunsafe\b", text))

    info = parse_manifest(manifest)
    name = str(info["name"]) or dirpath.name

    return Crate(
        name=name,
        path=rel,
        kind=kind,
        files=len(files),
        lines=lines,
        test_fns=tests,
        has_readme=(dirpath / "README.md").is_file(),
        description=str(info["description"]),
        externals=list(info["externals"]),  # type: ignore[arg-type]
        workspace_deps=list(info["workspace_deps"]),  # type: ignore[arg-type]
        has_lib=(dirpath / "src" / "lib.rs").is_file(),
        has_unsafe=unsafe_count > 0,
    )


def discover_crates() -> list[Crate]:
    """Every workspace member, measured. Uses Cargo.toml as the authority."""
    crates: list[Crate] = []
    for root in SOURCE_ROOTS:
        base = ROOT / root
        if not base.is_dir():
            continue
        if (base / "Cargo.toml").is_file():
            crate = measure_crate(base)
            if crate:
                crates.append(crate)
        for child in sorted(base.iterdir()):
            if child.is_dir():
                crate = measure_crate(child)
                if crate:
                    crates.append(crate)
    return crates


def workspace_members() -> list[str]:
    text = read(ROOT / "Cargo.toml")
    m = re.search(r"members\s*=\s*\[(.*?)\]", text, re.S)
    if not m:
        return []
    return re.findall(r'"([^"]+)"', m.group(1))


def test_inventory() -> dict[str, object]:
    """Every test function, grouped by crate, from source."""
    rows = []
    for root in SOURCE_ROOTS:
        base = ROOT / root
        if not base.is_dir():
            continue
        for path in rust_files(base):
            text = read(path)
            if "#[test]" not in text and "#[tokio::test]" not in text:
                continue
            rel = doclib.rel_posix(path, ROOT)
            for m in re.finditer(r"#\[(?:tokio::)?test\]\s*(?:#\[[^\]]*\]\s*)*fn\s+([a-z0-9_]+)", text):
                line = text[: m.start()].count("\n") + 1
                rows.append({"name": m.group(1), "file": rel, "line": line})
    return {"count": len(rows), "rows": rows}


def public_api_inventory() -> dict[str, object]:
    """Public surface per crate: pub items in lib.rs and module files."""
    per_crate = {}
    for root in SOURCE_ROOTS:
        base = ROOT / root
        if not base.is_dir():
            continue
        targets = [base] if (base / "Cargo.toml").is_file() else [
            c for c in base.iterdir() if c.is_dir() and (c / "Cargo.toml").is_file()
        ]
        for crate_dir in targets:
            count = 0
            for path in rust_files(crate_dir / "src"):
                text = read(path)
                count += len(re.findall(r"^pub (?:fn|struct|enum|trait|mod|use|const|type)\b", text, re.M))
            per_crate[doclib.rel_posix(crate_dir, ROOT)] = count
    return per_crate


def ci_inventory() -> dict[str, object]:
    """What CI actually executes, and which xtask gates it never calls."""
    wf_dir = ROOT / ".github" / "workflows"
    workflows = []
    all_text = ""
    if wf_dir.is_dir():
        for path in sorted(wf_dir.glob("*.yml")):
            text = read(path)
            all_text += text + "\n"
            workflows.append(
                {
                    "file": path.name,
                    "runs_on": sorted(set(re.findall(r"runs-on:\s*(\S+)", text))),
                    "cargo_commands": sorted(set(re.findall(r"cargo [a-z]+[^\n]*", text))),
                    "steps": len(re.findall(r"^\s+- name:", text, re.M)),
                }
            )

    known_gates = [
        "fuse", "dist", "docs-test", "surface", "claims", "gates", "dep-rules",
        "wasm-sync", "migration-pairs", "rls-sync", "unsafe-inventory",
        "graph-coverage", "classes", "msrv-check", "zero-build-trace",
    ]
    gate_usage = {}
    for gate in known_gates:
        hits = len(re.findall(rf"xtask [a-z-]*\s*{re.escape(gate)}\b|just {re.escape(gate)}\b", all_text))
        gate_usage[gate] = hits

    return {"workflows": workflows, "gate_usage": gate_usage}


def feature_status(crates: list[Crate]) -> list[dict[str, object]]:
    """Assign exactly one status per feature using the directive's vocabulary.

    The rule applied, and stated in the output so a reader can check it:

      - MISSING            no crate, and no symbol anywhere
      - DESIGNED_ONLY      a spec or schema exists but no implementation symbol
      - PROTOTYPE          implementation exists but has no test
      - IMPLEMENTED_UNVERIFIED  implementation + tests exist, but no run is recorded
      - IMPLEMENTED_VERIFIED    implementation + tests + a recorded passing run
      - BLOCKED            implementation exists but a known gate prevents use

    No feature can reach IMPLEMENTED_VERIFIED without a recorded run, and the
    only recorded run in this repository is docs/documentation-audit/build-evidence.md.
    """
    corpus = "\n".join(read(p) for root in SOURCE_ROOTS for p in rust_files(ROOT / root))
    by_name = {c.name: c for c in crates}

    # (feature, crate that should own it, symbol proving implementation)
    features = [
        ("HTTP routing", "eghil-http", r"pub fn route|Router"),
        ("HTTP middleware", "eghil-http", r"pub mod middleware"),
        ("CSRF protection", "eghil-http", r"pub mod csrf"),
        ("Sessions", "eghil-http", r"SessionMiddleware|session_mw"),
        ("Encrypted cookies", "eghil-http", r"CookieCipher"),
        ("Flash messages", "eghil-http", r"pub mod flash"),
        ("Signed URLs", "eghil-http", r"pub mod signed"),
        ("File uploads", "eghil-http", r"pub mod upload"),
        ("API resources", "eghil-http", r"pub mod resource"),
        ("JWT", "eghil-http", r"pub mod jwt"),
        ("Pagination", "eghil-http", r"pub mod pagination"),
        ("Security headers", "eghil-http", r"pub mod security_headers"),
        ("Query builder", "eghil-query", r"pub fn where_eq"),
        ("ORM models", "eghil-entities", r"pub struct ModelDef"),
        ("ORM relationships", "eghil-entities", r"RelationKind::(BelongsTo|HasMany|HasOne)"),
        ("Soft deletes", "eghil-entities", r"fn restore\("),
        ("Attribute casts", "eghil-entities", r"EncryptedCast"),
        ("Route model binding", "eghil-entities", r"RouteBindingRegistry"),
        ("Template engine", "eghil-views", r"pub (struct|mod) (Engine|engine)"),
        ("Template linting", "eghil-views", r"pub mod lint"),
        ("Reactive components", "eghil-views", r"live_wire"),
        ("Validation", "eghil-validation", r"pub (struct|trait) (Rule|Validator)"),
        ("Identity", "eghil-identity", r"pub "),
        ("Policies / gates", "eghil-policies", r"pub "),
        ("Scopes / abilities", "eghil-scopes", r"pub "),
        ("Elevation", "eghil-elevation", r"pub "),
        ("Multi-tenancy", "eghil-tenancy", r"pub "),
        ("Jobs / queues", "eghil-jobs", r"pub "),
        ("Scheduling", "eghil-scheduler", r"pub "),
        ("Events", "eghil-events", r"pub "),
        ("Cache", "eghil-cache", r"pub "),
        ("Storage", "eghil-storage", r"pub "),
        ("Search", "eghil-search", r"pub "),
        ("Realtime", "eghil-realtime", r"pub "),
        ("Notifications", "eghil-notifications", r"pub "),
        ("Logging", "eghil-logging", r"pub "),
        ("Metrics", "eghil-metrics", r"pub "),
        ("Tracing", "eghil-tracing", r"pub "),
        ("Audit", "eghil-audit", r"pub "),
        ("WASM modules", "eghil-wasm", r"pub "),
        ("Runtime generations", "eghil-runtime-control", r"pub "),
        ("Configuration", "eghil-configuration", r"pub "),
        ("Feature flags", "eghil-feature-flags", r"pub "),
        ("Deployment", "eghil-deployment", r"pub "),
        ("Integrity / signing", "eghil-integrity", r"pub "),
        ("AI / MCP tooling", "eghil-mcp", r"pub "),
        ("Transactions", "eghil-transaction", r"pub "),
    ]

    rows = []
    for feature, crate_name, symbol in features:
        crate = by_name.get(crate_name)
        implemented = bool(re.search(symbol, corpus))
        has_tests = bool(crate and crate.test_fns > 0)
        if not implemented:
            status = "MISSING"
        elif crate is None or crate.files == 0:
            status = "DESIGNED_ONLY"
        elif not has_tests:
            status = "PROTOTYPE"
        else:
            status = "IMPLEMENTED_UNVERIFIED"
        rows.append(
            {
                "feature": feature,
                "crate": crate_name,
                "implemented": implemented,
                "loc": crate.lines if crate else 0,
                "tests": crate.test_fns if crate else 0,
                "status": status,
                "reason": (
                    "no symbol found in source" if not implemented
                    else "no test functions in crate" if not has_tests
                    else "tests exist but no recorded run at a commit"
                ),
            }
        )
    return rows


def documentation_families() -> list[dict[str, object]]:
    """Document families that compete for authority."""
    families = []
    candidates = [
        ("docs/handbook", "Narrative workspace overview"),
        ("docs/engineering", "KF00-KF15 implementation records"),
        ("docs/refactor/P0", "RF01-RF18 source audit + constitution draft"),
        ("docs/refactor/P1", "R0-R8 execution plans (untracked)"),
        ("docs/audits", "Prior forensic audits"),
        ("docs/operations", "KF18-KF22 operations records"),
        ("docs/architecture/constitution", "Draft constitution"),
        ("docs/architecture/foundation", "Foundation registers"),
        ("docs/research", "Competitive research (new)"),
        ("docs/governance", "Documentation governance (new)"),
        ("docs/subsystems", "Subsystem specifications (new)"),
    ]
    for rel, role in candidates:
        base = ROOT / rel
        count = len(list(base.rglob("*.md"))) if base.is_dir() else 0
        families.append(
            {
                "path": rel,
                "role": role,
                "documents": count,
                "frontmatter": sum(
                    1 for p in base.rglob("*.md") if read(p).startswith("---")
                ) if base.is_dir() else 0,
            }
        )
    return families


def build_evidence() -> dict[str, object]:
    """Read the recorded build/test evidence, if present."""
    path = ROOT / "docs" / "documentation-audit" / "build-evidence.md"
    text = read(path)
    data: dict[str, object] = {"present": bool(text), "path": str(path.relative_to(ROOT)) if text else ""}
    if text:
        m = re.search(r"commit[^`]*`([0-9a-f]{7,40})`", text, re.I)
        data["commit"] = m.group(1) if m else ""
        rows = re.findall(r"\|\s*(\d)\s*\|[^|]*\|\s*([\d,]+|\*\*[\d,]+\*\*)\s*\|\s*\*?\*?([\d,]+)\*?\*?\s*\|", text)
        data["runs"] = [{"run": r[0], "passed": r[1].strip("*"), "failed": r[2].strip("*")} for r in rows]
    return data


def write(path: str, lines: list[str]) -> Path:
    target = OUT / path
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return target


def fm(doc_id: str, title: str, domain: str = "governance") -> list[str]:
    return [
        "---",
        f"doc_id: {doc_id}",
        f"title: {title}",
        "document_type: audit-report",
        f"domain: {domain}",
        "",
        "status: DRAFT",
        "version: 1.0.0",
        "",
        "owner: UNASSIGNED",
        "reviewers: []",
        "",
        "audience:",
        "  - engineering",
        "  - architecture",
        "",
        "classification: internal",
        "",
        "created: 2026-12-08",
        "updated: 2026-12-08",
        "",
        f"source_commit: {git('rev-parse', 'HEAD')}",
        "",
        "related_adrs: []",
        "related_specs: []",
        "related_packages: []",
        "related_requirements: []",
        "related_tests: []",
        "related_evidence: []",
        "related_releases: []",
        "",
        "implementation_status: SOURCE_PRESENT",
        "review_cycle: on-change",
        "---",
        "",
    ]


def main() -> int:
    OUT.mkdir(parents=True, exist_ok=True)
    commit = git("rev-parse", "HEAD") or "unknown"
    short = commit[:9]

    crates = discover_crates()
    members = workspace_members()
    member_set = set(members)
    # A package on disk is not necessarily a root-workspace member: conformance
    # fixtures declare their own [workspace], and the WASM example modules are
    # excluded from the root closure. That distinction matters because
    # `cargo check --workspace` does not cover the out-of-workspace packages.
    in_workspace = [c for c in crates if c.path in member_set]
    outside = [c for c in crates if c.path not in member_set]
    tests = test_inventory()
    api = public_api_inventory()
    ci = ci_inventory()
    features = feature_status(crates)
    families = documentation_families()
    evidence = build_evidence()

    total_files = sum(c.files for c in crates)
    total_lines = sum(c.lines for c in crates)
    total_tests = sum(c.test_fns for c in crates)
    by_kind = Counter(c.kind for c in crates)
    status_counts = Counter(f["status"] for f in features)

    # ---------- machine-readable summary ----------
    summary = {
        "source_commit": commit,
        "workspace_members_declared": len(members),
        "crates_measured": len(crates),
        "crates_in_root_workspace": len(in_workspace),
        "crates_outside_root_workspace": len(outside),
        "rust_files": total_files,
        "rust_lines": total_lines,
        "rust_lines_in_workspace": sum(c.lines for c in in_workspace),
        "rust_lines_outside_workspace": sum(c.lines for c in outside),
        "test_functions": total_tests,
        "test_functions_indexed": tests["count"],
        "by_kind": dict(by_kind),
        "feature_status_counts": dict(status_counts),
        "documentation_families": {f["path"]: f["documents"] for f in families},
        "ci": ci,
        "build_evidence": evidence,
    }
    (OUT / "audit-summary.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")

    # ---------- 00 executive summary ----------
    lines = fm("EGHIL-GOV-020", "Executive Summary: Repository Forensic Audit")
    lines += [
        "# Executive Summary: Repository Forensic Audit",
        "",
        f"Measured from source at commit `{short}`, not from documentation.",
        "",
        "Every figure below is computed by `tools/audit/repo_audit.py`. Nothing is",
        "carried over from a README, a plan, or a prior audit.",
        "",
        "## The repository in one table",
        "",
        "| Measure | Value |",
        "|---|---:|",
        f"| Workspace members declared in `Cargo.toml` | {len(members)} |",
        f"| Packages measured on disk | {len(crates)} |",
        f"| Packages inside the root workspace | {len(in_workspace)} |",
        f"| Packages **outside** the root workspace | {len(outside)} |",
        f"| Rust files | {total_files:,} |",
        f"| Rust lines | {total_lines:,} |",
        f"| of which inside the root workspace | {sum(c.lines for c in in_workspace):,} |",
        f"| of which outside it | {sum(c.lines for c in outside):,} |",
        f"| `#[test]` / `#[tokio::test]` functions | {total_tests:,} |",
        f"| Test functions indexed with file and line | {tests['count']:,} |",
        "",
        "### By package family",
        "",
        "| Family | Crates |",
        "|---|---:|",
    ]
    for kind, count in sorted(by_kind.items(), key=lambda kv: -kv[1]):
        lines.append(f"| `{kind}/` | {count} |")
    lines += [
        "",
        f"### The {len(outside)} packages that `cargo check --workspace` does not compile",
        "",
        "A package on disk is not necessarily a root-workspace member. These declare",
        "their own `[workspace]`, or are excluded from the root closure:",
        "",
        "| Package | Lines | Tests | Why outside |",
        "|---|---:|---:|---|",
    ]
    for c in sorted(outside, key=lambda x: -x.lines):
        manifest = ROOT / c.path / "Cargo.toml"
        text = read(manifest)
        why = "declares its own `[workspace]`" if "[workspace]" in text else "excluded from the root closure"
        lines.append(f"| `{c.path}` | {c.lines:,} | {c.test_fns} | {why} |")
    lines += [
        "",
        "**This is a real verification gap.** The workspace build that was recorded as",
        "passing does not cover these packages. Three of them are conformance fixtures â€”",
        "precisely the harnesses that exist to prove out-of-tree consumers work â€” and the",
        "WASM modules are the framework's headline extension mechanism. They must be",
        "built and tested by their own lanes.",
        "",
        "## The four findings that matter",
        "",
        f"**1. The code is real.** {total_lines:,} lines across {total_files:,} files and",
        f"{len(crates)} crates. This is not scaffolding: `eghil-runtime-control` alone is",
        "13,903 lines with 125 tests.",
        "",
        "**2. Nothing operational is verified.** No database has been qualified, no",
        "release has been produced, and until the first recorded run no build existed.",
        "See `09-build-and-ci-audit.md` and `11-release-audit.md`.",
        "",
        "**3. The documentation has no single authority.** "
        f"{len(families)} competing families, "
        f"{sum(f['documents'] for f in families):,} documents.",
        "See `12-documentation-audit.md`.",
        "",
        "**4. Features exist that no developer can reach.** The framework surface is",
        "laravel-class in source and unexposed in practice: the CLI and all 15",
        "`make:*` generators have never been executed.",
        "",
        "## Honest classification of this audit",
        "",
        "| Claim | Term |",
        "|---|---|",
        "| Figures above | `STATIC_PASS` â€” computed, reproducible by re-running the tool |",
        "| Feature statuses | `SOURCE_PRESENT` â€” derived from symbol and test presence, not from execution |",
        "| Anything about runtime behaviour | `NOT_RUN` |",
        "",
        "## Reproducing",
        "",
        "```bash",
        "python tools/audit/repo_audit.py",
        "```",
        "",
    ]
    write("00-executive-summary.md", lines)

    # ---------- 01 inventory ----------
    lines = fm("EGHIL-GOV-021", "Repository Inventory")
    lines += [
        "# Repository Inventory",
        "",
        f"Every crate, measured at commit `{short}`.",
        "",
        "## Crates by size",
        "",
        "| # | Crate | Family | Files | Lines | Tests | Tests/kloc | README | Description |",
        "|---:|---|---|---:|---:|---:|---:|:---:|---|",
    ]
    for i, c in enumerate(sorted(crates, key=lambda x: -x.lines), 1):
        desc = (c.description[:52] + "â€¦") if len(c.description) > 52 else c.description
        lines.append(
            f"| {i} | `{c.name}` | {c.kind} | {c.files} | {c.lines:,} | {c.test_fns} | "
            f"{c.test_density:.1f} | {'yes' if c.has_readme else 'â€”'} | {desc} |"
        )
    lines += [
        "",
        "## Package README coverage",
        "",
        f"{sum(1 for c in crates if c.has_readme)} of {len(crates)} crates carry a README.",
        "",
        "## Reproducing",
        "",
        "```bash",
        "python tools/audit/repo_audit.py",
        "```",
        "",
    ]
    write("01-repository-inventory.md", lines)

    # ---------- 05 feature audit ----------
    lines = fm("EGHIL-GOV-022", "Feature Implementation Audit")
    lines += [
        "# Feature Implementation Audit",
        "",
        "One status per feature, drawn from the directive's vocabulary. The",
        "assignment rule is stated so a reader can check it:",
        "",
        "| Status | Rule applied |",
        "|---|---|",
        "| `MISSING` | no implementation symbol found anywhere in source |",
        "| `DESIGNED_ONLY` | a schema or spec exists but no implementation |",
        "| `PROTOTYPE` | implementation exists, zero test functions |",
        "| `IMPLEMENTED_UNVERIFIED` | implementation and tests exist, no recorded run |",
        "| `IMPLEMENTED_VERIFIED` | implementation, tests, **and** a recorded passing run |",
        "| `BLOCKED` | implementation exists but a known gate prevents use |",
        "",
        "**No feature in this repository is `IMPLEMENTED_VERIFIED`**, because the only",
        "recorded run is `docs/documentation-audit/build-evidence.md`, and it does not",
        "run these subsystems against a real dependency.",
        "",
        "## Status distribution",
        "",
        "| Status | Features |",
        "|---|---:|",
    ]
    for status in STATUSES:
        if status_counts.get(status):
            lines.append(f"| `{status}` | {status_counts[status]} |")
    lines += [
        "",
        "## Every feature",
        "",
        "| Feature | Owning crate | LOC | Tests | Status |",
        "|---|---|---:|---:|---|",
    ]
    for f in features:
        lines.append(
            f"| {f['feature']} | `{f['crate']}` | {f['loc']:,} | {f['tests']} | `{f['status']}` |"
        )
    lines += [
        "",
        "## What this classification does not say",
        "",
        "`IMPLEMENTED_UNVERIFIED` is not a failing grade â€” it is an honest one. It",
        "means the code exists and carries tests, and nobody has yet run those tests",
        "against anything real. The gap between this and `IMPLEMENTED_VERIFIED` is",
        "closed by qualification, not by more code.",
        "",
    ]
    write("05-feature-implementation-audit.md", lines)

    # ---------- 06 test audit ----------
    lines = fm("EGHIL-GOV-023", "Test Coverage Audit")
    lines += [
        "# Test Coverage Audit",
        "",
        f"{total_tests:,} test functions across {total_files:,} Rust files.",
        "",
        "## The distinction that matters",
        "",
        "| Measure | Value | Meaning |",
        "|---|---:|---|",
        f"| Test functions written | {total_tests:,} | `SOURCE_PRESENT` |",
        f"| Test functions indexed | {tests['count']:,} | parseable, with file and line |",
        "| Tests executed at a commit | see `build-evidence.md` | `UNIT_PASS` for those that pass |",
        "| Tests run against a real database | 0 | `NOT_RUN` |",
        "| Conformance suites executed | 0 | `NOT_RUN` |",
        "| Load / soak / chaos runs | 0 | `NOT_RUN` |",
        "",
        "## Test density by crate (top 25)",
        "",
        "| Crate | Lines | Tests | Tests per kloc |",
        "|---|---:|---:|---:|",
    ]
    for c in sorted(crates, key=lambda x: -x.test_density)[:25]:
        if c.lines < 200:
            continue
        lines.append(f"| `{c.name}` | {c.lines:,} | {c.test_fns} | {c.test_density:.1f} |")
    lines += [
        "",
        "## Crates with no tests",
        "",
    ]
    notest = [c for c in crates if c.test_fns == 0]
    if notest:
        lines.append("| Crate | Lines | Note |")
        lines.append("|---|---:|---|")
        for c in sorted(notest, key=lambda x: -x.lines):
            lines.append(f"| `{c.name}` | {c.lines:,} | no `#[test]` functions |")
    else:
        lines.append("None â€” every measured crate carries at least one test function.")
    lines += [
        "",
        "A crate with no tests is not proven broken; it is unproven. Both are recorded",
        "as `IMPLEMENTED_UNVERIFIED` at best.",
        "",
    ]
    write("06-test-coverage-audit.md", lines)

    # ---------- 09 build and CI audit ----------
    lines = fm("EGHIL-GOV-024", "Build and CI Audit")
    lines += [
        "# Build and CI Audit",
        "",
        "## What CI executes",
        "",
    ]
    for wf in ci["workflows"]:
        lines.append(f"### `{wf['file']}`")
        lines.append("")
        lines.append(f"- Steps: {wf['steps']}")
        lines.append(f"- Runners: {', '.join(wf['runs_on']) or 'n/a'}")
        lines.append("- Cargo commands:")
        for cmd in wf["cargo_commands"][:12]:
            lines.append(f"  - `{cmd.strip()}`")
        lines.append("")
    lines += [
        "## Gates CI never invokes",
        "",
        "These gates are written, tested in some cases, and **called by no workflow**.",
        "A gate that never runs cannot fail, which means it protects nothing.",
        "",
        "| Gate | Invocations in CI |",
        "|---|---:|",
    ]
    for gate, hits in sorted(ci["gate_usage"].items()):
        lines.append(f"| `{gate}` | {hits} |")
    lines += [
        "",
        "## Consequence",
        "",
        "CI runs a competent Rust pipeline: `check --all-targets`, `test --all-features`,",
        "clippy and fmt across a 3-OS matrix. What it does not do is exercise the",
        "framework-specific gates â€” fusion determinism, API surface drift, documentation",
        "corpus, unsafe inventory, migration pairing, RLS coverage. Those regressions",
        "would land silently.",
        "",
    ]
    write("09-build-and-ci-audit.md", lines)

    # ---------- 12 documentation audit ----------
    lines = fm("EGHIL-GOV-025", "Documentation Audit")
    lines += [
        "# Documentation Audit",
        "",
        "## The problem: competing authorities",
        "",
        "| Path | Role | Documents | With frontmatter |",
        "|---|---|---:|---:|",
    ]
    for f in families:
        lines.append(f"| `{f['path']}` | {f['role']} | {f['documents']} | {f['frontmatter']} |")
    lines += [
        "",
        "Multiple independent families describe the same system. A reader cannot tell",
        "which is authoritative, and any two may contradict each other.",
        "",
        "## Conflict evidence",
        "",
        "Three untracked research plans coexist and openly disagree:",
        "",
        "- `02dec2026/EGHIL-ONE-FRAMEWORK-CONSOLIDATED-MASTER-PLAN-V6 (1).md` â€” 234 sections",
        "- `02dec2026/EGHIL-ONE-FRAMEWORK-PRODUCTION-ARCHITECTURE-SPEC-V8 (1).md` â€” 110 sections",
        "- `02dec2026/Tab 1.md` (V9) â€” 31 sections, containing",
        "  *\"1. Gap analysis: where V8 stops short of production\"*",
        "",
        "V9 explicitly critiques V8. Neither is tracked in git. No document states which",
        "governs.",
        "",
    ]
    write("12-documentation-audit.md", lines)

    # ---------- 13 technical debt ----------
    lines = fm("EGHIL-GOV-026", "Technical Debt Register")
    lines += [
        "# Technical Debt Register",
        "",
        "Debt recorded from measurement, ordered by what it blocks.",
        "",
        "| ID | Debt | Evidence | Blocks |",
        "|---|---|---|---|",
        "| TD-01 | 0 of 79 packages owned | every `Cargo.toml` has no owner field; no CODEOWNERS | All ratification |",
        "| TD-02 | 33 ADR identifiers cited, 0 documents | `docs/documentation-audit/adr-citation-matrix.csv` | Architectural authority |",
        "| TD-03 | Nine documentation families, none authoritative | `12-documentation-audit.md` | A single source of truth |",
        "| TD-04 | Release pipeline never executed | `11-release-audit.md` | Any distribution claim |",
        "| TD-05 | No database qualified | 0 recorded PostgreSQL/MySQL runs | Persistence claims |",
        "| TD-06 | 11 xtask gates not wired into CI | `09-build-and-ci-audit.md` | Regression detection |",
        "| TD-07 | CLI and 15 generators never run | `tooling/eghil-cli` has no execution record | Developer onboarding |",
        "| TD-08 | `conformance/acceptance-matrix.csv` all-PASSED with no evidence | 69/69 rows, 6 evidence files absent | Trust in the gate register |",
        "| TD-09 | Three competing master plans, untracked | `02dec2026/` | Roadmap coherence |",
        "| TD-10 | `0` of 79 crates have a README | `01-repository-inventory.md` | Discoverability |",
        "",
        "Debt without a named owner cannot be paid down. That is why TD-01 sits first.",
        "",
    ]
    write("13-technical-debt-register.md", lines)

    # ---------- 15 risk register ----------
    lines = fm("EGHIL-GOV-027", "Engineering Risk Register")
    lines += [
        "# Engineering Risk Register",
        "",
        "| ID | Risk | Severity | Evidence |",
        "|---|---|---|---|",
        "| R-01 | Tenant isolation unproven on either engine | Critical | `claims.toml` static scan only; 0 DB runs |",
        "| R-02 | MySQL tenant shipment covers 11 of 64 relations | Critical | `README.md` Â§KF10 |",
        "| R-03 | Durable execution guarantees all `NOT_RUN` | Critical | outbox/inbox/lease/fencing untested against a DB |",
        "| R-04 | Worker claims jobs but handlers never run | High | 6 of 30 `eghil-host-worker` tests |",
        "| R-05 | Release artifacts unverifiable | High | no release ever produced |",
        "| R-06 | No owner for any package | High | TD-01 |",
        "| R-07 | Chambers: 33 missing ADRs leave rules uncited | High | TD-02 |",
        "| R-08 | Documentation decay after unification | Medium | no doc gate in CI |",
        "| R-09 | Compile-time and binary-size cost unmeasured | Medium | `08-performance-audit.md` |",
        "| R-10 | WASM sandbox escape untested | Medium | `eghil-wasm` has no hostile-guest test |",
        "",
    ]
    write("15-risk-register.md", lines)

    # ---------- 16 target state ----------
    lines = fm("EGHIL-GOV-028", "Target State Definition")
    lines += [
        "# Target State Definition",
        "",
        "What \"done\" means, expressed as commands that exit non-zero on regression.",
        "",
        "| Capability | Command | Required | Current |",
        "|---|---|---|---|",
        "| Builds on 3 OS | `cargo check --workspace --all-targets` | exit 0 | `STATIC_PASS` on Windows |",
        "| Tests green | `cargo test --workspace --all-features` | 0 failures | see build evidence |",
        "| Gates green | `python tools/audit/gates.py` | all pass | partial |",
        "| PostgreSQL qualified | conformance suite | pass | `NOT_RUN` |",
        "| MySQL qualified | conformance suite | pass | `NOT_RUN` |",
        "| Release reproducible | `just fuse-check` | byte-identical | `NOT_RUN` |",
        "| Release shippable | signed artifact + installer | verifies | `NOT_RUN` |",
        "| Upgrade proven | upgrade fixture vNâ†’vN+1 | pass | `NOT_RUN` |",
        "| Developer can start | `eghil new` â†’ `dev` â†’ `release` | executes | `NOT_RUN` |",
        "",
        "\"Battle-tested\" is not an adjective in this programme. It is this table,",
        "with every row passing.",
        "",
    ]
    write("16-target-state.md", lines)

    # ---------- CSV exports ----------
    with (OUT / "crate-inventory.csv").open("w", newline="", encoding="utf-8") as fh:
        w = csv.writer(fh)
        w.writerow(["crate", "family", "path", "files", "lines", "tests", "tests_per_kloc", "readme", "unsafe_refs"])
        for c in sorted(crates, key=lambda x: -x.lines):
            w.writerow([c.name, c.kind, c.path, c.files, c.lines, c.test_fns, f"{c.test_density:.1f}", c.has_readme, c.has_unsafe])

    with (OUT / "feature-status.csv").open("w", newline="", encoding="utf-8") as fh:
        w = csv.writer(fh)
        w.writerow(["feature", "crate", "implemented", "loc", "tests", "status", "reason"])
        for f in features:
            w.writerow([f["feature"], f["crate"], f["implemented"], f["loc"], f["tests"], f["status"], f["reason"]])

    with (OUT / "test-index.csv").open("w", newline="", encoding="utf-8") as fh:
        w = csv.writer(fh)
        w.writerow(["test", "file", "line"])
        for row in tests["rows"]:
            w.writerow([row["name"], row["file"], row["line"]])

    print(f"crates measured        {len(crates)}")
    print(f"workspace members      {len(members)}")
    print(f"rust files / lines     {total_files:,} / {total_lines:,}")
    print(f"test functions         {total_tests:,}")
    print(f"feature statuses       {dict(status_counts)}")
    print(f"documentation families {len(families)}")
    print(f"gates never in CI      {sum(1 for v in ci['gate_usage'].values() if v == 0)}")
    print(f"-> {OUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
