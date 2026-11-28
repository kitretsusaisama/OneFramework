#!/usr/bin/env python3
"""
KELSON Unified Framework Architecture, SDLC & Repository Forensics
==================================================

Read-only audit. It NEVER deletes, moves, renames, or edits repository files.

Capabilities
------------
* Complete directory/file inventory with configurable exclusions.
* Git tracked/untracked/ignored/dirty status.
* Cargo workspace/package/target/dependency/feature metadata.
* Rust source dependency heuristics: mod, #[path], include!, include_str!,
  include_bytes!, env!, build.rs, FFI/dynamic loading indicators.
* Cargo path dependencies and workspace membership.
* CI, Docker, installer, migration, schema, WASM and runtime-sensitive signals.
* Exact duplicate detection using SHA-256 (bounded by size).
* Symlink inventory and dangling-link detection.
* Directory risk classification with explicit evidence and confidence.
* Unified architecture nodes, layers, bounded contexts and dependency evidence graph.
* Rust trait semantics, class/interface inheritance signals and polymorphism inventory.
* KF/P milestone, security-control and qualification-evidence traceability.
* SDLC artifact inventory and architecture-boundary/cycle review signals.
* JSON, CSV, Markdown, and Graphviz DOT output.
* Machine-readable deletion review gate; no automatic deletion authorization.

Python 3.10+; Git and Cargo recommended.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import os
import re
import subprocess
import sys
import time
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

VERSION = "4.0.0"

DEFAULT_PRUNE = {
    ".git", "target", "node_modules", ".next", ".turbo",
    ".cache", "__pycache__", ".pytest_cache", ".mypy_cache",
    ".ruff_cache", ".tox", ".venv", "venv", "env",
    "dist", "coverage", "htmlcov", "playwright-report",
    "test-results", ".parcel-cache", ".svelte-kit",
}

GENERATED_NAMES = {
    "target", "node_modules", ".next", ".nuxt", ".turbo",
    ".cache", "__pycache__", ".pytest_cache", ".mypy_cache",
    ".ruff_cache", ".tox", ".venv", "venv", "env",
    "dist", "build", "out", "coverage", "htmlcov",
    "playwright-report", "test-results", ".parcel-cache",
    ".svelte-kit", ".angular", "tmp", "temp",
}

SUSPECT_NAMES = {
    "old", "older", "legacy", "deprecated", "obsolete",
    "backup", "backups", "unused", "abandoned", "archive",
    "archived", "temporary", "copy", "copy1", "copy2",
    "duplicate", "final", "final2", "previous",
    "previous-version", "unused-code", "trash", "attic",
    "superseded", "retired", "v1-old", "v2-old",
}

PROTECTED_NAMES = {
    "src", "crates", "platform", "tests", "test", "migrations",
    "migration", "schemas", "schema", "security", "policies",
    "policy", "runtime", "workflows", "workflow", "examples",
    "benches", "scripts", "config", "configs", "contracts",
    "protocol", "protocols", "identity", "auth", "authorization",
    "tenancy", "deployment", "release", "installer", "ci",
    ".github", ".cargo", "fixtures", "keys", "certs",
}

SENSITIVE_COMPONENTS = {
    "security", "crypto", "cryptography", "key", "keys",
    "identity", "auth", "authorization", "tenant", "tenancy",
    "migration", "migrations", "recovery", "rollback",
    "activation", "fencing", "journal", "audit", "policy",
    "installer", "release", "signature", "attestation",
}

TEXT_SUFFIXES = {
    ".rs", ".toml", ".json", ".yaml", ".yml", ".md", ".txt",
    ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".py",
    ".sh", ".ps1", ".sql", ".xml", ".cs", ".h", ".hpp",
    ".c", ".cpp", ".proto", ".ini", ".conf", ".lock",
    ".bat", ".cmd", ".wxs", ".wxi",
}

MAX_TEXT_BYTES = 3 * 1024 * 1024
MAX_HASH_BYTES = 512 * 1024 * 1024

RUST_PATH_PATTERNS = [
    ("rust_mod", re.compile(r"(?m)^\s*(?:pub\s+)?mod\s+([A-Za-z_][\w]*)\s*;")),
    ("rust_path_attr", re.compile(r'(?m)#\s*\[\s*path\s*=\s*"([^"]+)"\s*\]')),
    ("include", re.compile(r'\binclude!\s*\(\s*"([^"]+)"\s*\)')),
    ("include_str", re.compile(r'\binclude_str!\s*\(\s*"([^"]+)"\s*\)')),
    ("include_bytes", re.compile(r'\binclude_bytes!\s*\(\s*"([^"]+)"\s*\)')),
]

RUNTIME_MARKERS = (
    "libloading", "dlopen", "loadlibrary", "load_library",
    "wasmtime", "wasmer", "wasm", "component model",
    "hot-activation", "hot_activation", "runtime generation",
    "runtime_generation", "no-rebuild", "no_rebuild",
    "plugin", "dynamic library", "dylib",
)

SECURITY_MARKERS = (
    "deny(unsafe_code)", "forbid(unsafe_code)", "zeroize",
    "constant_time", "subtle", "ring::", "rustls",
    "hpke", "ed25519", "x25519", "aes_gcm", "chacha20poly1305",
    "signature", "attestation", "fencing", "row level security",
    "row_level_security", "rls", "tenant isolation",
)

BUILD_MARKERS = (
    "build.rs", "build-dependencies", "cargo:rerun-if",
    "cargo:rustc-env", "cargo:rustc-cfg", "OUT_DIR",
    "cmake", "bindgen", "prost-build", "tonic-build",
)

DEPLOY_MARKERS = (
    "dockerfile", "docker-compose", "compose.yaml", "helm",
    "kustomize", "wix", "burn", "msi", "installer",
    "systemd", "service", "deployment", "release.yml",
    "release.yaml", "sbom", "cyclonedx", "spdx",
)

def run(cmd: list[str], cwd: Path, timeout: int = 90) -> dict[str, Any]:
    try:
        p = subprocess.run(
            cmd, cwd=cwd, capture_output=True, text=True,
            encoding="utf-8", errors="replace", timeout=timeout,
        )
        return {
            "ok": p.returncode == 0,
            "returncode": p.returncode,
            "stdout": p.stdout,
            "stderr": p.stderr,
        }
    except (OSError, subprocess.TimeoutExpired) as exc:
        return {"ok": False, "returncode": None, "stdout": "", "stderr": str(exc)}

def rel(root: Path, path: Path) -> str:
    try:
        return path.relative_to(root).as_posix() or "."
    except ValueError:
        return str(path)

def sha256(path: Path) -> str | None:
    try:
        if path.stat().st_size > MAX_HASH_BYTES:
            return None
        h = hashlib.sha256()
        with path.open("rb") as f:
            for block in iter(lambda: f.read(1024 * 1024), b""):
                h.update(block)
        return h.hexdigest()
    except OSError:
        return None

def read_text(path: Path) -> str | None:
    try:
        if path.stat().st_size > MAX_TEXT_BYTES:
            return None
        raw = path.read_bytes()
        if b"\0" in raw:
            return None
        return raw.decode("utf-8", errors="replace")
    except OSError:
        return None

def git_inventory(root: Path) -> dict[str, Any]:
    tracked_run = run(["git", "ls-files", "-z"], root)
    status_run = run(["git", "status", "--porcelain=v1", "-z", "--untracked-files=all"], root)
    ignored_run = run(["git", "ls-files", "--others", "--ignored", "--exclude-standard", "-z"], root)

    tracked = set(tracked_run["stdout"].split("\0")) if tracked_run["ok"] else set()
    ignored = set(ignored_run["stdout"].split("\0")) if ignored_run["ok"] else set()

    status: dict[str, str] = {}
    if status_run["ok"]:
        parts = status_run["stdout"].split("\0")
        for item in parts:
            if not item:
                continue
            code = item[:2]
            name = item[3:] if len(item) > 3 else ""
            if name:
                status[name.replace("\\", "/")] = code

    branch = run(["git", "branch", "--show-current"], root)
    head = run(["git", "rev-parse", "HEAD"], root)
    return {
        "available": tracked_run["ok"],
        "tracked": {x.replace("\\", "/") for x in tracked if x},
        "ignored": {x.replace("\\", "/") for x in ignored if x},
        "status": status,
        "branch": branch["stdout"].strip() if branch["ok"] else None,
        "head": head["stdout"].strip() if head["ok"] else None,
        "errors": [x["stderr"] for x in (tracked_run, status_run, ignored_run) if not x["ok"]],
    }

def cargo_metadata(root: Path) -> dict[str, Any]:
    result = run(
        ["cargo", "metadata", "--format-version", "1", "--all-features"],
        root, timeout=180,
    )
    if not result["ok"]:
        # Metadata without all-features can still recover workspace information.
        result = run(["cargo", "metadata", "--format-version", "1"], root, timeout=180)
    if not result["ok"]:
        return {"available": False, "error": result["stderr"], "packages": [], "edges": []}

    try:
        data = json.loads(result["stdout"])
    except json.JSONDecodeError as exc:
        return {"available": False, "error": str(exc), "packages": [], "edges": []}

    packages = []
    edges = []
    for pkg in data.get("packages", []):
        manifest = Path(pkg["manifest_path"]).resolve()
        packages.append({
            "id": pkg["id"],
            "name": pkg["name"],
            "version": pkg["version"],
            "manifest": rel(root, manifest),
            "root": rel(root, manifest.parent),
            "source": pkg.get("source"),
            "targets": [
                {
                    "name": t.get("name"),
                    "kind": t.get("kind", []),
                    "src_path": rel(root, Path(t["src_path"]).resolve()),
                }
                for t in pkg.get("targets", [])
            ],
            "features": sorted(pkg.get("features", {}).keys()),
            "dependencies": [
                {
                    "name": d.get("name"),
                    "rename": d.get("rename"),
                    "kind": d.get("kind"),
                    "optional": d.get("optional"),
                    "path": rel(root, Path(d["path"]).resolve()) if d.get("path") else None,
                    "req": d.get("req"),
                }
                for d in pkg.get("dependencies", [])
            ],
        })
        for dep in pkg.get("dependencies", []):
            if dep.get("path"):
                edges.append({
                    "from": rel(root, manifest.parent),
                    "to": rel(root, Path(dep["path"]).resolve()),
                    "type": "cargo_path_dependency",
                    "package": pkg["name"],
                    "dependency": dep.get("name"),
                })

    return {
        "available": True,
        "workspace_root": rel(root, Path(data["workspace_root"]).resolve()),
        "workspace_members": data.get("workspace_members", []),
        "target_directory": rel(root, Path(data["target_directory"]).resolve()),
        "packages": packages,
        "edges": edges,
        "resolve": data.get("resolve"),
    }

def scan_tree(root: Path, prune: set[str], git: dict[str, Any], do_hash: bool):
    files = []
    dirs = []
    errors = []
    hash_groups: dict[str, list[str]] = defaultdict(list)
    text_paths = []

    tracked = git["tracked"]
    ignored = git["ignored"]
    status = git["status"]

    for current, dirnames, filenames in os.walk(root, topdown=True, followlinks=False):
        current_path = Path(current)
        dirnames.sort()
        filenames.sort()

        kept = []
        for name in dirnames:
            p = current_path / name
            rp = rel(root, p)
            if p.is_symlink():
                try:
                    target = os.readlink(p)
                    exists = p.exists()
                except OSError:
                    target, exists = None, False
                files.append({
                    "path": rp, "kind": "symlink_dir", "tracked": rp in tracked,
                    "ignored": rp in ignored, "git_status": status.get(rp),
                    "size_bytes": None, "sha256": None,
                    "symlink_target": target, "symlink_target_exists": exists,
                })
                continue

            dirs.append({
                "path": rp, "name": name, "parent": rel(root, current_path),
                "pruned": name in prune, "files_direct": 0,
                "bytes_direct": 0, "tracked_direct": 0,
                "ignored_direct": 0, "symlink_direct": 0,
            })
            if name not in prune:
                kept.append(name)
        dirnames[:] = kept

        for name in filenames:
            p = current_path / name
            rp = rel(root, p)
            try:
                if p.is_symlink():
                    target = os.readlink(p)
                    exists = p.exists()
                    files.append({
                        "path": rp, "kind": "symlink_file",
                        "tracked": rp in tracked, "ignored": rp in ignored,
                        "git_status": status.get(rp), "size_bytes": None,
                        "sha256": None, "symlink_target": target,
                        "symlink_target_exists": exists,
                    })
                    continue

                st = p.stat()
                tracked_flag = rp in tracked
                ignored_flag = rp in ignored
                digest = sha256(p) if do_hash and st.st_size <= MAX_HASH_BYTES else None

                row = {
                    "path": rp, "kind": "file", "extension": p.suffix.lower(),
                    "name": name, "parent": rel(root, current_path),
                    "tracked": tracked_flag, "ignored": ignored_flag,
                    "git_status": status.get(rp), "size_bytes": st.st_size,
                    "sha256": digest, "executable": bool(st.st_mode & 0o111),
                }
                files.append(row)
                if digest:
                    hash_groups[digest].append(rp)
                if p.suffix.lower() in TEXT_SUFFIXES or name in {
                    "Dockerfile", "Makefile", "Justfile", "Cargo.lock",
                }:
                    text_paths.append(p)

                # Populate direct directory statistics.
                for d in dirs:
                    if d["path"] == rel(root, current_path):
                        d["files_direct"] += 1
                        d["bytes_direct"] += st.st_size
                        d["tracked_direct"] += int(tracked_flag)
                        d["ignored_direct"] += int(ignored_flag)
                        break
            except OSError as exc:
                errors.append({"path": rp, "error": str(exc)})

    duplicates = [
        {"sha256": digest, "files": paths, "count": len(paths)}
        for digest, paths in hash_groups.items() if len(paths) > 1
    ]
    return files, dirs, text_paths, duplicates, errors

def rust_edges(root: Path, text_paths: list[Path]) -> tuple[list[dict], list[dict]]:
    edges = []
    findings = []
    for path in text_paths:
        if path.suffix.lower() != ".rs":
            continue
        content = read_text(path)
        if content is None:
            continue
        source = rel(root, path)
        for kind, pattern in RUST_PATH_PATTERNS:
            for match in pattern.finditer(content):
                value = match.group(1)
                if kind == "rust_mod":
                    base = path.parent
                    candidates = [base / f"{value}.rs", base / value / "mod.rs"]
                    existing = [rel(root, x) for x in candidates if x.exists()]
                    edges.append({
                        "from": source, "symbol": value, "type": kind,
                        "resolved_candidates": existing,
                        "resolution": "resolved" if existing else "unresolved_or_inline",
                    })
                else:
                    target = (path.parent / value).resolve()
                    edges.append({
                        "from": source, "to": rel(root, target),
                        "symbol": value, "type": kind,
                        "resolution": "exists" if target.exists() else "missing",
                    })

        lower = content.lower()
        for marker in RUNTIME_MARKERS:
            if marker in lower:
                findings.append({
                    "path": source, "category": "runtime_dynamic_loading",
                    "evidence": marker,
                })
        for marker in SECURITY_MARKERS:
            if marker in lower:
                findings.append({
                    "path": source, "category": "security_sensitive",
                    "evidence": marker,
                })
        if "unsafe" in lower or "extern \"c\"" in lower:
            findings.append({
                "path": source, "category": "unsafe_or_ffi",
                "evidence": "unsafe token or extern C declaration",
            })
    return edges, findings

def content_signals(root: Path, text_paths: list[Path]) -> dict[str, list[dict]]:
    results = defaultdict(list)
    for path in text_paths:
        content = read_text(path)
        if content is None:
            continue
        lower = content.lower()
        rp = rel(root, path)
        for marker in BUILD_MARKERS:
            if marker.lower() in lower:
                results["build_system"].append({"path": rp, "evidence": marker})
        for marker in DEPLOY_MARKERS:
            if marker.lower() in lower or marker.lower() in path.name.lower():
                results["deployment_release"].append({"path": rp, "evidence": marker})
        for marker in ("migration", "schema_version", "create table", "alter table"):
            if marker in lower and (path.suffix.lower() == ".sql" or "migration" in rp.lower()):
                results["database_migration"].append({"path": rp, "evidence": marker})
        for marker in ("wasm", "wit/", ".wit", "component.wasm", "module_manifest"):
            if marker in lower or marker in rp.lower():
                results["wasm_module_contract"].append({"path": rp, "evidence": marker})
        for marker in ("include!", "include_str!", "include_bytes!", "env!", "option_env!"):
            if marker in lower:
                results["compile_time_inputs"].append({"path": rp, "evidence": marker})
    return dict(results)

def directory_classification(root: Path, dirs: list[dict], files: list[dict],
                             git: dict[str, Any], cargo: dict[str, Any],
                             rust: list[dict], signals: dict[str, list[dict]]):
    file_by_parent = defaultdict(list)
    for f in files:
        parent = str(Path(f["path"]).parent).replace("\\", "/")
        file_by_parent[parent].append(f)

    package_roots = set()
    if cargo.get("available"):
        package_roots = {p["root"] for p in cargo["packages"]}

    rust_references = defaultdict(int)
    for edge in rust:
        src_parent = str(Path(edge["from"]).parent).replace("\\", "/")
        dest = edge.get("to")
        if dest:
            rust_references[str(Path(dest).parent).replace("\\", "/")] += 1
        rust_references[src_parent] += 1

    classified = []
    for d in dirs:
        p = d["path"]
        name = d["name"].lower()
        components = {x.lower() for x in Path(p).parts}
        direct = file_by_parent.get(p, [])
        tracked_direct = sum(1 for x in direct if x["tracked"])
        ignored_direct = sum(1 for x in direct if x["ignored"])
        has_tracked_descendant = any(
            x["tracked"] and x["path"].startswith(p.rstrip("/") + "/")
            for x in files
        )
        has_files_descendant = any(
            x["path"].startswith(p.rstrip("/") + "/") for x in files
        )
        is_package = p in package_roots
        sensitive = bool(components & SENSITIVE_COMPONENTS)
        evidence = []
        score = 0

        if has_tracked_descendant:
            score += 100
            evidence.append("contains Git-tracked descendant files")
        if is_package:
            score += 100
            evidence.append("Cargo package root")
        if sensitive:
            score += 35
            evidence.append("security/runtime-critical path component")
        if p in {x["path"] for x in dirs if x.get("pruned")}:
            evidence.append("known generated directory; descendants not traversed")
        if name in SUSPECT_NAMES:
            score -= 15
            evidence.append("suspicious directory name (not proof of obsolescence)")
        if name in GENERATED_NAMES:
            score -= 10
            evidence.append("common generated/cache directory name")
        if not has_files_descendant:
            evidence.append("no files discovered below directory")
        if ignored_direct:
            evidence.append(f"{ignored_direct} directly ignored file(s)")

        if has_tracked_descendant or is_package or sensitive:
            classification = "KEEP_PROTECTED"
            confidence = "high"
        elif name in GENERATED_NAMES and not has_tracked_descendant:
            classification = "GENERATED_REVIEW"
            confidence = "medium"
        elif not has_files_descendant:
            classification = "EMPTY_OR_UNSCANNED"
            confidence = "low"
        elif name in SUSPECT_NAMES:
            classification = "REVIEW_SUSPECT"
            confidence = "low"
        else:
            classification = "UNKNOWN_REVIEW"
            confidence = "low"

        # Pruned generated directories are deliberately not deletion-approved.
        if d["pruned"] and classification == "GENERATED_REVIEW":
            evidence.append("contents pruned; inspect separately before cleanup")

        classified.append({
            **d,
            "classification": classification,
            "confidence": confidence,
            "risk_score": score,
            "evidence": evidence,
            "has_tracked_descendant": has_tracked_descendant,
            "cargo_package_root": is_package,
            "security_sensitive_path": sensitive,
            "direct_tracked_files": tracked_direct,
            "direct_ignored_files": ignored_direct,
        })
    return classified

def write_csv(path: Path, rows: list[dict], fields: list[str]):
    with path.open("w", newline="", encoding="utf-8-sig") as f:
        writer = csv.DictWriter(f, fieldnames=fields, extrasaction="ignore")
        writer.writeheader()
        for row in rows:
            cooked = dict(row)
            for key, value in cooked.items():
                if isinstance(value, (list, dict)):
                    cooked[key] = json.dumps(value, ensure_ascii=False)
            writer.writerow(cooked)


# --- v3 evidence-graph and lifecycle analysis --------------------------------

REFERENCE_SUFFIXES = {
    ".rs", ".toml", ".json", ".yaml", ".yml", ".md", ".txt",
    ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".py",
    ".sh", ".ps1", ".sql", ".xml", ".cs", ".h", ".hpp",
    ".c", ".cpp", ".proto", ".ini", ".conf", ".bat", ".cmd",
    ".wxs", ".wxi", ".properties", ".gradle", ".kts",
}
TEST_PATH_RE = re.compile(r"(^|/)(tests?|benches|fixtures|e2e|integration|acceptance)(/|$)|(_test|_tests|\.spec\.|\.test\.)", re.I)
CI_PATH_RE = re.compile(r"(^|/)(\.github/workflows|\.gitlab|azure-pipelines|Jenkinsfile|buildkite|\.circleci)(/|$)", re.I)


def git_history(root: Path, tracked: set[str]) -> dict[str, Any]:
    """Bounded history sample; history is evidence of activity, not reachability."""
    r = run(["git", "log", "-n", "5000", "--format=%ct%x09%H%x09%an", "--name-only"], root, timeout=120)
    if not r["ok"]:
        return {"available": False, "error": r["stderr"], "paths": {}}
    latest: dict[str, dict[str, Any]] = {}
    commits: dict[str, set[str]] = defaultdict(set)
    current = None
    for line in r["stdout"].splitlines():
        if not line.strip():
            continue
        parts = line.split("\t", 2)
        if len(parts) == 3 and parts[0].isdigit():
            current = {"timestamp": int(parts[0]), "commit": parts[1], "author": parts[2]}
            continue
        path = line.replace("\\", "/").strip()
        if path and current and path in tracked:
            commits[path].add(current["commit"])
            if path not in latest or current["timestamp"] > latest[path]["timestamp"]:
                latest[path] = current.copy()
    for path, row in latest.items():
        row["observed_commit_count_5000"] = len(commits[path])
    return {"available": True, "sampled_commits": min(5000, len(set(x["commit"] for x in latest.values()))), "paths": latest}


def ownership_and_test_map(root: Path, files: list[dict], text_paths: list[Path],
                           git: dict[str, Any]) -> dict[str, Any]:
    codeowners = []
    for candidate in (root / "CODEOWNERS", root / ".github" / "CODEOWNERS", root / "docs" / "CODEOWNERS"):
        if candidate.is_file():
            codeowners.append({"path": rel(root, candidate), "content": read_text(candidate) or ""})
    tests, ci, manifests = [], [], []
    for f in files:
        path = f["path"]
        if f.get("kind") != "file":
            continue
        if TEST_PATH_RE.search(path):
            tests.append(path)
        if CI_PATH_RE.search(path) or Path(path).name.lower() in {"makefile", "justfile", "taskfile.yml", "azure-pipelines.yml"}:
            ci.append(path)
        if Path(path).name in {"Cargo.toml", "package.json", "pyproject.toml", "CMakeLists.txt", "build.gradle", "build.gradle.kts", "Directory.Build.props", "Directory.Build.targets"}:
            manifests.append(path)
    return {
        "codeowners_files": codeowners,
        "test_paths": sorted(tests),
        "ci_paths": sorted(ci),
        "build_manifests": sorted(manifests),
        "tracked_test_count": sum(x in git["tracked"] for x in tests),
        "untracked_test_count": sum(x not in git["tracked"] for x in tests),
    }


def textual_reference_graph(root: Path, text_paths: list[Path], dirs: list[dict],
                             max_files: int = 30000) -> dict[str, Any]:
    """Index explicit path-like references; intentionally does not claim semantic resolution."""
    candidates = set()
    for d in dirs:
        candidates.add(d["path"])
    for p in text_paths:
        candidates.add(rel(root, p))
    edges, unresolved, counts = [], [], Counter()
    path_token = re.compile(r"\"(?P<path>(?:\.?\.?/|[A-Za-z0-9_.-]+/)[A-Za-z0-9_./@{}$* -]{1,180})\"")
    scanned = 0
    for source in text_paths[:max_files]:
        content = read_text(source)
        if content is None:
            continue
        src = rel(root, source)
        for m in path_token.finditer(content):
            token = m.group("path").strip()
            if not any(x in token for x in ("/", "\\")) or token.startswith(("http://", "https://")):
                continue
            if any(x in token for x in ("${", "{{", "*", "@/", "~/")):
                unresolved.append({"from": src, "token": token, "reason": "dynamic_or_aliased_path"})
                continue
            target = (source.parent / token).resolve()
            try:
                target_rel = rel(root, target)
            except Exception:
                target_rel = str(target)
            if target.exists() and target.is_relative_to(root):
                edges.append({"from": src, "to": target_rel, "type": "textual_path_reference", "evidence": token})
                counts[target_rel] += 1
        scanned += 1
    return {
        "files_scanned": scanned,
        "files_omitted_by_cap": max(0, len(text_paths) - scanned),
        "edges": edges,
        "unresolved_dynamic_references": unresolved,
        "reference_counts": dict(counts),
        "limitations": ["String/path matches are heuristic, not language-aware", "Aliases, environment expansion, generated paths and runtime discovery are not resolved", "Absence of a match is not proof of unreachability"],
    }


def recursive_directory_metrics(dirs: list[dict], files: list[dict]) -> list[dict]:
    """Aggregate descendant metrics in O(depth * entries), without repeated full scans."""
    by_path = {d["path"]: {"descendant_files": 0, "descendant_bytes": 0, "tracked_descendant_files": 0, "ignored_descendant_files": 0, "symlinks": 0} for d in dirs}
    for f in files:
        parent = str(Path(f["path"]).parent).replace("\\", "/")
        while parent not in (".", ""):
            if parent in by_path:
                row = by_path[parent]
                if f.get("kind", "").startswith("symlink"):
                    row["symlinks"] += 1
                else:
                    row["descendant_files"] += 1
                    row["descendant_bytes"] += f.get("size_bytes") or 0
                    row["tracked_descendant_files"] += int(bool(f.get("tracked")))
                    row["ignored_descendant_files"] += int(bool(f.get("ignored")))
            parent = str(Path(parent).parent).replace("\\", "/")
    return [{"path": p, **v} for p, v in by_path.items()]


def deletion_gate(classified: list[dict], git: dict[str, Any], cargo: dict[str, Any],
                  rust_edges: list[dict], textual_graph: dict[str, Any],
                  ownership: dict[str, Any], history: dict[str, Any]) -> list[dict]:
    """A conservative evidence checklist. This scanner never grants DELETE_APPROVED."""
    protected = {p["root"] for p in cargo.get("packages", [])} if cargo.get("available") else set()
    rust_sources = {e.get("from") for e in rust_edges}
    rust_targets = set()
    for e in rust_edges:
        rust_targets.update(e.get("resolved_candidates", []))
        if e.get("to"):
            rust_targets.add(e["to"])
    textual_targets = {e["to"] for e in textual_graph.get("edges", [])}
    text_sources = {e["from"] for e in textual_graph.get("edges", [])}
    test_paths = ownership["test_paths"]
    rows = []
    for d in classified:
        path = d["path"]
        prefix = path.rstrip("/") + "/"
        descendants = [x for x in git["tracked"] if x.startswith(prefix)]
        pkg = path in protected
        referenced = any(x == path or x.startswith(prefix) for x in rust_targets | textual_targets)
        source_refs = any(x == path or x.startswith(prefix) for x in rust_sources | text_sources)
        has_tests = any(x == path or x.startswith(prefix) for x in test_paths)
        has_history = any(x == path or x.startswith(prefix) for x in history.get("paths", {}))
        blockers = []
        if descendants: blockers.append("tracked_files_present")
        if pkg: blockers.append("cargo_package_root")
        if referenced or source_refs: blockers.append("static_reference_evidence")
        if d.get("security_sensitive_path"): blockers.append("security_sensitive_path")
        if has_tests: blockers.append("test_or_fixture_path")
        if has_history: blockers.append("git_history_activity")
        rows.append({
            "path": path,
            "classification": d["classification"],
            "tracked_descendant_count": len(descendants),
            "cargo_package_root": pkg,
            "static_reference_signal": referenced or source_refs,
            "test_path_signal": has_tests,
            "git_history_signal": has_history,
            "blockers": blockers,
            "required_external_gates": [
                "owner_signoff_and_CODEOWNERS_review",
                "complete_language_and_build_graph_resolution",
                "feature_target_platform_matrix_build",
                "unit_integration_e2e_and_contract_tests",
                "installer_package_and_upgrade_repair_rollback_validation",
                "runtime_plugin_WASM_and_dynamic_loader_validation",
                "database_migration_and_RLS_regression_validation",
                "no_rebuild_activation_restart_and_crash_recovery_validation",
                "downstream_consumer_and_release_artifact_review",
                "separate_reviewed_git_commit_with_revert_plan",
            ],
            "decision": "BLOCKED" if blockers else "REQUIRES_EXTERNAL_QUALIFICATION",
            "deletion_authorized": False,
        })
    return rows


def write_dot(path: Path, cargo: dict[str, Any], rust_edges: list[dict], graph: dict[str, Any]):
    nodes, edges = set(), []
    for e in cargo.get("edges", []):
        a, b = e["from"], e["to"]
        nodes.update((a, b)); edges.append((a, b, "cargo"))
    for e in rust_edges:
        a = e.get("from"); targets = e.get("resolved_candidates", []) or ([e["to"]] if e.get("to") else [])
        for b in targets:
            nodes.update((a, b)); edges.append((a, b, e.get("type", "rust")))
    for e in graph.get("edges", []):
        a, b = e["from"], e["to"]
        nodes.update((a, b)); edges.append((a, b, "text"))
    def q(x): return '"' + x.replace('\\', '\\\\').replace('"', '\\"') + '"'
    lines = ["digraph KELSON_Evidence {", "  rankdir=LR;", "  node [shape=box];"]
    for n in sorted(nodes): lines.append(f"  {q(n)};")
    for a, b, typ in edges: lines.append(f"  {q(a)} -> {q(b)} [label={q(typ)}];")
    lines.append("}")
    path.write_text("\n".join(lines), encoding="utf-8")



# --- v4 unified-framework architecture model ---------------------------------

ARCH_EXTENSIONS = {".rs", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".py", ".java", ".cs", ".cpp", ".hpp", ".h", ".c", ".go", ".kt", ".kts", ".swift"}

DOMAIN_RULES = {
    "identity_access": ("identity", "auth", "authorization", "permission", "rbac", "abac", "session", "credential"),
    "security_trust": ("security", "crypto", "crypt", "key", "secret", "attest", "signature", "policy", "guard", "trust", "zero_trust"),
    "runtime_execution": ("runtime", "host", "executor", "engine", "generation", "activation", "loader", "wasm", "plugin", "module"),
    "control_plane_governance": ("control", "governance", "registry", "capability", "fleet", "orchestrat", "admin", "management"),
    "data_persistence": ("database", "db", "storage", "repository", "persistence", "migration", "schema", "sql", "postgres", "mysql", "cache"),
    "workflow_messaging": ("workflow", "job", "queue", "worker", "scheduler", "outbox", "inbox", "event", "message", "dispatch"),
    "network_infrastructure": ("network", "transport", "http", "grpc", "proxy", "wfp", "firewall", "infra", "deployment", "docker", "kubernetes"),
    "developer_tooling": ("cli", "tool", "codegen", "generator", "lint", "testkit", "devtool", "benchmark", "bench"),
    "observability_operations": ("observability", "telemetry", "tracing", "metric", "log", "health", "diagnostic", "monitor", "audit"),
    "documentation_product": ("docs", "documentation", "guide", "adr", "rfc", "spec", "readme", "example", "tutorial"),
    "extension_ecosystem": ("extension", "extensions", "adapter", "connector", "provider", "integration", "plugin_api"),
    "testing_qualification": ("test", "tests", "fixture", "qualification", "conformance", "chaos", "e2e", "integration", "acceptance"),
}

SDLC_RULES = {
    "requirements_and_product_definition": ("requirements", "product", "roadmap", "milestone", "acceptance", "backlog", "user story", "use case"),
    "architecture_and_design": ("architecture", "design", "adr", "rfc", "hld", "lld", "decision record", "threat model"),
    "implementation_and_build": ("src", "crates", "packages", "build.rs", "cargo.toml", "package.json", "cmakelists.txt"),
    "verification_and_validation": ("test", "tests", "spec", "fixture", "benchmark", "conformance", "qualification"),
    "security_and_compliance": ("security", "policy", "sbom", "sast", "dast", "audit", "attestation", "license", "threat"),
    "release_and_supply_chain": ("release", "changelog", "version", "sign", "artifact", "installer", "wix", "msi", "cyclonedx", "spdx"),
    "deployment_and_configuration": ("deploy", "deployment", "docker", "helm", "kustomize", "systemd", "config", "terraform", "ansible"),
    "operations_and_reliability": ("runbook", "slo", "sli", "monitor", "alert", "health", "backup", "restore", "recovery", "incident"),
    "maintenance_and_evolution": ("migration", "upgrade", "compatibility", "deprecation", "rollback", "backward compatibility", "versioning"),
}

SYMBOL_PATTERNS = {
    "rust": [
        ("struct", re.compile(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?struct\s+([A-Za-z_]\w*)")),
        ("enum", re.compile(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?enum\s+([A-Za-z_]\w*)")),
        ("trait", re.compile(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?(?:unsafe\s+)?trait\s+([A-Za-z_]\w*)\s*(?::\s*([^\{]+))?")),
        ("type", re.compile(r"(?m)^\s*(?:pub\s+)?type\s+([A-Za-z_]\w*)")),
        ("function", re.compile(r"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+([A-Za-z_]\w*)")),
        ("impl", re.compile(r"(?m)^\s*impl(?:<[^>]+>)?\s+([^\{]+)\{")),
    ],
    "typescript": [
        ("class", re.compile(r"(?m)^\s*(?:export\s+)?(?:abstract\s+)?class\s+([A-Za-z_$][\w$]*)(?:\s+extends\s+([\w.$]+))?(?:\s+implements\s+([^\{]+))?")),
        ("interface", re.compile(r"(?m)^\s*(?:export\s+)?interface\s+([A-Za-z_$][\w$]*)(?:\s+extends\s+([^\{]+))?")),
        ("function", re.compile(r"(?m)^\s*(?:export\s+)?(?:async\s+)?function\s+([A-Za-z_$][\w$]*)")),
        ("type", re.compile(r"(?m)^\s*(?:export\s+)?type\s+([A-Za-z_$][\w$]*)\s*=")),
    ],
    "python": [
        ("class", re.compile(r"(?m)^\s*class\s+([A-Za-z_]\w*)\s*(?:\(([^)]*)\))?\s*:")),
        ("function", re.compile(r"(?m)^\s*(?:async\s+)?def\s+([A-Za-z_]\w*)")),
    ],
    "java_cs": [
        ("class", re.compile(r"(?m)^\s*(?:(?:public|private|protected|abstract|sealed|static|partial|final)\s+)*class\s+([A-Za-z_]\w*)(?:\s+extends\s+([\w.$]+))?(?:\s+implements\s+([^\{]+))?")),
        ("interface", re.compile(r"(?m)^\s*(?:(?:public|private|protected)\s+)*interface\s+([A-Za-z_]\w*)(?:\s+extends\s+([^\{]+))?")),
        ("enum", re.compile(r"(?m)^\s*(?:public\s+)?enum\s+([A-Za-z_]\w*)")),
    ],
}


def _language(path: Path) -> str | None:
    ext = path.suffix.lower()
    if ext == ".rs": return "rust"
    if ext in {".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs"}: return "typescript"
    if ext == ".py": return "python"
    if ext in {".java", ".cs"}: return "java_cs"
    return None


def _domain_for(path_text: str, content: str = "") -> tuple[str, str]:
    hay = (path_text + " " + content[:12000]).lower().replace("-", "_")
    scores = []
    for domain, terms in DOMAIN_RULES.items():
        hits = [term for term in terms if term in hay]
        if hits: scores.append((len(hits), domain, hits))
    if not scores: return "unclassified", "low"
    scores.sort(reverse=True)
    confidence = "high" if scores[0][0] >= 3 and (len(scores) == 1 or scores[0][0] > scores[1][0]) else "medium"
    return scores[0][1], confidence


def build_architecture_model(root: Path, files: list[dict], dirs: list[dict], text_paths: list[Path],
                             cargo: dict[str, Any], ownership: dict[str, Any], git: dict[str, Any],
                             rust_edges: list[dict], textual_graph: dict[str, Any]) -> dict[str, Any]:
    """Create a traceable, heuristic node/edge model across repository and source symbols."""
    nodes: dict[str, dict[str, Any]] = {}
    edges: list[dict[str, Any]] = []
    unresolved: list[dict[str, Any]] = []

    def layer_for(path_text: str, domain: str = "unclassified") -> str:
        low = path_text.lower().replace("\\", "/")
        parts = set(Path(low).parts)
        if any(x in low for x in ("/tests/", "/test/", "/benches/", "/fixtures/", ".spec.", ".test.")): return "verification"
        if domain in {"security_trust", "control_plane_governance"}: return "security_and_governance"
        if domain == "documentation_product": return "documentation"
        if domain == "developer_tooling": return "developer_tooling"
        if domain == "extension_ecosystem": return "integration_and_extensions"
        if domain == "data_persistence": return "infrastructure_and_persistence"
        if domain == "network_infrastructure": return "infrastructure_and_persistence"
        if domain == "observability_operations": return "operations_and_observability"
        if domain == "runtime_execution": return "runtime_and_platform"
        if parts & {"api", "http", "routes", "handlers", "controllers", "presentation", "ui", "web"}: return "interface"
        if parts & {"application", "services", "usecases", "commands", "queries"}: return "application"
        if parts & {"domain", "entities", "aggregates", "value_objects"}: return "domain"
        if parts & {"infra", "infrastructure", "adapters", "repositories", "storage"}: return "infrastructure_and_persistence"
        return "unclassified"

    def add_node(node_id: str, kind: str, path: str, name: str, domain: str = "unclassified", **extra):
        if node_id not in nodes:
            nodes[node_id] = {"id": node_id, "kind": kind, "path": path, "name": name, "domain": domain,
                              "layer": layer_for(path, domain), **extra}
        return node_id

    def edge(src: str, dst: str, relation: str, evidence: str, confidence: str = "medium"):
        if src and dst and src != dst:
            edges.append({"from": src, "to": dst, "relation": relation, "evidence": evidence[:300], "confidence": confidence})

    repo_id = add_node("repo:.", "repository", ".", root.name, "framework_root")
    for d in dirs:
        path = d["path"]
        domain, conf = _domain_for(path)
        did = add_node("dir:" + path, "directory", path, d["name"], domain, domain_confidence=conf)
        parent = d.get("parent", ".")
        parent_id = repo_id if parent == "." else "dir:" + parent
        if parent_id in nodes: edge(parent_id, did, "contains", "filesystem parent-child", "high")
    for f in files:
        if f.get("kind") != "file": continue
        path = f["path"]
        p = root / path
        content = read_text(p) or ""
        domain, conf = _domain_for(path, content)
        fid = add_node("file:" + path, "file", path, Path(path).name, domain,
                       domain_confidence=conf, tracked=f.get("tracked", False),
                       size_bytes=f.get("size_bytes"), sha256=f.get("sha256"))
        parent = str(Path(path).parent).replace("\\", "/")
        parent_id = repo_id if parent in (".", "") else "dir:" + parent
        if parent_id in nodes: edge(parent_id, fid, "contains", "filesystem parent-child", "high")

    # Explicit source dependency edges from Rust module resolution and textual path references.
    for item in rust_edges:
        src = "file:" + item.get("from", "")
        targets = item.get("resolved_candidates", []) or ([item["to"]] if item.get("to") and item.get("resolution") in {"exists", "resolved"} else [])
        for target in targets:
            dst = "file:" + target
            if src in nodes and dst in nodes: edge(src, dst, "source_module_dependency", item.get("type", "Rust module reference"), "medium")
    for item in textual_graph.get("edges", []):
        src, dst = "file:" + item.get("from", ""), "file:" + item.get("to", "")
        if src in nodes and dst in nodes: edge(src, dst, "declared_path_dependency", item.get("evidence", "textual path reference"), "low")

    # Cargo package nodes and explicit dependency edges.
    package_ids = {}
    for pkg in cargo.get("packages", []):
        path = pkg["root"]
        pid = add_node("package:" + pkg["name"], "package", path, pkg["name"], "framework_package",
                       version=pkg.get("version"), manifest=pkg.get("manifest"), features=pkg.get("features", []), targets=pkg.get("targets", []))
        package_ids[path] = pid
        manifest_id = "file:" + pkg.get("manifest", "")
        if manifest_id in nodes: edge(pid, manifest_id, "defined_by", "Cargo.toml", "high")
        for target in pkg.get("targets", []):
            tid = "file:" + target.get("src_path", "")
            if tid in nodes: edge(pid, tid, "entrypoint", "Cargo target metadata", "high")
    for dep in cargo.get("edges", []):
        src = package_ids.get(dep.get("from"))
        dst = package_ids.get(dep.get("to"))
        if src and dst: edge(src, dst, "depends_on", "Cargo path dependency", "high")

    symbol_index: dict[str, list[str]] = defaultdict(list)
    symbol_rows = []
    for path in text_paths:
        language = _language(path)
        if not language: continue
        content = read_text(path)
        if content is None: continue
        relpath = rel(root, path)
        file_id = "file:" + relpath
        for kind, pattern in SYMBOL_PATTERNS[language]:
            for match in pattern.finditer(content):
                name = match.group(1).strip()
                line = content.count("\n", 0, match.start()) + 1
                sid = f"symbol:{relpath}::{name}::{line}"
                extra = {"language": language, "symbol_kind": kind, "line": line}
                add_node(sid, "symbol", relpath, name, nodes.get(file_id, {}).get("domain", "unclassified"), **extra)
                edge(file_id, sid, "defines", f"{kind} declaration at line {line}", "high")
                symbol_index[name].append(sid)
                symbol_rows.append({"id": sid, "path": relpath, "name": name, "kind": kind, "language": language, "line": line})
                if language == "rust" and kind == "trait":
                    supers = match.group(2) or ""
                    for base in re.findall(r"[A-Za-z_]\w*", supers):
                        unresolved.append({"source": sid, "relation": "trait_supertrait", "target_name": base, "evidence": supers.strip(), "semantics": "Rust trait supertrait; not class inheritance"})
                if kind == "class":
                    bases = []
                    if language == "python": bases = [x.strip().split("[")[0] for x in (match.group(2) or "").split(",") if x.strip()]
                    else:
                        bases += [x.strip() for x in (match.group(2) or "").split(",") if x.strip()]
                        bases += [x.strip() for x in (match.group(3) or "").split(",") if x.strip()]
                    for base in bases:
                        unresolved.append({"source": sid, "relation": "extends_or_implements", "target_name": base, "evidence": match.group(0).strip(), "semantics": "language-specific class/interface relationship; resolve target symbol"})
                if kind == "interface":
                    bases = (match.group(2) or "").split(",")
                    for base in bases:
                        if base.strip(): unresolved.append({"source": sid, "relation": "interface_extends", "target_name": base.strip(), "evidence": match.group(0).strip()})
                if kind == "impl":
                    expr = match.group(1).strip()
                    trait_match = re.match(r"(.+?)\s+for\s+([A-Za-z_]\w*(?:<[^>]+>)?)$", expr)
                    if trait_match:
                        unresolved.append({"source": sid, "relation": "implements_trait", "target_name": trait_match.group(1).strip(), "implemented_type": trait_match.group(2).strip(), "evidence": expr, "semantics": "Rust trait implementation"})
                    else:
                        unresolved.append({"source": sid, "relation": "inherent_impl", "target_name": expr, "evidence": expr, "semantics": "Rust inherent implementation; not inheritance"})

        # Polymorphism signals: trait objects, generic bounds, interface dispatch, virtual methods.
        poly_patterns = [
            ("rust_trait_object", r"\bdyn\s+([A-Z][A-Za-z0-9_]*)"),
            ("generic_trait_bound", r"\b[A-Z]\w*\s*:\s*([A-Z][A-Za-z0-9_]*)"),
            ("virtual_or_override", r"\b(?:virtual|override|abstract)\b"),
            ("function_pointer_or_callback", r"\b(?:fn\s*\(|Function\s*\(|Callable\[|dyn\s+Fn)"),
            ("interface_or_protocol_type", r"\b(?:implements|Protocol)\b"),
        ]
        for typ, pat in poly_patterns:
            for m in re.finditer(pat, content):
                line = content.count("\n", 0, m.start()) + 1
                target = m.group(1) if m.lastindex else None
                unresolved.append({"source": file_id, "relation": "polymorphism_signal", "target_name": target,
                                   "polymorphism_type": typ, "line": line, "evidence": m.group(0),
                                   "semantics": "static signal only; dispatch target and runtime behavior require compiler/runtime evidence"})

    # Resolve symbol-name relationships where unambiguous; preserve ambiguous candidates.
    resolved_relationships = []
    for item in unresolved:
        target_name = item.get("target_name")
        candidates = symbol_index.get(target_name, []) if target_name else []
        relation = item["relation"]
        if relation == "implements_trait":
            typ = item.get("implemented_type")
            type_candidates = symbol_index.get(typ, [])
            for candidate in candidates:
                for impl_node in [item["source"]]: edge(impl_node, candidate, "implements", item.get("evidence", ""), "medium")
            for candidate in type_candidates:
                edge(candidate, item["source"], "has_trait_implementation", item.get("evidence", ""), "medium")
        elif relation == "inherent_impl":
            for candidate in candidates: edge(candidate, item["source"], "implemented_by_inherent_impl", item.get("evidence", ""), "medium")
        elif relation in {"trait_supertrait", "extends_or_implements", "interface_extends"}:
            reltype = "trait_supertrait" if relation == "trait_supertrait" else ("implements_or_extends" if relation == "extends_or_implements" else "interface_extends")
            for candidate in candidates: edge(item["source"], candidate, reltype, item.get("evidence", ""), "medium")
        resolved_relationships.append({**item, "resolved_candidates": candidates, "resolution": "resolved_unique" if len(candidates) == 1 else "ambiguous" if len(candidates) > 1 else "unresolved"})

    # Preserve KF/P milestone identifiers and link every discovered reference to its source artifact.
    milestone_pattern = re.compile(r"\b(?:KF\d{1,3}(?:\.\d{1,3})?|P\d{1,3}(?:-\d{1,3})?)\b", re.I)
    milestone_refs = []
    for path in text_paths:
        content = read_text(path)
        if content is None: continue
        relpath = rel(root, path)
        file_id = "file:" + relpath
        for match in milestone_pattern.finditer(content):
            token = match.group(0).upper()
            line = content.count("\n", 0, match.start()) + 1
            mid = add_node("milestone:" + token, "milestone", relpath, token, "delivery_and_milestones")
            edge(file_id, mid, "references_milestone", f"{token} at line {line}", "high")
            milestone_refs.append({"id": token, "path": relpath, "line": line, "node_id": mid})

    # Security guarantees and qualification evidence are first-class traceability nodes.
    security_terms = (
        "default deny", "zero trust", "row level security", "rls", "anti-rollback",
        "anti rollback", "tamper-evident", "tamper evident", "key release", "key rotation",
        "revocation", "fencing", "signed policy", "execution-bound grant", "credential lease",
        "tenant isolation", "secure boot", "attestation", "encryption at rest", "egress broker",
    )
    qualification_terms = (
        "qualification report", "qualification evidence", "conformance test", "chaos test",
        "acceptance test", "integration test", "regression test", "load test", "stress test",
        "recovery test", "rollback test", "installer test", "sbom", "test report", "evidence pack",
    )
    security_inventory, qualification_inventory = [], []
    for path in text_paths:
        content = read_text(path)
        if content is None: continue
        low = content.lower()
        relpath = rel(root, path)
        file_id = "file:" + relpath
        for term in security_terms:
            if term in low:
                sid = add_node("security-control:" + hashlib.sha1((term + "|" + relpath).encode()).hexdigest()[:12],
                               "security_control", relpath, term, "security_trust", evidence_type="textual_marker")
                edge(file_id, sid, "documents_security_control", term, "medium")
                security_inventory.append({"control": term, "path": relpath, "node_id": sid})
        for term in qualification_terms:
            if term in low or term in relpath.lower():
                qid = add_node("qualification:" + hashlib.sha1((term + "|" + relpath).encode()).hexdigest()[:12],
                               "qualification_evidence", relpath, term, "testing_qualification", evidence_type="artifact_or_text_marker")
                edge(file_id, qid, "contains_qualification_signal", term, "low")
                qualification_inventory.append({"signal": term, "path": relpath, "node_id": qid})

    # SDLC stage evidence: inventory and presence only, not process effectiveness.
    sdlc = {}
    all_paths = [f["path"] for f in files if f.get("kind") == "file"]
    for stage, terms in SDLC_RULES.items():
        matched = []
        for path in all_paths:
            low = path.lower()
            if any(term in low for term in terms): matched.append(path)
        # Content-based hits add source files whose contents mention lifecycle artifacts.
        if len(matched) < 3:
            for path in text_paths:
                txt = read_text(path)
                if txt and any(term in txt.lower() for term in terms):
                    rp = rel(root, path)
                    if rp not in matched: matched.append(rp)
                    if len(matched) >= 100: break
        sdlc[stage] = {"evidence_count": len(matched), "evidence_paths": sorted(matched)[:250],
                       "status": "evidence_present" if matched else "not_detected",
                       "limitation": "Presence of artifacts does not prove that the SDLC control is implemented or enforced."}

    # Architecture boundary analysis over explicit dependency edges; excludes containment/definition edges.
    layer_rank = {"interface": 0, "application": 1, "domain": 2,
                  "infrastructure_and_persistence": 3, "runtime_and_platform": 3,
                  "integration_and_extensions": 3, "operations_and_observability": 3,
                  "developer_tooling": 3, "security_and_governance": 3,
                  "documentation": 4, "verification": 4, "unclassified": 5}
    dependency_relations = {"depends_on", "source_module_dependency", "declared_path_dependency"}
    boundary_violations = []
    layer_matrix = Counter()
    adjacency = defaultdict(set)
    for e in edges:
        if e["relation"] not in dependency_relations: continue
        a, b = nodes.get(e["from"], {}), nodes.get(e["to"], {})
        la, lb = a.get("layer", "unclassified"), b.get("layer", "unclassified")
        layer_matrix[(la, lb)] += 1
        adjacency[e["from"]].add(e["to"])
        # Lower rank is more inward. An inward layer depending on an outer layer is a candidate violation.
        if la in layer_rank and lb in layer_rank and layer_rank[la] < layer_rank[lb] and "unclassified" not in (la, lb):
            boundary_violations.append({"from": e["from"], "to": e["to"], "from_layer": la, "to_layer": lb,
                                        "relation": e["relation"], "evidence": e["evidence"],
                                        "severity": "review", "note": "Candidate dependency-direction violation; validate intended ports/adapters and actual compile graph."})

    # Strongly connected components for dependency cycles (Tarjan; explicit graph only).
    index = 0
    stack = []
    on_stack = set()
    indices, lowlinks, components = {}, {}, []
    def strongconnect(v):
        nonlocal index
        indices[v] = lowlinks[v] = index; index += 1
        stack.append(v); on_stack.add(v)
        for w in adjacency.get(v, set()):
            if w not in indices:
                strongconnect(w); lowlinks[v] = min(lowlinks[v], lowlinks[w])
            elif w in on_stack: lowlinks[v] = min(lowlinks[v], indices[w])
        if lowlinks[v] == indices[v]:
            comp = []
            while True:
                w = stack.pop(); on_stack.remove(w); comp.append(w)
                if w == v: break
            if len(comp) > 1 or (len(comp) == 1 and comp[0] in adjacency.get(comp[0], set())):
                components.append(sorted(comp))
    for v in list(adjacency):
        if v not in indices: strongconnect(v)

    # Add governance/verification edges from tests to code only when filename/path cues align.
    test_nodes = ["file:" + p for p in ownership.get("test_paths", []) if "file:" + p in nodes]
    for test_id in test_nodes:
        test_path = nodes[test_id]["path"]
        stem = Path(test_path).stem.lower().replace("_test", "").replace(".spec", "").replace(".test", "")
        candidates = [nid for nid, n in nodes.items() if n["kind"] == "file" and nid != test_id and stem and stem in Path(n["path"]).stem.lower()]
        for candidate in candidates[:10]: edge(test_id, candidate, "potentially_verifies", "filename/path heuristic", "low")

    domain_counts = Counter(n["domain"] for n in nodes.values())
    kind_counts = Counter(n["kind"] for n in nodes.values())
    relation_counts = Counter(e["relation"] for e in edges)
    return {
        "model_version": "1.0", "semantics": "Evidence graph; inferred relationships are explicitly confidence-rated and are not compiler truth.",
        "nodes": list(nodes.values()), "edges": edges, "symbols": symbol_rows,
        "object_model_relationships": resolved_relationships,
        "milestone_traceability": milestone_refs,
        "security_control_inventory": security_inventory,
        "qualification_evidence_inventory": qualification_inventory,
        "sdlc": sdlc,
        "architecture_boundaries": {"layer_dependency_matrix": [{"from_layer": a, "to_layer": b, "edge_count": n} for (a, b), n in sorted(layer_matrix.items())],
                                    "candidate_direction_violations": boundary_violations, "dependency_cycles": components,
                                    "policy": "Heuristic architectural fitness signals; not a substitute for compiler-resolved dependency graphs or reviewed architecture rules."},
        "summary": {"node_count": len(nodes), "edge_count": len(edges), "symbol_count": len(symbol_rows),
                    "node_kinds": dict(kind_counts), "domains": dict(domain_counts), "relations": dict(relation_counts),
                    "candidate_layer_direction_violations": len(boundary_violations),
                    "dependency_cycles": len(components),
                    "milestone_references": len(milestone_refs),
                    "distinct_milestones": len({x["id"] for x in milestone_refs}),
                    "security_control_signals": len(security_inventory),
                    "qualification_evidence_signals": len(qualification_inventory),
                    "unresolved_object_model_relationships": sum(x["resolution"] == "unresolved" for x in resolved_relationships),
                    "ambiguous_object_model_relationships": sum(x["resolution"] == "ambiguous" for x in resolved_relationships)},
        "limitations": [
            "No compiler AST, type checking, macro expansion, proc-macro expansion, generated-code graph or complete cfg/feature matrix is performed.",
            "Rust has no conventional class inheritance; trait supertraits, trait implementations, inherent impls and composition are represented separately.",
            "Class/interface relationships in TypeScript, Python, Java and C# are regex-derived and may be incomplete or false-positive.",
            "Polymorphism markers do not prove runtime dispatch targets, object-safety, vtable behavior or behavioral substitutability.",
            "Composition/field ownership, dependency injection, reflection, service registries and runtime plugin discovery are not fully resolved.",
            "SDLC evidence counts show artifact presence only; they do not establish process compliance, review quality or control effectiveness.",
            "No architecture boundary, security property or deletion decision is certified by this static model."
        ]
    }


def write_architecture_dot(path: Path, model: dict[str, Any]):
    def q(x): return '"' + str(x).replace('\\', '\\\\').replace('"', '\\"') + '"'
    lines = ["digraph KELSON_Architecture {", "  rankdir=LR;", "  graph [compound=true];", "  node [shape=box, style=rounded];"]
    for n in model.get("nodes", []):
        label = n.get("name", n["id"]) + "\\n" + n.get("kind", "") + "\\n" + n.get("domain", "")
        lines.append(f"  {q(n['id'])} [label={q(label)}];")
    for e in model.get("edges", []):
        lines.append(f"  {q(e['from'])} -> {q(e['to'])} [label={q(e['relation'])}];")
    lines.append("}")
    path.write_text("\n".join(lines), encoding="utf-8")


def main():
    ap = argparse.ArgumentParser(description="KELSON unified framework architecture and lifecycle auditor v4")
    ap.add_argument("--root", default=".", help="Repository root")
    ap.add_argument("--out", default=None, help="Report directory; defaults to <repository>/_KELSON-UNIFIED-FRAMEWORK-AUDIT-V4")
    ap.add_argument("--no-hash", action="store_true", help="Skip SHA-256 duplicate detection")
    ap.add_argument("--no-cargo", action="store_true", help="Skip cargo metadata")
    ap.add_argument("--no-prune", action="store_true", help="Traverse generated/cache directories too")
    ap.add_argument("--extra-prune", default="", help="Comma-separated extra directory names to prune")
    ap.add_argument("--max-reference-files", type=int, default=30000, help="Maximum text files indexed for path references")
    args = ap.parse_args()

    started = time.time()
    root = Path(args.root).resolve()
    if not root.is_dir(): raise SystemExit(f"Repository root does not exist: {root}")
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out = Path(args.out).resolve() if args.out else root / "_KELSON-UNIFIED-FRAMEWORK-AUDIT-V4"
    out.mkdir(parents=True, exist_ok=True)
    prune = set() if args.no_prune else set(DEFAULT_PRUNE)
    prune.update(x.strip() for x in args.extra_prune.split(",") if x.strip())
    # Keep the report directory inside the working tree, but never scan its own
    # previous reports as source evidence on subsequent runs.
    try:
        out_relative = out.relative_to(root)
        if out_relative.parts:
            prune.add(out_relative.parts[0])
    except ValueError:
        pass

    print("[1/12] Git inventory and bounded history...")
    git = git_inventory(root)
    history = git_history(root, git["tracked"]) if git["available"] else {"available": False, "paths": {}}
    print("[2/12] Cargo workspace/package metadata...")
    cargo = {"available": False, "packages": [], "edges": []} if args.no_cargo else cargo_metadata(root)
    print("[3/12] Filesystem, symlink, status and hash inventory...")
    files, dirs, text_paths, duplicates, scan_errors = scan_tree(root, prune, git, not args.no_hash)
    print("[4/12] Rust module/runtime/security heuristics...")
    rust_edges_list, rust_findings = rust_edges(root, text_paths)
    print("[5/12] Build/deployment/migration/WASM signals...")
    signals = content_signals(root, text_paths)
    print("[6/12] Textual path-reference graph...")
    reference_graph = textual_reference_graph(root, text_paths, dirs, args.max_reference_files)
    print("[7/12] Ownership, CI and test inventory...")
    ownership = ownership_and_test_map(root, files, text_paths, git)
    print("[8/12] Unified framework nodes, object model and SDLC analysis...")
    architecture = build_architecture_model(root, files, dirs, text_paths, cargo, ownership, git, rust_edges_list, reference_graph)
    print("[9/12] Directory classification and recursive metrics...")
    classified = directory_classification(root, dirs, files, git, cargo, rust_edges_list, signals)
    recursive_metrics = recursive_directory_metrics(dirs, files)
    print("[10/12] Conservative deletion gate...")
    gate = deletion_gate(classified, git, cargo, rust_edges_list, reference_graph, ownership, history)

    tracked_count = sum(1 for x in files if x.get("tracked"))
    untracked_count = sum(1 for x in files if not x.get("tracked") and x["kind"] == "file")
    ignored_count = sum(1 for x in files if x.get("ignored"))
    status_counts = Counter(x["git_status"] for x in files if x.get("git_status"))
    class_counts = Counter(x["classification"] for x in classified)
    report = {
        "tool": "KELSON Enterprise Repository Forensics", "version": VERSION,
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "duration_seconds": round(time.time() - started, 3), "root": str(root), "output": str(out),
        "git": {"available": git["available"], "branch": git["branch"], "head": git["head"],
                "tracked_file_count": len(git["tracked"]), "ignored_file_count": len(git["ignored"]),
                "status_counts": dict(status_counts), "errors": git["errors"]},
        "git_history": history, "cargo": cargo, "ownership_ci_tests": ownership,
        "unified_architecture": architecture,
        "summary": {"directories": len(classified), "files": len(files),
                    "tracked_files_seen": tracked_count, "untracked_files_seen": untracked_count,
                    "ignored_files_seen": ignored_count, "duplicate_groups": len(duplicates),
                    "scan_errors": len(scan_errors), "directory_classifications": dict(class_counts),
                    "rust_edges": len(rust_edges_list), "textual_reference_edges": len(reference_graph["edges"]),
                    "architecture_nodes": architecture["summary"]["node_count"],
                    "architecture_edges": architecture["summary"]["edge_count"],
                    "architecture_symbols": architecture["summary"]["symbol_count"],
                    "sdlc_stages_with_evidence": sum(1 for x in architecture["sdlc"].values() if x["evidence_count"]),
                    "deletion_authorized_candidates": 0},
        "directories": classified, "recursive_directory_metrics": recursive_metrics, "files": files,
        "rust_dependency_edges": rust_edges_list, "rust_security_runtime_findings": rust_findings,
        "textual_reference_graph": reference_graph, "build_deployment_migration_signals": signals,
        "duplicate_groups": duplicates, "deletion_gate": gate, "scan_errors": scan_errors,
        "policy": {"read_only": True, "automatic_deletion": False, "deletion_authorized_candidates": 0,
                   "decision_semantics": "BLOCKED means direct evidence prevents deletion; REQUIRES_EXTERNAL_QUALIFICATION is not approval.",
                   "note": "Static analysis cannot prove runtime unreachability. External qualification is mandatory."}
    }

    print("[11/12] Writing evidence package...")
    outputs = {
        "forensics.json": report,
        "cargo-metadata.json": cargo,
        "rust-dependency-edges.json": rust_edges_list,
        "textual-reference-graph.json": reference_graph,
        "ownership-ci-tests.json": ownership,
        "git-history.json": history,
        "recursive-directory-metrics.json": recursive_metrics,
        "deletion-gate.json": gate,
        "duplicate-groups.json": duplicates,
        "runtime-security-findings.json": rust_findings,
        "architecture-model.json": architecture,
        "sdlc-assessment.json": architecture["sdlc"],
        "object-model-relationships.json": architecture["object_model_relationships"],
        "architecture-boundaries.json": architecture["architecture_boundaries"],
        "milestone-traceability.json": architecture["milestone_traceability"],
        "security-control-inventory.json": architecture["security_control_inventory"],
        "qualification-evidence-inventory.json": architecture["qualification_evidence_inventory"],
    }
    for name, obj in outputs.items():
        (out / name).write_text(json.dumps(obj, indent=2, ensure_ascii=False), encoding="utf-8")
    write_dot(out / "dependency-evidence-graph.dot", cargo, rust_edges_list, reference_graph)
    write_architecture_dot(out / "unified-framework-architecture.dot", architecture)
    write_csv(out / "architecture-nodes.csv", architecture["nodes"], ["id", "kind", "path", "name", "domain", "domain_confidence", "language", "symbol_kind", "line", "tracked", "size_bytes"])
    write_csv(out / "architecture-edges.csv", architecture["edges"], ["from", "to", "relation", "evidence", "confidence"])
    write_csv(out / "architecture-boundary-violations.csv", architecture["architecture_boundaries"]["candidate_direction_violations"], ["from", "to", "from_layer", "to_layer", "relation", "evidence", "severity", "note"])
    write_csv(out / "milestone-traceability.csv", architecture["milestone_traceability"], ["id", "path", "line", "node_id"])
    write_csv(out / "security-control-inventory.csv", architecture["security_control_inventory"], ["control", "path", "node_id"])
    write_csv(out / "qualification-evidence-inventory.csv", architecture["qualification_evidence_inventory"], ["signal", "path", "node_id"])
    write_csv(out / "object-model-relationships.csv", architecture["object_model_relationships"], ["source", "relation", "target_name", "implemented_type", "polymorphism_type", "line", "evidence", "resolved_candidates", "resolution", "semantics"])
    write_csv(out / "directories.csv", classified,
              ["path", "name", "parent", "classification", "confidence", "risk_score", "files_direct", "bytes_direct", "tracked_direct", "ignored_direct", "has_tracked_descendant", "cargo_package_root", "security_sensitive_path", "evidence"])
    write_csv(out / "files.csv", files,
              ["path", "kind", "extension", "tracked", "ignored", "git_status", "size_bytes", "sha256", "symlink_target", "symlink_target_exists"])
    write_csv(out / "deletion-gate.csv", gate,
              ["path", "classification", "tracked_descendant_count", "cargo_package_root", "static_reference_signal", "test_path_signal", "git_history_signal", "blockers", "required_external_gates", "decision", "deletion_authorized"])

    md = ["# KELSON Unified Framework Architecture & SDLC Forensics", "", f"- Version: `{VERSION}`", f"- Root: `{root}`",
          f"- Generated: `{report['generated_at_utc']}`", f"- Git branch/HEAD: `{git['branch']}` / `{git['head']}`",
          f"- Cargo metadata: `{'available' if cargo.get('available') else 'unavailable'}`", "",
          "## Executive summary", "", f"- Directories: **{len(classified)}**", f"- Files: **{len(files)}**",
          f"- Tracked files seen: **{tracked_count}**", f"- Untracked files seen: **{untracked_count}**",
          f"- Ignored files seen: **{ignored_count}**", f"- Duplicate groups: **{len(duplicates)}**",
          f"- Rust heuristic edges: **{len(rust_edges_list)}**", f"- Textual path-reference edges: **{len(reference_graph['edges'])}**",
          f"- Scan errors: **{len(scan_errors)}**",
          f"- Architecture nodes/edges/symbols: **{architecture['summary']['node_count']} / {architecture['summary']['edge_count']} / {architecture['summary']['symbol_count']}**",
          f"- Candidate layer violations / dependency cycles: **{architecture['summary']['candidate_layer_direction_violations']} / {architecture['summary']['dependency_cycles']}**",
          f"- KF/P milestone references / distinct IDs: **{architecture['summary']['milestone_references']} / {architecture['summary']['distinct_milestones']}**",
          f"- Security-control / qualification signals: **{architecture['summary']['security_control_signals']} / {architecture['summary']['qualification_evidence_signals']}**",
          f"- SDLC stages with artifact evidence: **{report['summary']['sdlc_stages_with_evidence']} / {len(architecture['sdlc'])}**",
          "- Deletion-authorized paths: **0**", "",
          "## Classification counts", "", "| Classification | Count |", "|---|---:|"]
    md += [f"| {k} | {v} |" for k, v in sorted(class_counts.items())]
    md += ["", "## Deletion gate: blocked / qualification required", "", "| Directory | Decision | Blockers |", "|---|---|---|"]
    for row in gate:
        md.append(f"| `{row['path']}` | {row['decision']} | {', '.join(row['blockers']) or 'No static blocker; external qualification still required'} |")
    md += ["", "## Unified framework architecture model", "",
           "The model inventories repository, directory, file, package and source-symbol nodes; inferred dependency and object-model relations; bounded-context classifications; and SDLC artifact-presence signals.", "",
           "### SDLC evidence inventory", "", "| Stage | Artifact evidence | Status |", "|---|---:|---|"]
    md += [f"| {stage} | {data['evidence_count']} | {data['status']} |" for stage, data in architecture["sdlc"].items()]
    md += ["", "### Object model semantics", "",
           "Rust trait supertraits, trait implementations and inherent impls are represented separately; they are not class inheritance. Class/interface inheritance and polymorphism markers in other languages are static signals, not compiler-verified behavior.", "",
           "Architecture boundary output includes a layer dependency matrix, candidate inward/outward dependency violations and strongly connected components from explicit evidence edges. Treat these as review leads, not automatic refactor instructions.", "",
           "KF/P milestone identifiers, textual security-control claims and qualification-artifact signals are retained as first-class traceability nodes. These are references and signals, not proof that a milestone is complete or a security guarantee is enforced.", "",
           "## Required external qualification", "",
           "No directory is safe to delete based on this report alone. Each candidate needs owner approval, complete dependency closure, all target/feature/platform builds, unit/integration/E2E/contract tests, installer and release validation, runtime plugin/WASM/dynamic-loader validation, DB/RLS regression, no-rebuild activation/restart/crash-recovery tests, downstream consumer review, and a separate reversible Git change.", "",
           "## Interpretation limits", "",
           "- Git history indicates prior activity, not current reachability; no history does not prove unused.",
           "- Cargo metadata is a workspace snapshot and does not prove every feature/target/platform combination.",
           "- Rust module and textual reference edges are heuristics; macros, proc macros, generated code, cfg, aliases, env vars and runtime discovery can be missed.",
           "- CI/test path inventory does not prove tests execute or cover the candidate.",
           "- Installer payloads, external repositories, downstream consumers and production runtime state require separate evidence.",
           "- `REQUIRES_EXTERNAL_QUALIFICATION` is emphatically not `DELETE_APPROVED`.", ""]
    (out / "forensics.md").write_text("\n".join(md), encoding="utf-8")
    print("[12/12] Architecture and SDLC evidence exported.")
    print("\nAUDIT COMPLETE")
    print(json.dumps(report["summary"], indent=2))
    print(f"\nEvidence package: {out}")
    print("Primary report:", out / "forensics.md")
    print("Deletion gate:", out / "deletion-gate.csv")
    print("No repository files were modified.")

if __name__ == "__main__":
    main()
