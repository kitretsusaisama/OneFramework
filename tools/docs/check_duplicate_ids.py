#!/usr/bin/env python3
"""Check document identifiers, heading uniqueness and filename collisions.

Usage::

    python tools/docs/check_duplicate_ids.py [--quiet]

Refuses:

ERROR  two documents sharing a ``doc_id``
ERROR  a ``doc_id`` not matching the identifier pattern
ERROR  a ``doc_id`` whose domain token is not in the registry
ERROR  duplicate level-1 headings within one document
ERROR  duplicate level-2 heading text within one document (ambiguous anchors)
ERROR  two authored documents with the same relative path basename in the
       same domain directory

Warnings:

WARN   the same basename appearing in different directories (usually legitimate:
       every directory has a README.md)
WARN   an authored document with no ``doc_id``
"""

from __future__ import annotations

import argparse
import re
import sys
from collections import defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import doclib as lib  # noqa: E402

DOC_ID_PATTERN = re.compile(r"^[A-Z][A-Z0-9]*(-[A-Z0-9]+)*-\d{3}$")

#: Domain tokens permitted in a doc_id (docs/governance/document-id-registry.md).
DOMAIN_TOKENS = frozenset(
    {"PROJ", "ARCH", "KRN", "SPEC", "SUB", "DX", "API", "DB", "SEC", "QA",
     "BUILD", "OPS", "COMPAT", "GOV", "TPL"}
)

#: Directories whose documents are expected to carry an identifier.
AUTHORED_PREFIXES = (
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

#: Filenames exempt from the identifier requirement wherever they appear:
#: milestone records written before the standard existed.
EXEMPT_BASENAME_PATTERNS = (re.compile(r"^KF\d{2}[-_]"),)


def is_authored(relative: str) -> bool:
    """True when this document is expected to carry a ``doc_id``.

    ``KFnn-*`` milestone records live inside canonical domain directories
    because that is where they were filed when they were written. They predate
    the identifier standard and are retained as evidence, so requiring an id
    from them would report a gap that no one intends to close by retro-fitting.
    """
    if not any(relative.startswith(p) for p in AUTHORED_PREFIXES):
        return False
    return not any(p.match(Path(relative).name) for p in EXEMPT_BASENAME_PATTERNS)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--quiet", action="store_true", help="print only errors")
    args = parser.parse_args(argv)

    root = lib.repo_root()
    errors: list[str] = []
    warnings: list[str] = []

    by_id: dict[str, list[str]] = defaultdict(list)
    by_basename: dict[tuple[str, str], list[str]] = defaultdict(list)
    authored_count = 0

    documents = list(lib.iter_documents(root))
    for path in documents:
        relative = lib.rel_posix(path, root)
        authored = is_authored(relative)
        if authored:
            authored_count += 1

        text = path.read_text(encoding="utf-8", errors="replace")
        frontmatter = lib.parse_frontmatter(text)
        body = lib.body_after_frontmatter(text, frontmatter)

        doc_id = frontmatter.get_str("doc_id")
        if doc_id:
            by_id[doc_id].append(relative)
            if not DOC_ID_PATTERN.match(doc_id):
                errors.append(
                    f"{relative}: doc_id {doc_id!r} does not match KELSON-<DOMAIN>-<NNN>"
                )
            elif not (set(doc_id.split("-")) & DOMAIN_TOKENS):
                errors.append(
                    f"{relative}: doc_id {doc_id!r} carries no recognised domain token"
                )
        elif authored:
            warnings.append(f"{relative}: authored document has no doc_id")

        # --- heading uniqueness ------------------------------------------
        seen_l1: dict[str, int] = {}
        seen_l2: dict[str, int] = {}
        for line_number, level, title in lib.iter_headings(body):
            slug = lib.slugify(title)
            if level == 1:
                if slug in seen_l1:
                    errors.append(
                        f"{relative}:{line_number}: duplicate H1 {title!r} "
                        f"(first at line {seen_l1[slug]})"
                    )
                else:
                    seen_l1[slug] = line_number
            elif level == 2:
                if slug in seen_l2:
                    errors.append(
                        f"{relative}:{line_number}: duplicate H2 {title!r} "
                        f"(first at line {seen_l2[slug]}); anchors will be ambiguous"
                    )
                else:
                    seen_l2[slug] = line_number

        # --- filename collisions -----------------------------------------
        domain_dir = str(Path(relative).parent)
        by_basename[(domain_dir, path.name.lower())].append(relative)

    for doc_id, paths in sorted(by_id.items()):
        if len(paths) > 1:
            errors.append(f"doc_id {doc_id!r} is claimed by {len(paths)} documents: {paths}")

    for (directory, name), paths in sorted(by_basename.items()):
        if len(paths) > 1:
            errors.append(
                f"{directory}: {len(paths)} documents share the filename {name!r}: {paths}"
            )

    for message in warnings:
        if not args.quiet:
            print(f"ids [WARN] {message}")
    for message in errors:
        print(f"ids [!!] {message}")

    print(
        f"ids: {authored_count} authored document(s), {len(by_id)} unique doc_id(s), "
        f"{len(errors)} error(s), {len(warnings)} warning(s)"
    )
    return 0 if not errors else 1


if __name__ == "__main__":
    raise SystemExit(main())
