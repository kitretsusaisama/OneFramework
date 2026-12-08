#!/usr/bin/env python3
"""Shared helpers for the KELSON documentation validation toolchain.

Standard library only. Every validator in ``tools/docs`` imports from here so
that frontmatter parsing, path handling, repository-root discovery and link
resolution behave identically across the whole toolchain.

Design rules (these are load-bearing, not style preferences):

1. **No third-party imports.** The repository already gates on Python 3.11+
   with ``tomllib`` and nothing else (see ``scripts/kf00_repo_audit.py``). A
   validator that needs ``pip install`` is a validator CI cannot run.
2. **Refuse, do not default.** A document with malformed frontmatter is a
   violation, never a document silently treated as having none. A link that
   cannot be resolved is a violation, never skipped.
3. **Deterministic output.** Every collection a generator emits is sorted, and
   every path is emitted with forward slashes so an artifact produced on
   Windows is byte-comparable with one produced on Linux.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterable, Iterator

# ---------------------------------------------------------------------------
# Repository layout
# ---------------------------------------------------------------------------

#: Directories never scanned for documentation. Each entry is either generated
#: output, version-control metadata, a dependency cache, or a vendored archive
#: that is not part of the authored documentation surface.
EXCLUDED_DIR_NAMES = frozenset(
    {
        "target",
        ".git",
        "node_modules",
        "__pycache__",
        ".pytest_cache",
        ".mypy_cache",
        ".ruff_cache",
        ".venv",
        "venv",
        ".claude",
    }
)

#: Top-level entries that are vendored snapshots or bulk exports rather than
#: authored documentation. Excluded by name at the repository root only.
EXCLUDED_ROOT_ENTRIES = frozenset(
    {
        "_KELSON-UNIFIED-FRAMEWORK-AUDIT-V4-FULL",
        "_KELSON-UNIFIED-FRAMEWORK-AUDIT-V4-FULL.zip",
        "02dec2026",
    }
)

#: File suffixes treated as documentation.
DOC_SUFFIXES = frozenset({".md", ".mdx"})

#: The canonical metadata document types (see docs/governance/documentation-standard.md).
DOCUMENT_TYPES = (
    "charter",
    "executive",
    "requirement",
    "architecture",
    "adr",
    "rfc",
    "hld",
    "lld",
    "specification",
    "subsystem",
    "kernel-layer",
    "api-spec",
    "database",
    "security",
    "test-plan",
    "test-report",
    "qualification-report",
    "implementation-report",
    "audit-report",
    "benchmark-report",
    "deployment",
    "runbook",
    "incident",
    "postmortem",
    "release-notes",
    "migration",
    "package-readme",
    "tutorial",
    "troubleshooting",
    "compatibility",
    "assurance-report",
    "governance",
    "index",
    "template",
)

#: Document lifecycle states.
DOC_STATUSES = (
    "DRAFT",
    "IN_REVIEW",
    "APPROVED",
    "PUBLISHED",
    "SUPERSEDED",
    "ARCHIVED",
)

#: Engineering maturity states. Deliberately a *separate* axis from
#: ``DOC_STATUSES``: a document may be PUBLISHED while the capability it
#: describes is only PROPOSED. Conflating the two is the defect this programme
#: exists to remove.
ENGINEERING_STATUSES = (
    "PROPOSED",
    "SOURCE_PRESENT",
    "IMPLEMENTED",
    "INTEGRATED",
    "TESTED",
    "QUALIFIED",
    "PRODUCTION_APPROVED",
    "DEPRECATED",
    "REMOVED",
    "NOT_RUN",
    "BLOCKED",
    "FAILED",
)

#: Classification values for document sensitivity.
CLASSIFICATIONS = ("public", "internal", "confidential", "restricted")

#: Values that must not survive into a PUBLISHED document.
UNRESOLVED_MARKERS = ("TBD", "TODO", "FIXME", "{{", "XXX")

#: Directories that hold documentation, relative to the repository root.
DOC_ROOTS = (
    "docs",
    "specs",
    "runbooks",
    "conformance",
    "platform",
    "crates",
    "framework",
    "tooling",
    "adapters",
    "database",
    "examples",
    "install",
    "trust",
)

# ---------------------------------------------------------------------------
# Repository root discovery
# ---------------------------------------------------------------------------


def repo_root(start: Path | None = None) -> Path:
    """Locate the repository root by walking up from ``start``.

    A directory qualifies as the root when it contains both ``Cargo.toml`` and
    a ``docs`` directory. This is deliberately not ``git rev-parse``: the audit
    must run in an extracted archive without Git metadata, which is exactly the
    environment the existing KF-00 preflight was written to tolerate.
    """
    here = (start or Path(__file__)).resolve()
    for candidate in [here, *here.parents]:
        if (candidate / "Cargo.toml").is_file() and (candidate / "docs").is_dir():
            return candidate
    raise SystemExit(
        "doclib: cannot locate the repository root from "
        f"{here} (no ancestor holds both Cargo.toml and docs/)"
    )


def rel_posix(path: Path, root: Path) -> str:
    """Return ``path`` relative to ``root`` using forward slashes."""
    try:
        relative = path.resolve().relative_to(root.resolve())
    except ValueError:
        return path.resolve().as_posix()
    return relative.as_posix()


def is_excluded(path: Path, root: Path) -> bool:
    """True when ``path`` belongs to generated output, VCS metadata or a vendored tree."""
    try:
        relative = path.resolve().relative_to(root.resolve())
    except ValueError:
        return True
    parts = relative.parts
    if not parts:
        return False
    if parts[0] in EXCLUDED_ROOT_ENTRIES:
        return True
    return any(part in EXCLUDED_DIR_NAMES for part in parts)


def _walk_pruned(root: Path) -> Iterator[Path]:
    """Walk ``root`` yielding files, skipping excluded directories entirely.

    ``Path.rglob`` visits every descendant and only then lets the caller filter,
    which on this repository means descending into a 1.7 GB ``target/`` tree for
    no reason. Pruning at the directory level is the difference between a
    validator that finishes in seconds and one that takes minutes.
    """
    stack: list[Path] = [root]
    while stack:
        current = stack.pop()
        try:
            entries = sorted(current.iterdir(), key=lambda p: p.name)
        except (OSError, PermissionError):
            continue
        for entry in entries:
            if entry.is_symlink():
                continue
            if entry.is_dir():
                if entry.name in EXCLUDED_DIR_NAMES:
                    continue
                if entry.parent == root and entry.name in EXCLUDED_ROOT_ENTRIES:
                    continue
                stack.append(entry)
            elif entry.is_file():
                yield entry


def iter_documents(root: Path) -> Iterator[Path]:
    """Yield every documentation file under ``root`` in deterministic order."""
    found = [
        path
        for path in _walk_pruned(root)
        if path.suffix.lower() in DOC_SUFFIXES and not is_excluded(path, root)
    ]
    found.sort(key=lambda p: rel_posix(p, root))
    yield from found


def iter_source_files(root: Path, suffixes: Iterable[str]) -> Iterator[Path]:
    """Yield every source file with one of ``suffixes`` under ``root``."""
    wanted = {s.lower() for s in suffixes}
    found = [
        path
        for path in _walk_pruned(root)
        if path.suffix.lower() in wanted and not is_excluded(path, root)
    ]
    found.sort(key=lambda p: rel_posix(p, root))
    yield from found


# ---------------------------------------------------------------------------
# Frontmatter
# ---------------------------------------------------------------------------

FRONTMATTER_OPEN = "---"
FRONTMATTER_CLOSE = "---"


@dataclass
class Frontmatter:
    """Parsed YAML frontmatter of one document.

    The parser implements the strict subset of YAML the documentation standard
    permits: scalar ``key: value`` lines, block lists introduced by ``key:``
    followed by ``  - item`` lines, and empty lists written ``key: []``. That
    subset is enforced rather than approximated -- a document using an
    unsupported construct is reported, not silently misread.
    """

    present: bool = False
    values: dict[str, object] = field(default_factory=dict)
    errors: list[str] = field(default_factory=list)
    end_line: int = 0  # 1-based line of the closing fence

    def get(self, key: str, default: object = None) -> object:
        return self.values.get(key, default)

    def get_list(self, key: str) -> list[str]:
        value = self.values.get(key)
        if value is None:
            return []
        if isinstance(value, list):
            return [str(v) for v in value]
        return [str(value)]

    def get_str(self, key: str, default: str = "") -> str:
        value = self.values.get(key)
        if value is None:
            return default
        return str(value)


_LIST_ITEM = re.compile(r"^\s+-\s*(.*)$")
_KEY_VALUE = re.compile(r"^([A-Za-z_][A-Za-z0-9_-]*):(.*)$")


def _scalar(raw: str) -> object:
    """Interpret one scalar token: quoted string, empty list, or bare string."""
    text = raw.strip()
    if text == "[]":
        return []
    if text == "":
        return ""
    if len(text) >= 2 and text[0] == text[-1] and text[0] in "\"'":
        return text[1:-1]
    return text


def parse_frontmatter(text: str) -> Frontmatter:
    """Parse frontmatter from the start of ``text``.

    A document without frontmatter returns ``present=False`` and no errors; a
    document whose frontmatter is opened and never closed, or which contains a
    construct outside the supported subset, records an error.
    """
    stripped = text.lstrip("\ufeff")
    lines = stripped.splitlines()
    result = Frontmatter()

    if not lines or lines[0].strip() != FRONTMATTER_OPEN:
        return result

    result.present = True
    closing = None
    for index in range(1, len(lines)):
        if lines[index].strip() == FRONTMATTER_CLOSE:
            closing = index
            break
    if closing is None:
        result.errors.append("frontmatter opened with '---' but never closed")
        result.present = False
        return result

    result.end_line = closing + 1
    current_key: str | None = None
    current_list: list[str] | None = None

    for offset in range(1, closing):
        line = lines[offset]
        if not line.strip():
            continue
        if line.lstrip().startswith("#"):
            continue

        item_match = _LIST_ITEM.match(line)
        if item_match:
            if current_key is None:
                result.errors.append(
                    f"line {offset + 1}: list item outside of any key"
                )
                continue
            if current_list is None:
                current_list = []
                result.values[current_key] = current_list
            current_list.append(str(_scalar(item_match.group(1))))
            continue

        key_match = _KEY_VALUE.match(line)
        if not key_match:
            result.errors.append(
                f"line {offset + 1}: unsupported frontmatter construct "
                f"({line.strip()!r}); only 'key: value', 'key:' + '- item' lists "
                "and 'key: []' are permitted"
            )
            continue

        key = key_match.group(1)
        raw_value = key_match.group(2)
        if key in result.values:
            result.errors.append(f"line {offset + 1}: duplicate key {key!r}")
        current_key = key
        current_list = None
        value = _scalar(raw_value)
        result.values[key] = value
        if value == []:
            current_list = []
            result.values[key] = current_list

    return result


def body_after_frontmatter(text: str, frontmatter: Frontmatter) -> str:
    """Return the document body (everything after the closing fence)."""
    if not frontmatter.present:
        return text.lstrip("\ufeff")
    lines = text.lstrip("\ufeff").splitlines()
    return "\n".join(lines[frontmatter.end_line :])


# ---------------------------------------------------------------------------
# Heading and link extraction
# ---------------------------------------------------------------------------

_ATX_HEADING = re.compile(r"^(#{1,6})\s+(.*?)\s*#*\s*$")
_FENCE = re.compile(r"^\s*(```+|~~~+)")
_INLINE_CODE = re.compile(r"`[^`\n]*`")
_MD_LINK = re.compile(r"!?\[([^\]\n]*)\]\(([^)\n]*)\)")
_HTML_LINK = re.compile(r"<(?:a|img|link)\s[^>]*?(?:href|src)\s*=\s*[\"']([^\"']+)[\"']")


def strip_code(text: str) -> str:
    """Remove fenced code blocks and inline code spans from ``text``.

    Links and headings inside code are not links and headings; scanning them
    produces phantom findings, which is worse than a missed real one.
    """
    output: list[str] = []
    fence: str | None = None
    for line in text.splitlines():
        fence_match = _FENCE.match(line)
        if fence_match:
            marker = fence_match.group(1)
            if fence is None:
                fence = marker
                output.append("")
                continue
            if marker.startswith(fence[:3]):
                fence = None
                output.append("")
                continue
        if fence is not None:
            output.append("")
            continue
        output.append(_INLINE_CODE.sub("", line))
    return "\n".join(output)


def iter_headings(text: str) -> Iterator[tuple[int, int, str]]:
    """Yield ``(line_number, level, title)`` for every ATX heading outside code."""
    fence: str | None = None
    for number, line in enumerate(text.splitlines(), start=1):
        fence_match = _FENCE.match(line)
        if fence_match:
            marker = fence_match.group(1)
            if fence is None:
                fence = marker
            elif marker.startswith(fence[:3]):
                fence = None
            continue
        if fence is not None:
            continue
        match = _ATX_HEADING.match(line)
        if match:
            yield number, len(match.group(1)), match.group(2)


def slugify(title: str) -> str:
    """GitHub-flavoured anchor slug for a heading title."""
    text = title.strip().lower()
    text = re.sub(r"`([^`]*)`", r"\1", text)
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text)
    text = re.sub(r"[^\w\s-]", "", text, flags=re.UNICODE)
    text = re.sub(r"\s+", "-", text)
    text = re.sub(r"-{2,}", "-", text)
    return text.strip("-")


def iter_links(text: str) -> Iterator[tuple[int, str]]:
    """Yield ``(line_number, target)`` for every Markdown or HTML link outside code."""
    for number, line in enumerate(strip_code(text).splitlines(), start=1):
        for match in _MD_LINK.finditer(line):
            target = match.group(2).strip()
            if target.startswith("<") and target.endswith(">"):
                target = target[1:-1].strip()
            if " " in target and not target.startswith("<"):
                target = target.split()[0]
            yield number, target
        for match in _HTML_LINK.finditer(line):
            yield number, match.group(1).strip()


def is_external(target: str) -> bool:
    """True for absolute URLs and non-file schemes."""
    lowered = target.lower()
    return lowered.startswith(
        ("http://", "https://", "mailto:", "tel:", "ftp://", "data:")
    )


# ---------------------------------------------------------------------------
# Repository-derived facts (single source, shared by audit and validators)
# ---------------------------------------------------------------------------


def workspace_members(root: Path) -> list[str]:
    """Workspace member paths, read from the root manifest's ``members`` array."""
    import tomllib

    manifest = root / "Cargo.toml"
    if not manifest.is_file():
        return []
    try:
        data = tomllib.loads(manifest.read_text(encoding="utf-8", errors="replace"))
    except (tomllib.TOMLDecodeError, OSError):
        return []
    members = data.get("workspace", {}).get("members", [])
    return [m for m in members if isinstance(m, str)]


def read_toml(path: Path) -> dict:
    """Read a TOML file, returning ``{}`` when it is absent or unparseable."""
    import tomllib

    if not path.is_file():
        return {}
    try:
        return tomllib.loads(path.read_text(encoding="utf-8", errors="replace"))
    except (tomllib.TOMLDecodeError, OSError):
        return {}


def write_text(path: Path, text: str) -> None:
    """Write ``text`` as UTF-8 with ``\\n`` newlines, creating parents."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8", newline="\n") as handle:
        handle.write(text)


def csv_rows(rows: list[dict[str, object]], columns: list[str]) -> str:
    """Render ``rows`` as CSV text with a stable column order."""
    import csv
    import io

    buffer = io.StringIO()
    writer = csv.DictWriter(buffer, fieldnames=columns, lineterminator="\n")
    writer.writeheader()
    for row in rows:
        writer.writerow({c: row.get(c, "") for c in columns})
    return buffer.getvalue()


def escape_cell(value: object) -> str:
    """Flatten a value into a single CSV/JSON-safe string."""
    if value is None:
        return ""
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, (list, tuple)):
        return "; ".join(escape_cell(v) for v in value) if value else ""
    if isinstance(value, dict):
        return "; ".join(f"{k}={escape_cell(v)}" for k, v in sorted(value.items()))
    return str(value).replace("\r", " ").replace("\n", " ")


# ---------------------------------------------------------------------------
# Cached source index
# ---------------------------------------------------------------------------

_TEST_ATTRIBUTE = re.compile(r"^#\[(?:[\w:]+::)?test\b")
_FUNCTION_DECL = re.compile(r"^\s*(?:pub\s+)?(?:async\s+)?fn\s+([A-Za-z0-9_]+)\s*[(<]")
_ADR_CITATION = re.compile(r"ADR[- ](\d{4})")

#: Bump when the extraction logic changes, so stale caches are discarded.
_SOURCE_INDEX_VERSION = 1


def source_index(root: Path) -> dict[str, object]:
    """Cached extraction of facts that require reading every source file.

    Reading ~2,000 Rust and TOML files takes minutes on this repository. Two
    independent validators need the same pass, so the result is computed once
    and cached under ``target/docs-tools/``, keyed by the path/size/mtime
    fingerprint of the source set.

    Returns a dict with:
      ``test_names``      -- functions declared after a ``#[test]`` attribute
      ``adr_citations``   -- ``{adr_number: [citing paths]}``
    """
    import hashlib
    import json

    sources = list(iter_source_files(root, {".rs", ".toml"}))
    fingerprint = hashlib.sha256()
    for source in sources:
        try:
            stat = source.stat()
        except OSError:
            continue
        fingerprint.update(
            f"{rel_posix(source, root)}:{stat.st_size}:{stat.st_mtime_ns}\n".encode()
        )
    fingerprint.update(str(_SOURCE_INDEX_VERSION).encode())
    key = fingerprint.hexdigest()

    cache_path = root / "target" / "docs-tools" / "source-index.json"
    try:
        cached = json.loads(cache_path.read_text(encoding="utf-8"))
        if cached.get("key") == key:
            return cached["data"]
    except (OSError, json.JSONDecodeError, KeyError, ValueError):
        pass

    test_names: set[str] = set()
    adr_citations: dict[str, list[str]] = {}

    for source in sources:
        try:
            text = source.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        relative = rel_posix(source, root)

        if source.suffix.lower() == ".rs":
            armed = False
            for line in text.splitlines():
                stripped = line.strip()
                if not stripped:
                    continue
                if _TEST_ATTRIBUTE.match(stripped):
                    armed = True
                    continue
                if stripped.startswith("#[") and armed:
                    continue  # another attribute between the test attribute and fn
                if armed:
                    match = _FUNCTION_DECL.match(line)
                    if match:
                        test_names.add(match.group(1))
                    armed = False

        for match in _ADR_CITATION.finditer(text):
            identifier = match.group(1)
            bucket = adr_citations.setdefault(identifier, [])
            if relative not in bucket:
                bucket.append(relative)

    data = {
        "test_names": sorted(test_names),
        "adr_citations": {k: sorted(v) for k, v in sorted(adr_citations.items())},
    }

    try:
        cache_path.parent.mkdir(parents=True, exist_ok=True)
        cache_path.write_text(json.dumps({"key": key, "data": data}), encoding="utf-8")
    except OSError:
        pass  # a read-only checkout still gets a correct, slower answer

    return data
