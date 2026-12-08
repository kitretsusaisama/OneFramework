#!/usr/bin/env python3
"""Regenerate docs/registry/documents.json from document frontmatter.

Usage::

    python tools/docs/gen_documents_registry.py [--check]

The index is a *derived view*: it exists so a reader (or a tool) can enumerate
every identified document without walking the tree. It is never hand-edited.

``--check`` exits non-zero when the file on disk disagrees with what the
generator would write, which is the form CI should call.
"""

from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import doclib as lib  # noqa: E402

#: Directories whose documents belong in the index.
INDEXED_PREFIXES = (
    "docs/00-project/",
    "docs/architecture/",
    "docs/kernel/",
    "docs/specifications/",
    "docs/subsystems/",
    "docs/developer-guide/",
    "docs/api/",
    "docs/database/",
    "docs/security/",
    "docs/quality/",
    "docs/build-release/",
    "docs/operations/",
    "docs/compatibility/",
    "docs/governance/",
    "docs/templates/",
)


def build(root: Path) -> dict:
    entries = []
    seen: set[str] = set()
    for path in lib.iter_documents(root):
        relative = lib.rel_posix(path, root)
        if not any(relative.startswith(p) for p in INDEXED_PREFIXES):
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        frontmatter = lib.parse_frontmatter(text)
        doc_id = frontmatter.get_str("doc_id")
        if not doc_id:
            continue
        if doc_id in seen:
            continue  # duplicate ids are an error reported by check_duplicate_ids
        seen.add(doc_id)
        entries.append(
            {
                "doc_id": doc_id,
                "path": relative,
                "title": frontmatter.get_str("title"),
                "domain": frontmatter.get_str("domain"),
                "document_type": frontmatter.get_str("document_type"),
                "status": frontmatter.get_str("status"),
                "version": frontmatter.get_str("version"),
                "owner": frontmatter.get_str("owner"),
                "classification": frontmatter.get_str("classification"),
                "implementation_status": frontmatter.get_str("implementation_status"),
                "source_commit": frontmatter.get_str("source_commit"),
                "updated": frontmatter.get_str("updated"),
                "supersedes": frontmatter.get_list("supersedes"),
                "superseded_by": frontmatter.get_str("superseded_by"),
            }
        )

    entries.sort(key=lambda e: e["doc_id"])
    return {
        "schema_version": 1,
        "generated_by": "tools/docs/gen_documents_registry.py (generated; do not hand-edit)",
        "note": (
            "Derived view of every document carrying a doc_id. Regenerate with "
            "`python tools/docs/gen_documents_registry.py`."
        ),
        "document_count": len(entries),
        "documents": entries,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="verify the file on disk is current instead of writing it",
    )
    args = parser.parse_args(argv)

    root = lib.repo_root()
    target = root / "docs" / "registry" / "documents.json"
    payload = build(root)
    rendered = json.dumps(payload, indent=2, sort_keys=False) + "\n"

    if args.check:
        if not target.is_file():
            print(f"documents-registry [!!] {lib.rel_posix(target, root)} is missing")
            return 1
        current = target.read_text(encoding="utf-8", errors="replace")
        # The source_commit line is deliberately part of the comparison: if the
        # commit changed, the index is stale even when nothing else moved.
        if current != rendered:
            print(
                "documents-registry [!!] docs/registry/documents.json is stale; "
                "regenerate with `python tools/docs/gen_documents_registry.py`"
            )
            return 1
        print(
            f"documents-registry: current ({payload['document_count']} document(s))"
        )
        return 0

    lib.write_text(target, rendered)
    print(
        f"documents-registry: wrote {payload['document_count']} document(s) to "
        "docs/registry/documents.json"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
