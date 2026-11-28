#!/usr/bin/env python3
"""KELSON Repository Intelligence Package (RIP)

A read-only, single-file exporter that creates exactly six JSONL partitions:
  00_INDEX.jsonl       manifest, schemas, locators, aliases, lexical postings
  01_NODES.jsonl       repository, directory, file, crate, module, symbol, test nodes
  02_EDGES.jsonl       typed, provenance-bearing relationships
  03_SOURCES.jsonl     source manifests and original source chunks
  04_EVIDENCE.jsonl    static observations, exclusions, redactions, test inventory
  05_VIEWS.jsonl       subsystem/capability/quality views and unresolved questions

Python 3.11+, standard library only. No repository code is executed.
The exporter does not modify the scanned repository.

Important epistemic boundary: this is static repository analysis. It does not prove
runtime execution, production readiness, successful tests, or no-rebuild behavior.
Only actual command execution records supplied through --evidence-jsonl can be
represented as execution evidence; this exporter itself never runs cargo test/build.
"""
from __future__ import annotations

import argparse
import base64
import datetime as dt
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib
from collections import Counter, defaultdict
from pathlib import Path
from typing import Any, Iterable, Iterator

VERSION = "2.0.0"
FORMAT = "KELSON_RIP"
PARTITIONS = (
    "00_INDEX.jsonl", "01_NODES.jsonl", "02_EDGES.jsonl",
    "03_SOURCES.jsonl", "04_EVIDENCE.jsonl", "05_VIEWS.jsonl",
)

# Deliberately do NOT exclude generic directories such as build/, config/, generated/,
# adapters/, tests/, examples/ or docs/: they may contain first-party framework code.
EXCLUDED_DIRS = {
    ".git", ".hg", ".svn", "node_modules", "target", ".next", ".nuxt",
    ".turbo", ".cache", "__pycache__", ".pytest_cache", ".mypy_cache",
    ".ruff_cache", ".venv", "venv", "site-packages", "Pods", "DerivedData",
    "coverage", "htmlcov", ".idea", ".vscode-test", "bower_components",
}
EXCLUDED_FILES = {"thumbs.db", ".ds_store"}
SENSITIVE_NAMES = {
    ".env", ".env.local", ".env.production", ".env.development.local",
    "id_rsa", "id_ed25519", "id_ecdsa", "credentials", "credentials.json",
    "service-account.json", "secrets.json", "secrets.yaml", ".netrc", ".pgpass",
    ".pypirc", ".my.cnf", "known_hosts",
}
SENSITIVE_EXTS = {".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".ppk"}
SAFE_ENV_NAMES = {".env.example", ".env.sample", ".env.template", ".env.test.example"}
TEXT_EXTS = {
    ".rs", ".toml", ".lock", ".md", ".mdx", ".txt", ".rst", ".adoc",
    ".json", ".jsonc", ".yaml", ".yml", ".xml", ".sql", ".py", ".pyi",
    ".js", ".jsx", ".ts", ".tsx", ".mjs", ".cjs", ".html", ".htm", ".css",
    ".scss", ".sass", ".less", ".php", ".java", ".kt", ".kts", ".go", ".c",
    ".h", ".cpp", ".hpp", ".cs", ".fs", ".sh", ".bash", ".ps1", ".bat",
    ".cmd", ".ini", ".cfg", ".conf", ".properties", ".proto", ".graphql",
    ".gql", ".tf", ".hcl", ".vue", ".svelte", ".csv", ".tsv", ".log",
    ".patch", ".diff", ".mk", ".dockerfile", ".makefile", ".editorconfig",
}
SPECIAL_TEXT = {
    "Cargo.toml", "Cargo.lock", "Makefile", "Dockerfile", "Justfile", "Procfile",
    "CMakeLists.txt", "Gemfile", "Rakefile", "Taskfile.yml", "LICENSE", "NOTICE",
    "README", "CHANGELOG", "CONTRIBUTING", "CODEOWNERS", ".gitignore",
    ".gitattributes", ".gitmodules", ".editorconfig", ".dockerignore", ".npmrc",
    ".nvmrc", ".python-version", "AGENTS.md",
}
SECRET_PATTERNS: list[tuple[str, re.Pattern[str]]] = [
    ("private_key_block", re.compile(r"-----BEGIN (?:RSA |EC |OPENSSH |DSA )?PRIVATE KEY-----[\s\S]*?-----END (?:RSA |EC |OPENSSH |DSA )?PRIVATE KEY-----", re.I)),
    ("aws_access_key", re.compile(r"\bAKIA[0-9A-Z]{16}\b")),
    ("github_token", re.compile(r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{30,})\b")),
    ("google_api_key", re.compile(r"\bAIza[0-9A-Za-z_-]{30,}\b")),
    ("slack_token", re.compile(r"\bxox[baprs]-[0-9A-Za-z-]{20,}\b")),
    ("bearer_token", re.compile(r"(?i)(\bBearer\s+)[A-Za-z0-9._~+/=-]{16,}")),
    ("jwt_like", re.compile(r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b")),
    ("credential_assignment", re.compile(
        r"(?i)(\b(?:password|passwd|pwd|secret|api[_-]?key|access[_-]?token|auth[_-]?token|"
        r"client[_-]?secret|refresh[_-]?token|api[_-]?token|private[_-]?key)\b\s*[:=]\s*)(['\"]?)([^\s'\"`,;)}\]]{6,})(['\"]?)"
    )),
    ("url_password", re.compile(r"(?i)(://[^:/\s]+:)([^@/\s]{4,})(@)")),
]

RUST_DECL = re.compile(
    r"(?m)^\s*(?P<vis>pub(?:\s*\([^)]*\))?\s+)?(?P<prefix>(?:async\s+)?(?:unsafe\s+)?(?:const\s+)?(?:extern\s+\"[^\"]+\"\s+)?)"
    r"(?P<kind>fn|struct|enum|trait|type|const|static|mod|union)\s+(?P<name>[A-Za-z_][A-Za-z0-9_]*)"
)
RUST_USE = re.compile(r"(?m)^\s*(?:pub\s+)?use\s+([^;]+);")
RUST_IMPL = re.compile(r"(?m)^\s*impl(?:\s*<[^\n{}]*>)?\s+(?:(?P<trait>[\w:<>]+)\s+for\s+)?(?P<target>[\w:<>]+)")
RUST_TEST_ATTR = re.compile(r"#\s*\[\s*(?P<attr>(?:tokio::)?test|async_std::test|ignore)(?:\([^]]*\))?\s*\]")
RUST_MOD = re.compile(r"(?m)^\s*(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+([A-Za-z_][\w]*)\s*;")
PY_DECL = re.compile(r"(?m)^\s*(?:(?:async\s+)?def|class)\s+([A-Za-z_][\w]*)")
JS_DECL = re.compile(r"(?m)^\s*(?:export\s+)?(?:async\s+)?(?:function|class|interface|type|enum)\s+([A-Za-z_$][\w$]*)")
GENERIC_DECLS = {
    ".go": re.compile(r"(?m)^\s*(?:func|type)\s+(?:\([^)]*\)\s*)?([A-Za-z_]\w*)"),
    ".java": re.compile(r"(?m)^\s*(?:public|protected|private)?\s*(?:static\s+)?(?:class|interface|enum)\s+([A-Za-z_]\w*)"),
    ".php": re.compile(r"(?m)^\s*(?:public|protected|private\s+)?(?:function|class|interface|trait)\s+([A-Za-z_]\w*)"),
}
QUALITY = {
    "todo": re.compile(r"\bTODO\b"), "fixme": re.compile(r"\bFIXME\b"),
    "todo_macro": re.compile(r"\btodo!\s*\("), "unimplemented_macro": re.compile(r"\bunimplemented!\s*\("),
    "panic_macro": re.compile(r"\bpanic!\s*\("), "unwrap_call": re.compile(r"\.unwrap\s*\("),
    "expect_call": re.compile(r"\.expect\s*\("), "unsafe": re.compile(r"\bunsafe\s+(?:\{|fn|impl|trait)\b"),
    "allow_dead_code": re.compile(r"#\s*\[\s*allow\s*\(\s*dead_code\s*\)\s*\]"),
}
SIGNALS = {
    "dynamic_loading": re.compile(r"(?i)\b(libloading|dlopen|dlsym|LoadLibrary|wasmtime|wasmer|wit_bindgen)\b"),
    "compile_time_inclusion": re.compile(r"\b(?:include_bytes!|include_str!|env!|option_env!)\s*\("),
    "registry_dispatch": re.compile(r"(?i)\b(registry|register|registration|dispatch|resolver|factory|provider)\b"),
    "authentication_authorization": re.compile(r"(?i)\b(authentication|authorization|authorize|permission|policy|jwt|oauth|mfa)\b"),
    "tenant_isolation": re.compile(r"(?i)\b(tenant|tenant_id|row.level.security|create\s+policy|set_config)\b"),
    "database_persistence": re.compile(r"(?i)\b(sqlx|diesel|sea_orm|postgres|mysql|sqlite|migration|transaction|repository)\b"),
    "observability": re.compile(r"(?i)\b(tracing|opentelemetry|prometheus|metrics::|health.?check|telemetry)\b"),
    "activation_lifecycle": re.compile(r"(?i)\b(activate|activation|rollback|reconcile|lifecycle|hot.?swap|reload|generation)\b"),
}


def now() -> str:
    return dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sid(prefix: str, value: str, n: int = 20) -> str:
    return f"{prefix}:{hashlib.sha256(value.encode('utf-8', 'surrogatepass')).hexdigest()[:n]}"


def jline(obj: dict[str, Any]) -> bytes:
    return (json.dumps(obj, ensure_ascii=True, separators=(",", ":"), sort_keys=True) + "\n").encode("utf-8")


def envelope(snapshot: str, record_type: str, record_id: str, data: dict[str, Any]) -> dict[str, Any]:
    return {"v": 1, "graph_id": "kelson", "snapshot_id": snapshot, "record_type": record_type, "id": record_id, "data": data}


def sensitive(path: Path) -> str | None:
    name = path.name.lower()
    if name in SENSITIVE_NAMES:
        return "sensitive_filename"
    if path.suffix.lower() in SENSITIVE_EXTS:
        return "sensitive_extension"
    if name.startswith(".env") and name not in SAFE_ENV_NAMES:
        return "environment_secret_file"
    return None


def redact(text: str) -> tuple[str, list[dict[str, Any]]]:
    found: list[dict[str, Any]] = []
    for label, pat in SECRET_PATTERNS:
        def sub(m: re.Match[str]) -> str:
            line = text.count("\n", 0, m.start()) + 1
            if label == "credential_assignment":
                a, q1, _value, q2 = m.groups()
                replacement = a + q1 + "[REDACTED]" + q2
            elif label == "bearer_token":
                replacement = m.group(1) + "[REDACTED]"
            elif label == "url_password":
                replacement = m.group(1) + "[REDACTED]" + m.group(3)
            elif label == "private_key_block":
                replacement = re.sub(r"[^\r\n]+", "[REDACTED]", m.group(0))
            else:
                replacement = "[REDACTED]"
            found.append({"pattern": label, "line": line, "matched_chars": len(m.group(0))})
            return replacement
        text = pat.sub(sub, text)
    return text, found


def lang(path: Path) -> str:
    ext = path.suffix.lower()
    return {
        ".rs": "rust", ".toml": "toml", ".py": "python", ".pyi": "python",
        ".js": "javascript", ".jsx": "javascript", ".mjs": "javascript", ".cjs": "javascript",
        ".ts": "typescript", ".tsx": "typescript", ".php": "php", ".go": "go",
        ".java": "java", ".kt": "kotlin", ".kts": "kotlin", ".sql": "sql",
        ".md": "markdown", ".mdx": "mdx", ".json": "json", ".jsonc": "jsonc",
        ".yaml": "yaml", ".yml": "yaml", ".xml": "xml", ".sh": "shell",
        ".bash": "shell", ".ps1": "powershell", ".html": "html", ".css": "css",
        ".scss": "scss", ".c": "c", ".h": "c", ".cpp": "cpp", ".hpp": "cpp",
        ".cs": "csharp", ".tf": "terraform", ".proto": "protobuf", ".graphql": "graphql",
    }.get(ext, "text")


def category(path: Path) -> str:
    parts = {p.lower() for p in path.parts}
    name = path.name.lower()
    if name in {"cargo.toml", "cargo.lock"}:
        return "build_manifest"
    if parts & {"tests", "test", "testing", "conformance", "fixtures"} or name.startswith("test_"):
        return "test_or_fixture"
    if parts & {"docs", "doc", "adr", "runbooks", "runbook"} or name.startswith("readme"):
        return "documentation"
    if parts & {".github", ".gitlab", ".circleci", ".buildkite"}:
        return "ci_automation"
    if parts & {"migrations", "migration", "schema"} or path.suffix.lower() == ".sql":
        return "database_schema"
    if path.suffix.lower() in {".toml", ".yaml", ".yml", ".json", ".jsonc", ".ini", ".cfg", ".conf"}:
        return "configuration"
    if path.suffix.lower() in {".rs", ".py", ".js", ".jsx", ".ts", ".tsx", ".php", ".go", ".java", ".kt", ".c", ".cpp", ".cs"}:
        return "source"
    return "other_text"


def git_info(root: Path) -> dict[str, Any]:
    def git(args: list[str]) -> str | None:
        try:
            p = subprocess.run(["git", *args], cwd=root, capture_output=True, text=True,
                               encoding="utf-8", errors="replace", timeout=8,
                               stdin=subprocess.DEVNULL, check=False)
            return p.stdout.strip() if p.returncode == 0 else None
        except (OSError, subprocess.TimeoutExpired):
            return None
    top = git(["rev-parse", "--show-toplevel"])
    if not top:
        return {"available": False}
    status = git(["status", "--porcelain=v1", "--untracked-files=all"]) or ""
    entries = []
    for line in status.splitlines():
        if len(line) >= 4:
            entries.append({"status": line[:2], "path": line[3:]})
    return {"available": True, "root": top, "branch": git(["branch", "--show-current"]),
            "commit": git(["rev-parse", "HEAD"]), "dirty_entries": entries}


def walk(root: Path, follow_symlinks: bool = False, include_hidden: bool = True) -> tuple[list[Path], list[Path], list[dict[str, Any]]]:
    files: list[Path] = []
    directories: list[Path] = [root]
    excluded: list[dict[str, Any]] = []
    for base, dirs, names in os.walk(root, topdown=True, followlinks=follow_symlinks):
        b = Path(base)
        kept = []
        for d in sorted(dirs):
            p = b / d
            if d in EXCLUDED_DIRS:
                excluded.append({"path": p.relative_to(root).as_posix(), "reason": "excluded_directory"})
            elif d.startswith(".") and not include_hidden:
                excluded.append({"path": p.relative_to(root).as_posix(), "reason": "hidden_directory_disabled"})
            elif p.is_symlink() and not follow_symlinks:
                excluded.append({"path": p.relative_to(root).as_posix(), "reason": "symlink_directory_not_followed"})
            else:
                kept.append(d)
                directories.append(p)
        dirs[:] = kept
        for name in sorted(names):
            p = b / name
            rel = p.relative_to(root).as_posix()
            if name.lower() in EXCLUDED_FILES:
                excluded.append({"path": rel, "reason": "noise_file"})
                continue
            if name.startswith(".") and not include_hidden:
                excluded.append({"path": rel, "reason": "hidden_file_disabled"})
                continue
            if p.is_symlink() and not follow_symlinks:
                excluded.append({"path": rel, "reason": "symlink_not_followed"})
                continue
            files.append(p)
    return (sorted(files, key=lambda p: p.relative_to(root).as_posix().casefold()),
            sorted(set(directories), key=lambda p: (len(p.relative_to(root).parts), p.as_posix().casefold())),
            excluded)


def chunk_bytes(raw: bytes, target: int) -> list[tuple[int, int, bytes]]:
    """Split only at newline boundaries where possible; exact contiguous byte coverage."""
    if not raw:
        return [(0, 0, b"")]
    chunks: list[tuple[int, int, bytes]] = []
    start = 0
    pos = 0
    last_nl = -1
    while pos < len(raw):
        if raw[pos:pos+1] == b"\n":
            last_nl = pos + 1
        if pos + 1 - start >= target:
            end = last_nl if last_nl > start else pos + 1
            chunks.append((start, end, raw[start:end]))
            start = end
            pos = end
            last_nl = -1
            continue
        pos += 1
    if start < len(raw):
        chunks.append((start, len(raw), raw[start:]))
    return chunks


def line_number(raw: bytes, offset: int) -> int:
    return raw.count(b"\n", 0, max(0, min(offset, len(raw)))) + 1


def parse_symbols(path: Path, text: str, file_id: str) -> list[dict[str, Any]]:
    ext = path.suffix.lower()
    matches: list[tuple[int, int, str, str, str]] = []
    if ext == ".rs":
        for m in RUST_DECL.finditer(text):
            matches.append((m.start(), m.end(), m.group("kind"), m.group("name"), m.group("vis") or "private"))
        for m in RUST_IMPL.finditer(text):
            label = (m.group("trait") + " for " if m.group("trait") else "") + m.group("target")
            matches.append((m.start(), m.end(), "impl", label, "private"))
        for m in RUST_TEST_ATTR.finditer(text):
            # Associate attribute with the next function declaration, not merely any later fn.
            fn = re.search(r"\b(?:async\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)", text[m.end():m.end()+1200])
            if fn:
                st = m.end() + fn.start()
                matches.append((st, st + len(fn.group(0)), "test", fn.group(1), "test"))
    elif ext in {".py", ".pyi"}:
        for m in PY_DECL.finditer(text):
            is_class = m.group(0).lstrip().startswith("class")
            kind = "class" if is_class else ("test" if m.group(1).startswith("test_") else "function")
            matches.append((m.start(), m.end(), kind, m.group(1), "module"))
    elif ext in {".js", ".jsx", ".ts", ".tsx", ".mjs", ".cjs"}:
        for m in JS_DECL.finditer(text):
            matches.append((m.start(), m.end(), "declaration", m.group(1), "module"))
    elif ext in GENERIC_DECLS:
        for m in GENERIC_DECLS[ext].finditer(text):
            matches.append((m.start(), m.end(), "declaration", m.group(1), "module"))
    out = []
    seen = set()
    for start, end, kind, name, visibility in sorted(matches):
        key = (start, kind, name)
        if key in seen:
            continue
        seen.add(key)
        symbol_id = sid("symbol", f"{file_id}|{kind}|{name}|{start}")
        out.append({"id": symbol_id, "kind": kind, "name": name,
                    "qualified_name": f"{path.with_suffix('').as_posix().replace('/', '::')}::{name}",
                    "file_id": file_id, "parent_id": file_id,
                    "visibility": visibility,
                    "span": {"start_byte": len(text[:start].encode('utf-8', 'surrogatepass')),
                             "end_byte": len(text[:end].encode('utf-8', 'surrogatepass')),
                             "start_line": text.count("\n", 0, start) + 1,
                             "end_line": text.count("\n", 0, end) + 1},
                    "extraction": "regex_static", "resolution": "declaration_only"})
    return out


def read_text(raw: bytes) -> tuple[str | None, str]:
    if b"\x00" in raw[:8192]:
        return None, "binary_nul"
    try:
        return raw.decode("utf-8"), "utf-8"
    except UnicodeDecodeError:
        return None, "non_utf8_binary_or_text"


class Exporter:
    def __init__(self, root: Path, output: Path, chunk_kib: int = 64,
                 include_hidden: bool = True, follow_symlinks: bool = False,
                 max_file_mb: float = 0.0, evidence_jsonl: Path | None = None):
        self.root = root.resolve()
        self.output = output.resolve()
        self.chunk_size = max(4096, chunk_kib * 1024)
        self.include_hidden = include_hidden
        self.follow_symlinks = follow_symlinks
        self.max_file_bytes = int(max_file_mb * 1024 * 1024) if max_file_mb > 0 else 0
        self.evidence_input = evidence_jsonl
        self.snapshot = "sha256:PENDING"
        self.stats = Counter()
        self.node_ids: set[str] = set()
        self.edge_ids: set[str] = set()
        self.adj_out: dict[str, list[str]] = defaultdict(list)
        self.adj_in: dict[str, list[str]] = defaultdict(list)
        self.aliases: dict[str, list[str]] = defaultdict(list)
        self.lexical: dict[str, set[str]] = defaultdict(set)
        self.nodes: list[dict[str, Any]] = []
        self.edges: list[dict[str, Any]] = []
        self.sources: list[dict[str, Any]] = []
        self.evidence: list[dict[str, Any]] = []
        self.views: list[dict[str, Any]] = []
        self.excluded: list[dict[str, Any]] = []
        self.file_data: dict[str, dict[str, Any]] = {}
        self.cargo_members: list[str] = []
        self.crate_nodes: dict[str, str] = {}
        self.symbols_by_name: dict[str, list[str]] = defaultdict(list)
        self.tests: list[dict[str, Any]] = []

    def add_node(self, node_id: str, data: dict[str, Any]) -> None:
        if node_id in self.node_ids:
            return
        self.node_ids.add(node_id)
        self.nodes.append(envelope(self.snapshot, "node", node_id, data))
        name = str(data.get("name") or data.get("path") or "")
        if name:
            self.aliases[name.casefold()].append(node_id)
            for token in re.findall(r"[A-Za-z0-9_]{2,}", name.casefold()):
                self.lexical[token].add(node_id)

    def add_edge(self, src: str, relation: str, dst: str, evidence_id: str | None = None,
                 provenance: str = "EXTRACTED", method: str = "static_scan", domain: str = "structure") -> None:
        if not src or not dst:
            return
        edge_id = sid("edge", f"{src}|{relation}|{dst}|{method}")
        if edge_id in self.edge_ids:
            return
        self.edge_ids.add(edge_id)
        d = {"src": src, "relation": relation, "dst": dst, "domain": domain,
             "provenance": {"class": provenance, "method": method,
                            "resolution": "resolved" if src in self.node_ids and dst in self.node_ids else "unresolved"},
             "evidence_ids": [evidence_id] if evidence_id else []}
        self.edges.append(envelope(self.snapshot, "edge", edge_id, d))
        self.adj_out[src].append(edge_id)
        self.adj_in[dst].append(edge_id)

    def add_evidence(self, evidence_id: str, kind: str, data: dict[str, Any]) -> None:
        self.evidence.append(envelope(self.snapshot, "evidence", evidence_id, {"kind": kind, **data}))

    def run(self) -> dict[str, Any]:
        if not self.root.is_dir():
            raise ValueError(f"Repository root is not a directory: {self.root}")
        if self.output == self.root or self.root in self.output.parents:
            # Output inside root is permitted only if it is outside the traversal target via pruning.
            pass
        started = time.monotonic()
        files, dirs, excluded = walk(self.root, self.follow_symlinks, self.include_hidden)
        self.excluded.extend(excluded)
        self.stats["files_discovered"] = len(files)
        self._repository_nodes()
        self._directory_nodes(dirs)
        for path in files:
            if self.output == path or self.output in path.parents:
                self.excluded.append({"path": path.relative_to(self.root).as_posix(), "reason": "export_output_excluded"})
                continue
            self._process_file(path)
        self._cargo_relationships()
        self._resolve_static_references()
        self._build_views()
        self._ingest_external_evidence()
        self._finalize_snapshot()
        self._write_partitions()
        elapsed = round(time.monotonic() - started, 3)
        self.stats["nodes"] = len(self.nodes)
        self.stats["edges"] = len(self.edges)
        self.stats["source_records"] = len(self.sources)
        self.stats["evidence_records"] = len(self.evidence)
        self.stats["views"] = len(self.views)
        self.stats["elapsed_seconds"] = elapsed
        return {"snapshot_id": self.snapshot, "statistics": dict(self.stats), "output": str(self.output)}

    def _finalize_snapshot(self) -> None:
        # Content-addressed snapshot ID: same relative paths and original file hashes => same ID.
        rows = sorted((v["path"], v["sha"]) for v in self.file_data.values())
        payload = json.dumps({"root_name": self.root.name, "files": rows,
                              "excluded": sorted((x.get("path"), x.get("reason")) for x in self.excluded)},
                             separators=(",", ":"), sort_keys=True).encode("utf-8")
        self.snapshot = "sha256:" + sha(payload)
        for collection in (self.nodes, self.edges, self.sources, self.evidence, self.views):
            for record in collection:
                record["snapshot_id"] = self.snapshot

    def _repository_nodes(self) -> None:
        rid = "repository:" + sid("id", str(self.root), 16).split(":", 1)[1]
        self.repo_id = rid
        self.add_node(rid, {"kind": "repository", "name": self.root.name,
                            "path": ".", "root_path": str(self.root), "language_scope": "multi_language"})
        self.add_evidence("ev:scan:manifest", "repository_scan", {
            "method": "filesystem_walk", "static_only": True,
            "exclusions_policy": sorted(EXCLUDED_DIRS), "build_directory_policy": "preserve_generic_build_directories"})

    def _directory_nodes(self, dirs: list[Path]) -> None:
        for p in dirs:
            try:
                rel = p.relative_to(self.root).as_posix()
            except ValueError:
                continue
            if rel == ".":
                continue
            did = "dir:" + rel
            parent = p.parent.relative_to(self.root).as_posix()
            parent_id = self.repo_id if parent == "." else "dir:" + parent
            self.add_node(did, {"kind": "directory", "name": p.name, "path": rel})
            self.add_edge(parent_id, "contains", did, method="filesystem_walk")

    def _process_file(self, path: Path) -> None:
        rel = path.relative_to(self.root).as_posix()
        try:
            st = path.stat()
        except OSError as e:
            self._file_error(rel, "stat_error", str(e)); return
        if self.max_file_bytes and st.st_size > self.max_file_bytes:
            self.excluded.append({"path": rel, "reason": "max_file_size_exceeded", "size_bytes": st.st_size})
            self.stats["files_skipped_size"] += 1
            fid = "file:" + rel
            self.add_node(fid, {"kind": "file", "name": path.name, "path": rel,
                "language": lang(path), "category": category(path), "size_bytes": st.st_size,
                "content_available": False, "extraction_status": "SKIPPED_SIZE_LIMIT"})
            parent_id = self.repo_id if path.parent == self.root else "dir:" + path.parent.relative_to(self.root).as_posix()
            self.add_edge(parent_id, "contains", fid, method="filesystem_walk")
            self.add_evidence(sid("ev:skip", rel), "extraction_skip", {"file_id": fid, "path": rel, "reason": "max_file_size_exceeded", "size_bytes": st.st_size})
            return
        reason = sensitive(path)
        if reason:
            self.excluded.append({"path": rel, "reason": reason, "content_embedded": False})
            self.stats["files_sensitive_excluded"] += 1
            fid = "file:" + rel
            self.add_node(fid, {"kind": "file", "name": path.name, "path": rel, "category": "sensitive_excluded", "content_available": False})
            self.add_edge("dir:" + path.parent.relative_to(self.root).as_posix() if path.parent != self.root else self.repo_id,
                          "contains", fid, method="filesystem_walk")
            self.add_evidence(sid("ev:sensitive", rel), "sensitive_file_exclusion", {"file_id": fid, "path": rel, "reason": reason})
            return
        try:
            raw = path.read_bytes()
        except OSError as e:
            self._file_error(rel, "read_error", str(e)); return
        self.stats["bytes_scanned"] += len(raw)
        fid = "file:" + rel
        language = lang(path)
        cat = category(path)
        text, encoding = read_text(raw)
        content_bytes = raw
        redactions: list[dict[str, Any]] = []
        if text is not None:
            safe_text, redactions = redact(text)
            content_bytes = safe_text.encode("utf-8", "surrogatepass")
            if redactions:
                self.stats["secret_redactions"] += len(redactions)
        else:
            safe_text = None
        file_hash = sha(raw)
        exported_hash = sha(content_bytes)
        chunks = chunk_bytes(content_bytes, self.chunk_size)
        chunk_ids = []
        file_node = {"kind": "file", "name": path.name, "path": rel,
                     "language": language, "category": cat, "size_bytes": len(raw),
                     "line_count": raw.count(b"\n") + (1 if raw and not raw.endswith(b"\n") else 0),
                     "sha256_original": file_hash, "sha256_exported": exported_hash,
                     "encoding": encoding, "content_available": text is not None,
                     "redacted": bool(redactions), "reconstruction_exact": text is not None and not redactions,
                     "modified_ns": st.st_mtime_ns}
        self.add_node(fid, file_node)
        parent_id = self.repo_id if path.parent == self.root else "dir:" + path.parent.relative_to(self.root).as_posix()
        self.add_edge(parent_id, "contains", fid, method="filesystem_walk")
        self.file_data[fid] = {"path": rel, "text": safe_text, "language": language,
                               "category": cat, "sha": file_hash, "redactions": redactions}
        if text is not None:
            for i, (a, b, chunk) in enumerate(chunks):
                cid = sid("source", f"{fid}|{i}|{a}|{b}")
                chunk_ids.append(cid)
                try:
                    content = chunk.decode("utf-8", "surrogateescape")
                    representation = "utf8_text"
                    data = {"content": content}
                except Exception:
                    representation = "base64"
                    data = {"content_base64": base64.b64encode(chunk).decode("ascii")}
                self.sources.append(envelope(self.snapshot, "source_chunk", cid, {
                    "file_id": fid, "path": rel, "chunk_index": i, "chunk_count": len(chunks),
                    "byte_start": a, "byte_end": b,
                    "line_start": line_number(content_bytes, a),
                    "line_end": line_number(content_bytes, b),
                    "representation": representation, "content_sha256": sha(chunk),
                    "boundary": "newline_or_size_boundary", **data}))
            self.sources.append(envelope(self.snapshot, "source_file", sid("sourcefile", fid), {
                "file_id": fid, "path": rel, "language": language, "encoding": encoding,
                "original_sha256": file_hash, "exported_content_sha256": exported_hash,
                "original_byte_length": len(raw), "exported_byte_length": len(content_bytes),
                "line_count": file_node["line_count"], "chunk_ids": chunk_ids,
                "chunk_count": len(chunk_ids), "redactions": redactions,
                "reconstruction_exact": not bool(redactions),
                "reconstruction_note": "Original bytes reconstructable only when reconstruction_exact=true; redacted files intentionally cannot reconstruct original secrets." if redactions else "Concatenate chunk content in chunk_index order and encode UTF-8 with surrogateescape."}))
            self.stats["source_files_embedded"] += 1
        else:
            self.add_evidence(sid("ev:binary", rel), "non_text_file", {"file_id": fid, "path": rel,
                "size_bytes": len(raw), "sha256": file_hash, "reason": encoding})
            self.stats["non_text_files"] += 1
        if redactions:
            self.add_evidence(sid("ev:redaction", rel), "secret_redaction", {"file_id": fid, "path": rel, "redactions": redactions,
                "original_sha256": file_hash, "exported_sha256": exported_hash})
        self._file_static_analysis(path, fid, safe_text)
        self.stats["files_processed"] += 1

    def _file_static_analysis(self, path: Path, fid: str, text: str | None) -> None:
        if text is None:
            return
        symbols = parse_symbols(path.relative_to(self.root), text, fid)
        for sym in symbols:
            self.add_node(sym["id"], {"kind": sym["kind"], "name": sym["name"],
                "qualified_name": sym["qualified_name"], "file_id": fid, "parent_id": fid,
                "visibility": sym["visibility"].strip(), "span": sym["span"],
                "extraction": sym["extraction"], "resolution": sym["resolution"]})
            self.add_edge(fid, "declares", sym["id"], method="regex_static", domain="code")
            self.symbols_by_name[sym["name"].casefold()].append(sym["id"])
            if sym["kind"] == "test":
                self.tests.append({"node_id": sym["id"], "file_id": fid, "name": sym["name"], "path": self.file_data[fid]["path"], "status": "DISCOVERED_NOT_RUN"})
        if path.suffix.lower() == ".rs":
            for use in RUST_USE.findall(text):
                self.add_evidence(sid("ev:use", f"{fid}|{use}"), "rust_import_observation", {"file_id": fid, "path": self.file_data[fid]["path"], "use_path": use.strip(), "provenance": "EXTRACTED"})
            for mod in RUST_MOD.findall(text):
                self.add_evidence(sid("ev:mod", f"{fid}|{mod}"), "rust_module_declaration", {"file_id": fid, "module": mod, "provenance": "EXTRACTED"})
        quality = []
        for label, pat in QUALITY.items():
            for m in pat.finditer(text):
                quality.append({"kind": label, "line": text.count("\n", 0, m.start()) + 1, "snippet": text[max(0,m.start()-60):min(len(text),m.end()+100)].replace("\n", " ")[:240]})
        if quality:
            self.add_evidence(sid("ev:quality", fid), "static_quality_observation", {"file_id": fid, "path": self.file_data[fid]["path"], "findings": quality})
        signal_hits = []
        for label, pat in SIGNALS.items():
            lines = [i for i, line in enumerate(text.splitlines(), 1) if pat.search(line)]
            if lines:
                signal_hits.append({"signal": label, "lines": lines[:200], "line_count": len(lines)})
        if signal_hits:
            self.add_evidence(sid("ev:signals", fid), "architectural_signal_observation", {"file_id": fid, "path": self.file_data[fid]["path"], "signals": signal_hits})
        if path.name == "Cargo.toml":
            self._cargo_manifest(path, fid, text)
        if path.name in {"Cargo.toml", "Cargo.lock"}:
            self.stats["cargo_files"] += 1
        if self.file_data[fid]["category"] == "documentation":
            headings = [{"line": i, "heading": m.group(1).strip()} for i, line in enumerate(text.splitlines(), 1) if (m := re.match(r"^#{1,6}\s+(.+)", line))]
            if headings:
                self.add_evidence(sid("ev:headings", fid), "documentation_heading_index", {"file_id": fid, "path": self.file_data[fid]["path"], "headings": headings[:500]})

    def _cargo_manifest(self, path: Path, fid: str, text: str) -> None:
        try:
            doc = tomllib.loads(text)
        except Exception as e:
            self.add_evidence(sid("ev:cargo_parse", fid), "cargo_manifest_parse_error", {"file_id": fid, "error": str(e)})
            return
        rel = path.relative_to(self.root).as_posix()
        package = doc.get("package", {})
        workspace = doc.get("workspace", {})
        if package:
            name = package.get("name", path.parent.name)
            crate_id = "crate:" + sid("id", rel + "|" + str(name), 16).split(":",1)[1]
            self.crate_nodes[name] = crate_id
            self.add_node(crate_id, {"kind": "crate", "name": name, "manifest": fid,
                "path": path.parent.relative_to(self.root).as_posix(), "version": package.get("version"),
                "edition": package.get("edition"), "publish": package.get("publish"),
                "features": doc.get("features", {}), "targets": self._cargo_targets(doc)})
            self.add_edge(fid, "configures", crate_id, method="cargo_manifest_parse", domain="build")
            self.add_edge("dir:" + path.parent.relative_to(self.root).as_posix() if path.parent != self.root else self.repo_id,
                          "contains", crate_id, method="cargo_manifest_parse")
            deps = {}
            for section in ("dependencies", "dev-dependencies", "build-dependencies"):
                for dep, spec in doc.get(section, {}).items():
                    if isinstance(spec, str):
                        deps[dep] = {"version": spec, "kind": section}
                    elif isinstance(spec, dict):
                        deps[dep] = {"version": spec.get("version"), "path": spec.get("path"), "package": spec.get("package"), "kind": section, "features": spec.get("features", [])}
            self.add_evidence(sid("ev:cargo", fid), "cargo_package_manifest", {"crate_id": crate_id, "manifest": rel,
                "dependencies": deps, "features": doc.get("features", {}), "workspace_members_declared": workspace.get("members", [])})
        if workspace:
            self.cargo_members.extend(workspace.get("members", []))
            self.add_evidence(sid("ev:workspace", fid), "cargo_workspace_manifest", {"manifest": rel,
                "members": workspace.get("members", []), "exclude": workspace.get("exclude", []),
                "resolver": workspace.get("resolver"), "workspace_dependencies": list(workspace.get("dependencies", {}).keys())})

    @staticmethod
    def _cargo_targets(doc: dict[str, Any]) -> list[dict[str, Any]]:
        targets = []
        for key in ("lib", "bin", "example", "test", "bench"):
            value = doc.get(key)
            if isinstance(value, dict):
                targets.append({"kind": key, "name": value.get("name"), "path": value.get("path"), "required_features": value.get("required-features", [])})
            elif isinstance(value, list):
                for item in value:
                    targets.append({"kind": key, "name": item.get("name"), "path": item.get("path"), "required_features": item.get("required-features", [])})
        return targets

    def _cargo_relationships(self) -> None:
        for ev in self.evidence:
            d = ev["data"]
            if d.get("kind") != "cargo_package_manifest":
                continue
            src = d["crate_id"]
            for dep_name, spec in d.get("dependencies", {}).items():
                dst = self.crate_nodes.get(spec.get("package") or dep_name)
                if dst:
                    self.add_edge(src, "depends_on", dst, ev["id"], "EXTRACTED", "cargo_manifest_parse", "dependency")
                else:
                    ext_id = "dependency:" + sid("id", dep_name + "|" + str(spec.get("version")), 16).split(":",1)[1]
                    self.add_node(ext_id, {"kind": "dependency", "name": dep_name, "version_requirement": spec.get("version"), "path_dependency": spec.get("path")})
                    self.add_edge(src, "depends_on", ext_id, ev["id"], "EXTRACTED", "cargo_manifest_parse", "dependency")

    def _resolve_static_references(self) -> None:
        # Conservative lexical reference candidates. No call graph is claimed from regex alone.
        symbol_names = set(self.symbols_by_name)
        for fid, info in self.file_data.items():
            text = info.get("text")
            if not text or info["language"] not in {"rust", "python", "javascript", "typescript", "go", "java", "php"}:
                continue
            identifiers = {token.casefold() for token in re.findall(r"[A-Za-z_$][A-Za-z0-9_$]{2,}", text)}
            for name in identifiers.intersection(symbol_names):
                ids = self.symbols_by_name[name]
                if len(ids) != 1 or ids[0] == fid:
                    continue
                self.add_evidence(sid("ev:ref", f"{fid}|{ids[0]}"), "lexical_symbol_reference_candidate", {
                    "source_file_id": fid, "candidate_symbol_id": ids[0], "symbol_name": name,
                    "provenance": "INFERRED", "resolution": "candidate_only",
                    "warning": "Lexical mention is not proof of a call, import, or runtime invocation."})
                self.stats["reference_candidates"] += 1
                if info["category"] == "test_or_fixture":
                    self.add_edge(fid, "may_reference", ids[0], provenance="INFERRED", method="lexical_test_reference_candidate", domain="verification")
                if self.stats["reference_candidates"] > 100000:
                    return

    def _build_views(self) -> None:
        # Repository inventory view
        self.views.append(envelope(self.snapshot, "view", "view:repository_overview", {
            "kind": "repository_overview", "name": self.root.name,
            "statistics": {"files_discovered": self.stats["files_discovered"],
                           "files_processed": self.stats["files_processed"],
                           "source_files_embedded": self.stats["source_files_embedded"],
                           "bytes_scanned": self.stats["bytes_scanned"]},
            "static_analysis_only": True}))
        # Capabilities are observations, not verified product claims.
        capability_patterns = {
            "dynamic_runtime_loading": "dynamic_loading", "compile_time_coupling": "compile_time_inclusion",
            "registry_and_dispatch": "registry_dispatch", "authentication_and_authorization": "authentication_authorization",
            "tenant_isolation": "tenant_isolation", "database_persistence": "database_persistence",
            "observability": "observability", "activation_and_lifecycle": "activation_lifecycle",
        }
        evidence_by_signal = defaultdict(list)
        for ev in self.evidence:
            if ev["data"].get("kind") == "architectural_signal_observation":
                for sigrec in ev["data"].get("signals", []):
                    evidence_by_signal[sigrec["signal"]].append(ev["id"])
        for cap, sig in capability_patterns.items():
            evid = evidence_by_signal.get(sig, [])
            self.views.append(envelope(self.snapshot, "view", "view:capability:" + cap, {
                "kind": "capability_observation", "capability": cap,
                "status": "STATIC_EVIDENCE_FOUND" if evid else "NOT_FOUND_BY_STATIC_SCAN",
                "evidence_ids": evid,
                "interpretation": "Presence of matching source signals is not proof of complete implementation or runtime integration."}))
        # Quality findings aggregated from evidence.
        for ev in self.evidence:
            if ev["data"].get("kind") == "static_quality_observation":
                for item in ev["data"].get("findings", []):
                    self.views.append(envelope(self.snapshot, "view", sid("view:quality", ev["id"] + "|" + str(item["line"]) + "|" + item["kind"]), {
                        "kind": "quality_observation", "file_id": ev["data"]["file_id"], **item,
                        "severity": "REVIEW_REQUIRED", "not_automatically_a_defect": True}))
        # Test inventory view, explicitly not run.
        for test in self.tests:
            self.views.append(envelope(self.snapshot, "view", sid("view:test", test["node_id"]), {
                "kind": "test_inventory", **test,
                "verification_status": "NOT_RUN_BY_EXPORTER"}))
        # Known unresolved questions for no-rebuild and runtime integration.
        self.views.append(envelope(self.snapshot, "view", "view:no_rebuild_assessment", {
            "kind": "no_rebuild_assessment", "status": "UNVERIFIED",
            "required_evidence": ["compiler/rustc/linker invocation trace", "unchanged executable or container digest",
                                  "changed runtime artifact digest", "successful activation", "rollback test"],
            "reason": "Static repository scanning cannot prove absence of compilation or linker activity during an update."}))

    def _ingest_external_evidence(self) -> None:
        if not self.evidence_input:
            return
        if not self.evidence_input.is_file():
            self.add_evidence("ev:external_input_missing", "external_evidence_input_error", {"path": str(self.evidence_input), "reason": "not_found"})
            return
        count = 0
        with self.evidence_input.open("r", encoding="utf-8") as f:
            for lineno, line in enumerate(f, 1):
                if not line.strip():
                    continue
                try:
                    obj = json.loads(line)
                    # Preserve supplied evidence as imported/untrusted; never promote it automatically.
                    eid = sid("ev:imported", f"{self.evidence_input}|{lineno}|{line}")
                    self.add_evidence(eid, "imported_external_evidence", {"source_path": str(self.evidence_input),
                        "source_line": lineno, "trust": "UNVERIFIED_INPUT", "payload": obj})
                    count += 1
                except json.JSONDecodeError as e:
                    self.add_evidence(sid("ev:import_error", str(lineno)), "external_evidence_parse_error", {"line": lineno, "error": str(e)})
        self.stats["external_evidence_imported"] = count

    def _file_error(self, rel: str, kind: str, message: str) -> None:
        self.excluded.append({"path": rel, "reason": kind, "error": message})
        self.add_evidence(sid("ev:file_error", rel), "file_extraction_error", {"path": rel, "error_kind": kind, "message": message})
        self.stats["files_error"] += 1

    def _write_partitions(self) -> None:
        self.output.mkdir(parents=True, exist_ok=True)
        # Stage all six files in a temporary sibling directory, then atomically replace each.
        staging = Path(tempfile.mkdtemp(prefix=".kelson-rip-stage-", dir=str(self.output.parent)))
        try:
            records = {
                "01_NODES.jsonl": self.nodes,
                "02_EDGES.jsonl": self.edges,
                "03_SOURCES.jsonl": self.sources,
                "04_EVIDENCE.jsonl": self.evidence,
                "05_VIEWS.jsonl": self.views,
            }
            locators: dict[str, dict[str, Any]] = {name: {} for name in records}
            for name, items in records.items():
                p = staging / name
                with p.open("wb") as f:
                    for rec in items:
                        offset = f.tell()
                        blob = jline(rec)
                        f.write(blob)
                        locators[name][rec["id"]] = {"byte_offset": offset, "byte_length": len(blob)}
            # Index is written last; it describes exact byte offsets in the other partitions.
            index_path = staging / "00_INDEX.jsonl"
            with index_path.open("wb") as f:
                manifest = {
                    "format": FORMAT, "format_version": VERSION, "schema_version": "1.0.0",
                    "created_at": now(), "root_name": self.root.name, "root_path": str(self.root),
                    "snapshot_id": self.snapshot, "git": git_info(self.root),
                    "statistics": dict(self.stats), "partition_files": list(PARTITIONS),
                    "record_counts": {k: len(v) for k, v in records.items()},
                    "excluded_or_unreadable": self.excluded,
                    "analysis_boundary": "STATIC_ONLY; no repository code or tests executed",
                    "source_integrity": "Original hashes are recorded. Exact reconstruction is available only for unredacted UTF-8 text files.",
                    "build_directory_policy": "Generic build/ directories are included; known generated caches such as target/ are excluded.",
                }
                self._write_index_record(f, "manifest", "index:manifest", manifest)
                schemas = {
                    "node": ["kind", "name/path", "snapshot_id"],
                    "edge": ["src", "relation", "dst", "domain", "provenance", "evidence_ids"],
                    "source_file": ["file_id", "path", "original_sha256", "chunk_ids", "reconstruction_exact"],
                    "source_chunk": ["file_id", "chunk_index", "byte_start", "byte_end", "content"],
                    "evidence": ["kind", "provenance when applicable"],
                    "view": ["kind", "evidence_ids when applicable"],
                }
                self._write_index_record(f, "schema_registry", "index:schemas", {"schemas": schemas, "relations_version": "1.0"})
                for partition, mapping in locators.items():
                    # Bounded index records: one record per 500 locators.
                    pairs = sorted(mapping.items())
                    for page, start in enumerate(range(0, len(pairs), 500)):
                        batch = pairs[start:start+500]
                        self._write_index_record(f, "record_locator", sid("locator", partition + str(page)), {
                            "partition": partition, "page": page,
                            "records": [{"id": rid, **loc} for rid, loc in batch]})
                for node_id in sorted(set(self.adj_out) | set(self.adj_in)):
                    out = sorted(self.adj_out.get(node_id, [])); inc = sorted(self.adj_in.get(node_id, []))
                    pages = max(1, (max(len(out), len(inc)) + 499) // 500)
                    for page in range(pages):
                        self._write_index_record(f, "adjacency_page", sid("adj", node_id + str(page)), {
                            "node_id": node_id, "page": page, "page_count": pages,
                            "outgoing_edge_ids": out[page*500:(page+1)*500],
                            "incoming_edge_ids": inc[page*500:(page+1)*500],
                            "outgoing_count": len(out), "incoming_count": len(inc)})
                for alias, ids in sorted(self.aliases.items()):
                    self._write_index_record(f, "alias", sid("alias", alias), {"alias": alias, "node_ids": sorted(set(ids))})
                for token, ids in sorted(self.lexical.items()):
                    values = sorted(ids)
                    for page, start in enumerate(range(0, len(values), 500)):
                        self._write_index_record(f, "lexical_posting", sid("lex", token + str(page)), {
                            "token": token, "page": page, "node_ids": values[start:start+500], "total_nodes": len(values)})
                self._write_index_record(f, "exclusions", "index:exclusions", {"items": self.excluded})
            # Replace exact six output paths. Remove stale non-partition files only from the output dir? No.
            for name in PARTITIONS:
                os.replace(staging / name, self.output / name)
        finally:
            shutil.rmtree(staging, ignore_errors=True)

    def _write_index_record(self, f, kind: str, rid: str, data: dict[str, Any]) -> None:
        f.write(jline(envelope(self.snapshot, kind, rid, data)))


def read_jsonl(path: Path) -> Iterator[dict[str, Any]]:
    with path.open("r", encoding="utf-8") as f:
        for n, line in enumerate(f, 1):
            if not line.strip():
                continue
            try:
                yield json.loads(line)
            except json.JSONDecodeError as e:
                raise ValueError(f"Invalid JSONL at {path.name}:{n}: {e}") from e


def validate_package(directory: Path) -> dict[str, Any]:
    missing = [n for n in PARTITIONS if not (directory / n).is_file()]
    if missing:
        raise FileNotFoundError("Missing partition(s): " + ", ".join(missing))
    snapshots = set()
    counts = Counter()
    ids = defaultdict(set)
    errors = []
    for name in PARTITIONS:
        for rec in read_jsonl(directory / name):
            counts[name] += 1
            snapshots.add(rec.get("snapshot_id"))
            if not all(k in rec for k in ("v", "graph_id", "snapshot_id", "record_type", "id", "data")):
                errors.append(f"{name}: record missing envelope fields")
            rid = rec.get("id")
            if rid in ids[name]:
                errors.append(f"{name}: duplicate record id {rid}")
            ids[name].add(rid)
    if len(snapshots) > 1:
        errors.append("Partitions contain multiple snapshot IDs")
    # Validate source chunk continuity for every source_file manifest.
    chunks_by_file = defaultdict(list)
    manifests = []
    for rec in read_jsonl(directory / "03_SOURCES.jsonl"):
        if rec["record_type"] == "source_chunk":
            chunks_by_file[rec["data"]["file_id"]].append(rec["data"])
        elif rec["record_type"] == "source_file":
            manifests.append(rec["data"])
    for m in manifests:
        chunks = sorted(chunks_by_file.get(m["file_id"], []), key=lambda x: x["chunk_index"])
        if len(chunks) != m["chunk_count"]:
            errors.append(f"{m['path']}: chunk count mismatch")
        if chunks:
            cursor = 0
            for c in chunks:
                if c["byte_start"] != cursor:
                    errors.append(f"{m['path']}: non-contiguous source chunks at {cursor}")
                    break
                cursor = c["byte_end"]
            if cursor != m["exported_byte_length"]:
                errors.append(f"{m['path']}: chunk coverage does not match exported byte length")
    return {"valid": not errors, "snapshot_ids": sorted(str(x) for x in snapshots),
            "record_counts": dict(counts), "errors": errors}


def search_package(directory: Path, query: str, limit: int = 20) -> list[dict[str, Any]]:
    terms = [t.casefold() for t in re.findall(r"[A-Za-z0-9_]+", query) if len(t) > 1]
    scores: Counter[str] = Counter()
    for rec in read_jsonl(directory / "00_INDEX.jsonl"):
        if rec["record_type"] == "lexical_posting" and rec["data"]["token"] in terms:
            scores.update({nid: 1 for nid in rec["data"]["node_ids"]})
        elif rec["record_type"] == "alias" and rec["data"]["alias"] in terms:
            scores.update({nid: 5 for nid in rec["data"]["node_ids"]})
    node_map = {}
    for rec in read_jsonl(directory / "01_NODES.jsonl"):
        if rec["id"] in scores:
            node_map[rec["id"]] = rec["data"]
    return [{"id": nid, "score": score, **node_map.get(nid, {})}
            for nid, score in scores.most_common(limit)]


def load_graph(directory: Path) -> dict[str, Any]:
    nodes = {r["id"]: r for r in read_jsonl(directory / "01_NODES.jsonl")}
    edges = {r["id"]: r for r in read_jsonl(directory / "02_EDGES.jsonl")}
    evidence = {r["id"]: r for r in read_jsonl(directory / "04_EVIDENCE.jsonl")}
    sources = list(read_jsonl(directory / "03_SOURCES.jsonl"))
    views = list(read_jsonl(directory / "05_VIEWS.jsonl"))
    outgoing: dict[str, list[str]] = defaultdict(list)
    incoming: dict[str, list[str]] = defaultdict(list)
    for eid, rec in edges.items():
        outgoing[rec["data"]["src"]].append(eid)
        incoming[rec["data"]["dst"]].append(eid)
    return {"nodes": nodes, "edges": edges, "evidence": evidence, "sources": sources,
            "views": views, "outgoing": outgoing, "incoming": incoming}


def resolve_node_id(graph: dict[str, Any], query: str) -> str | None:
    if query in graph["nodes"]:
        return query
    q = query.casefold()
    exact = [nid for nid, r in graph["nodes"].items()
             if str(r["data"].get("name", "")).casefold() == q
             or str(r["data"].get("qualified_name", "")).casefold() == q
             or str(r["data"].get("path", "")).casefold() == q]
    if len(exact) == 1:
        return exact[0]
    if exact:
        # Prefer semantic entities over same-named physical directories.
        priority = {"symbol": 0, "crate": 1, "package": 1, "capability": 2,
                    "file": 3, "directory": 4, "repository": 5}
        ranked = sorted(exact, key=lambda nid: priority.get(graph["nodes"][nid]["data"].get("kind"), 9))
        best = priority.get(graph["nodes"][ranked[0]]["data"].get("kind"), 9)
        preferred = [nid for nid in ranked if priority.get(graph["nodes"][nid]["data"].get("kind"), 9) == best]
        if len(preferred) == 1:
            return preferred[0]
        raise ValueError(f"Ambiguous node name; use an ID. Candidates: {preferred[:20]}")
    found = search_package_from_graph(graph, query, 10)
    if len(found) == 1:
        return found[0]["id"]
    return None


def search_package_from_graph(graph: dict[str, Any], query: str, limit: int) -> list[dict[str, Any]]:
    terms = {t.casefold() for t in re.findall(r"[A-Za-z0-9_]+", query) if len(t) > 1}
    scored = []
    for nid, rec in graph["nodes"].items():
        d = rec["data"]
        fields = " ".join(str(d.get(k, "")) for k in ("name", "qualified_name", "path", "kind", "category", "language")).casefold()
        node_terms = set(re.findall(r"[A-Za-z0-9_]+", fields))
        overlap = terms & node_terms
        if overlap:
            score = len(overlap) + (5 if query.casefold() in fields else 0)
            scored.append((score, nid, d))
    scored.sort(key=lambda x: (-x[0], x[1]))
    return [{"id": nid, "score": score, **data} for score, nid, data in scored[:limit]]


def graph_context(graph: dict[str, Any], seed_ids: list[str], depth: int = 2,
                  budget: int = 80, direction: str = "both", include_source: bool = True,
                  source_byte_budget: int = 262144) -> dict[str, Any]:
    selected: list[str] = []
    seen = set()
    frontier = list(seed_ids)
    selected_edges: set[str] = set()
    for _level in range(max(0, depth) + 1):
        next_frontier = []
        for nid in frontier:
            if nid in seen or nid not in graph["nodes"] or len(selected) >= budget:
                continue
            seen.add(nid); selected.append(nid)
            eids = []
            if direction in ("both", "outgoing", "forward"):
                eids.extend(graph["outgoing"].get(nid, []))
            if direction in ("both", "incoming", "reverse"):
                eids.extend(graph["incoming"].get(nid, []))
            for eid in eids:
                selected_edges.add(eid)
                edge = graph["edges"][eid]["data"]
                other = edge["dst"] if edge["src"] == nid else edge["src"]
                if other not in seen:
                    next_frontier.append(other)
        frontier = next_frontier
        if not frontier or len(selected) >= budget:
            break
    selected_set = set(selected)
    edge_records = [graph["edges"][eid] for eid in sorted(selected_edges)
                    if graph["edges"][eid]["data"]["src"] in selected_set
                    or graph["edges"][eid]["data"]["dst"] in selected_set]
    relevant_evidence_ids = {eid for e in edge_records for eid in e["data"].get("evidence_ids", [])}
    selected_files = set()
    for nid in selected:
        d = graph["nodes"][nid]["data"]
        if d.get("kind") == "file":
            selected_files.add(nid)
        if d.get("file_id"):
            selected_files.add(d["file_id"])
    evidence_records = []
    for eid, rec in graph["evidence"].items():
        d = rec["data"]
        if eid in relevant_evidence_ids or d.get("file_id") in selected_files or d.get("source_file_id") in selected_files:
            evidence_records.append(rec)
    source_records = []
    source_bytes_used = 0
    source_records_omitted = 0
    if include_source:
        for rec in graph["sources"]:
            d = rec["data"]
            if d.get("file_id") not in selected_files:
                continue
            if rec["record_type"] == "source_file":
                source_records.append(rec)
                continue
            payload = d.get("content")
            size = len(payload.encode("utf-8", "surrogatepass")) if isinstance(payload, str) else len(d.get("content_base64", ""))
            if source_bytes_used + size <= source_byte_budget:
                source_records.append(rec)
                source_bytes_used += size
            else:
                source_records_omitted += 1
    return {"seeds": seed_ids, "depth": depth, "budget": budget,
            "nodes": [graph["nodes"][nid] for nid in selected], "edges": edge_records,
            "evidence": evidence_records, "sources": source_records,
            "source_bytes_used": source_bytes_used, "source_byte_budget": source_byte_budget,
            "source_records_omitted": source_records_omitted,
            "truncated": bool(frontier) or len(selected) >= budget or source_records_omitted > 0,
            "epistemic_warning": "Static graph context is not proof of runtime execution or passing tests."}


def graph_path(graph: dict[str, Any], start: str, end: str, max_hops: int = 10,
               directed: bool = False) -> dict[str, Any]:
    s = resolve_node_id(graph, start); t = resolve_node_id(graph, end)
    if not s or not t:
        raise ValueError(f"Could not uniquely resolve endpoints: start={start!r}, end={end!r}")
    queue = [(s, [s], [])]
    visited = {s}
    while queue:
        current, path_nodes, path_edges = queue.pop(0)
        if current == t:
            return {"found": True, "nodes": [graph["nodes"][n] for n in path_nodes],
                    "edges": [graph["edges"][e] for e in path_edges]}
        if len(path_edges) >= max_hops:
            continue
        candidates = [(eid, graph["edges"][eid]["data"]["dst"]) for eid in graph["outgoing"].get(current, [])]
        if not directed:
            candidates += [(eid, graph["edges"][eid]["data"]["src"]) for eid in graph["incoming"].get(current, [])]
        for eid, nxt in candidates:
            if nxt not in visited:
                visited.add(nxt); queue.append((nxt, path_nodes + [nxt], path_edges + [eid]))
    return {"found": False, "start_id": s, "end_id": t, "max_hops": max_hops}


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Build a six-file KELSON AI Repository Intelligence Package.")
    sub = ap.add_subparsers(dest="command", required=True)
    scan = sub.add_parser("scan", help="Read-only scan and export exactly six JSONL partitions")
    scan.add_argument("--root", required=True, help="Repository root")
    scan.add_argument("--output", required=True, help="Output directory for six JSONL files")
    scan.add_argument("--chunk-kib", type=int, default=64, help="Target source chunk size (KiB); newline boundaries preferred")
    scan.add_argument("--max-file-mb", type=float, default=0, help="Skip files above this size; 0 means no per-file limit")
    scan.add_argument("--no-hidden", action="store_true", help="Skip hidden files (hidden directories are still traversed unless excluded)")
    scan.add_argument("--follow-symlinks", action="store_true", help="Follow symlinks; use cautiously")
    scan.add_argument("--evidence-jsonl", help="Optional JSONL execution evidence to import as UNVERIFIED_INPUT")
    val = sub.add_parser("validate", help="Validate all six partitions and source chunk coverage")
    val.add_argument("package", help="Output directory")
    srch = sub.add_parser("search", help="Lexical lookup over graph nodes")
    srch.add_argument("package", help="Output directory")
    srch.add_argument("query", help="Search terms")
    srch.add_argument("--limit", type=int, default=20)
    qry = sub.add_parser("query", help="Build a bounded AI context subgraph from a natural-language question")
    qry.add_argument("package"); qry.add_argument("question")
    qry.add_argument("--depth", type=int, default=2); qry.add_argument("--budget", type=int, default=80)
    qry.add_argument("--source-byte-budget", type=int, default=262144)
    qry.add_argument("--no-source", action="store_true")
    exp = sub.add_parser("explain", help="Explain a node with its neighborhood and source")
    exp.add_argument("package"); exp.add_argument("node")
    exp.add_argument("--depth", type=int, default=1); exp.add_argument("--budget", type=int, default=60)
    exp.add_argument("--source-byte-budget", type=int, default=262144)
    path_cmd = sub.add_parser("path", help="Find a graph path between two nodes")
    path_cmd.add_argument("package"); path_cmd.add_argument("start"); path_cmd.add_argument("end")
    path_cmd.add_argument("--max-hops", type=int, default=10); path_cmd.add_argument("--directed", action="store_true")
    impact = sub.add_parser("impact", help="Find reverse dependency neighborhood for a node")
    impact.add_argument("package"); impact.add_argument("node")
    impact.add_argument("--depth", type=int, default=3); impact.add_argument("--budget", type=int, default=100)
    tests = sub.add_parser("tests-for", help="Find tests and candidate references for a node")
    tests.add_argument("package"); tests.add_argument("node")
    args = ap.parse_args(argv)
    try:
        if args.command == "scan":
            root = Path(args.root).expanduser().resolve()
            output = Path(args.output).expanduser().resolve()
            exporter = Exporter(root, output, args.chunk_kib, not args.no_hidden,
                                args.follow_symlinks, args.max_file_mb,
                                Path(args.evidence_jsonl).resolve() if args.evidence_jsonl else None)
            result = exporter.run()
            print(json.dumps(result, indent=2))
            print("\nCreated exactly these six partitions:")
            for name in PARTITIONS:
                print(f"  {output / name}")
            print("\nStatic analysis only. Test execution, runtime integration and no-rebuild remain unverified.")
            return 0
        if args.command == "validate":
            result = validate_package(Path(args.package).resolve())
            print(json.dumps(result, indent=2))
            return 0 if result["valid"] else 2
        if args.command == "search":
            graph = load_graph(Path(args.package).resolve())
            results = search_package_from_graph(graph, args.query, max(1, args.limit))
            print(json.dumps(results, indent=2))
            return 0
        if args.command in {"query", "explain", "impact", "tests-for", "path"}:
            graph = load_graph(Path(args.package).resolve())
            if args.command == "query":
                seeds = search_package_from_graph(graph, args.question, 12)
                result = graph_context(graph, [x["id"] for x in seeds], args.depth, args.budget, "both", not args.no_source, args.source_byte_budget)
                result["question"] = args.question
                result["seed_candidates"] = seeds
            elif args.command == "explain":
                nid = resolve_node_id(graph, args.node)
                if not nid: raise ValueError(f"Node not found: {args.node}")
                result = graph_context(graph, [nid], args.depth, args.budget, "both", True, args.source_byte_budget)
            elif args.command == "impact":
                nid = resolve_node_id(graph, args.node)
                if not nid: raise ValueError(f"Node not found: {args.node}")
                result = graph_context(graph, [nid], args.depth, args.budget, "incoming", True, 262144)
                result["analysis"] = "Reverse graph neighborhood; potential impact only, not a proven change-impact result."
            elif args.command == "tests-for":
                nid = resolve_node_id(graph, args.node)
                if not nid: raise ValueError(f"Node not found: {args.node}")
                related = []
                for eid, edge in graph["edges"].items():
                    d = edge["data"]
                    if d["relation"] == "may_reference" and (d["dst"] == nid or d["src"] == nid):
                        related.append(edge)
                result = {"node": graph["nodes"][nid], "candidate_test_relationships": related,
                          "warning": "Lexical candidates only. These are not verified tests and were not executed."}
            else:
                result = graph_path(graph, args.start, args.end, args.max_hops, args.directed)
            print(json.dumps(result, indent=2))
            return 0
    except Exception as e:
        print(f"ERROR: {type(e).__name__}: {e}", file=sys.stderr)
        return 2
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
