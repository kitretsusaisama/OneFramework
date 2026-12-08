#!/usr/bin/env python3
"""Check relative links and heading anchors in authored documentation.

Usage::

    python tools/docs/check_links.py [--path DIR] [--authored-only|--all]

Two classes of document are treated differently, and the distinction is the
whole point:

* **Authored** (``docs/00-project`` .. ``docs/governance``, ``docs/registry``,
  ``docs/templates``): a broken link is an ERROR. These documents are
  maintained under the standard.
* **Retained** (``docs/handbook``, ``docs/engineering``, ``docs/refactor``,
  ``docs/audits``, ``docs/runbooks``): a broken link is a WARNING. These are
  historical evidence; repairing a plan's links would alter the record. They
  are counted and reported, never silently dropped.

Anchors are the harder half. A link to ``page.md#section`` fails when the
target exists but no heading produces that slug. GitHub's slug algorithm is
approximated in ``doclib.slugify``; a mismatch is reported as a warning because
the two implementations can legitimately differ on unusual headings.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import doclib as lib  # noqa: E402

#: Documents maintained under the standard: a broken link is an error.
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
    "docs/registry/",
    "docs/templates/",
)

#: Retained evidence families: a broken link is reported, not repaired.
RETAINED_PREFIXES = (
    "docs/handbook/",
    "docs/engineering/",
    "docs/refactor/",
    "docs/audits/",
    "docs/runbooks/",
    "docs/architecture/constitution/",
    "docs/architecture/foundation/",
)


def is_authored(relative: str) -> bool:
    return any(relative.startswith(p) for p in AUTHORED_PREFIXES)


def is_retained(relative: str) -> bool:
    return any(relative.startswith(p) for p in RETAINED_PREFIXES)


def headings_cache(root: Path) -> dict[Path, set[str]]:
    """Slug set for every Markdown file, computed once per run."""
    cache: dict[Path, set[str]] = {}
    for document in lib.iter_documents(root):
        try:
            text = document.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        frontmatter = lib.parse_frontmatter(text)
        body = lib.body_after_frontmatter(text, frontmatter)
        cache[document.resolve()] = {
            lib.slugify(title) for _, _, title in lib.iter_headings(body)
        }
    return cache


def check_file(
    root: Path, path: Path, slugs: dict[Path, set[str]]
) -> tuple[list[str], list[str]]:
    """Return ``(errors, warnings)`` for one document."""
    errors: list[str] = []
    warnings: list[str] = []
    relative = lib.rel_posix(path, root)
    text = path.read_text(encoding="utf-8", errors="replace")

    for line_number, target in lib.iter_links(text):
        if not target or lib.is_external(target) or target.startswith("mailto:"):
            continue

        location = f"{relative}:{line_number}"
        anchor = ""
        if "#" in target:
            local, anchor = target.split("#", 1)
        else:
            local = target

        if not local:
            # Same-page anchor.
            if anchor and anchor not in slugs.get(path.resolve(), set()):
                warnings.append(f"{location}: anchor #{anchor} matches no heading")
            continue

        resolved = (path.parent / local).resolve()
        if not resolved.exists():
            errors.append(f"{location}: {local} does not exist")
            continue

        if not anchor:
            continue

        if resolved.is_dir():
            index = resolved / "README.md"
            resolved = index if index.is_file() else resolved
        if resolved.suffix.lower() not in lib.DOC_SUFFIXES:
            continue

        target_slugs = slugs.get(resolved)
        if target_slugs is None:
            continue
        if anchor not in target_slugs:
            warnings.append(
                f"{location}: {local}#{anchor} — target has no heading producing that anchor"
            )

    return errors, warnings


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--path", type=Path, default=None, help="limit to one directory")
    parser.add_argument(
        "--all",
        action="store_true",
        help="treat broken links in retained evidence as errors too",
    )
    parser.add_argument("--quiet", action="store_true", help="print only errors")
    args = parser.parse_args(argv)

    root = lib.repo_root()
    slugs = headings_cache(root)

    documents = (
        sorted(args.path.rglob("*.md")) if args.path else list(lib.iter_documents(root))
    )

    authored_errors = 0
    authored_warnings = 0
    retained_errors = 0
    retained_checked = 0
    authored_checked = 0

    for path in documents:
        if not path.is_file():
            continue
        relative = lib.rel_posix(path, root)
        authored = is_authored(relative)
        if not authored and not is_retained(relative):
            continue

        errors, warnings = check_file(root, path, slugs)

        if authored:
            authored_checked += 1
            for message in errors:
                print(f"links [!!] {message}")
                authored_errors += 1
            for message in warnings:
                if not args.quiet:
                    print(f"links [WARN] {message}")
                authored_warnings += 1
        else:
            retained_checked += 1
            retained_errors += len(errors)
            if args.all:
                for message in errors:
                    print(f"links [!!] (retained) {message}")
            elif not args.quiet and errors:
                for message in errors:
                    print(f"links [WARN] (retained) {message}")

    print(
        f"links: {authored_checked} authored document(s) checked "
        f"({authored_errors} error(s), {authored_warnings} warning(s)); "
        f"{retained_checked} retained document(s) "
        f"({retained_errors} broken link(s) recorded, not repaired)"
    )

    if authored_errors:
        return 1
    if args.all and retained_errors:
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
