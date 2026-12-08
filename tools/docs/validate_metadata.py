#!/usr/bin/env python3
"""Validate document frontmatter against the KELSON documentation standard.

Usage::

    python tools/docs/validate_metadata.py [--path docs/governance] [--strict]

Checks, in order of severity:

ERROR   a governed document with missing, malformed or invalid frontmatter
ERROR   a duplicate ``doc_id``
ERROR   a ``doc_id`` outside the permitted pattern or domain token
ERROR   ``title`` not matching the document's first level-1 heading
ERROR   ``domain`` disagreeing with the directory the file lives in
ERROR   an unresolved marker (TBD/TODO/FIXME/XXX/{{/}}) in an APPROVED or PUBLISHED document
ERROR   an evidence term above SOURCE_PRESENT asserted with no ``source_commit``
ERROR   ``updated`` earlier than ``created``
WARNING a governed document whose owner is UNASSIGNED
WARNING a related_* identifier that does not resolve

Only documents under a governed directory are checked. Historical and
generated trees (``docs/handbook``, ``docs/engineering``, ``docs/refactor``,
``docs/audits``, ``docs/documentation-audit``) are exempt: they predate the
standard and are retained as evidence, not migrated.

A governed document with *no* frontmatter is an ERROR. Silently treating a
missing header as an absent one would hide exactly the defect this checks.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import doclib as lib  # noqa: E402

#: Directories whose documents must satisfy the standard.
GOVERNED_PREFIXES = (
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
    # Added by the research and forensic audit programmes. interiors use
    # per-file exemptions, not a directory exemption, so these still govern.
    "docs/research/",
    "docs/engineering/",
)

#: Directories exempt from the metadata contract, with the reason.
#:
#: Every entry here is a body of material that predates the documentation
#: standard and is retained as evidence. Retro-fitting frontmatter onto these
#: would alter historical records; the correct move is for an owner to decide
#: per family whether to migrate, supersede or retain.
EXEMPT_PREFIXES = {
    "docs/documentation-audit/": "generated output",
    "docs/handbook/": "retained narrative overview, predates the standard",
    "docs/refactor/": "retained execution plans, predates the standard",
    "docs/audits/": "retained historical audits, predates the standard",
    "docs/runbooks/": "retained operational procedures, predates the standard",
    "docs/architecture/constitution/": "KF01 architecture governance set, status DRAFT_NOT_RATIFIED; predates the standard",
    "docs/architecture/foundation/": "KF01 foundation registers, predates the standard",
}

#: `docs/engineering/` holds two populations: the retained KF00-KF15 evidence
#: archive (predates this standard) and the new forensic audit written to the
#: same directory. Exempting the whole directory would skip the audit silently.
#: The retained archive is identified positively instead: every file in it is
#: either a `KFnn_`-prefixed record or one of the known non-prefixed reports.
#: Anything else under docs/engineering/ is governed.
ENGINEERING_EXEMPT_BASENAMES = {
    # Non-prefixed reports that belong to the retained archive.
    "KF10_ARCHITECTURE.dot",
    "KF07_KF20_EXECUTION_STATUS.json",
}
ENGINEERING_EXEMPT_PATTERN = re.compile(r"^KF\d{2}[-_]")


def is_retained_engineering(relative: str) -> bool:
    if not relative.startswith("docs/engineering/"):
        return False
    name = Path(relative).name
    if name in ENGINEERING_EXEMPT_BASENAMES:
        return True
    return bool(ENGINEERING_EXEMPT_PATTERN.match(name))

#: Directories validated for structure but exempt from the "no unresolved
#: marker" rule. Templates are empty forms: they carry {{PLACEHOLDER}} by design
#: yet must still satisfy every other part of the frontmatter contract.
PLACEHOLDER_TOLERANT_PREFIXES = ("docs/templates/",)

#: Basename patterns exempt wherever they appear. A `KFnn-*` document is a
#: milestone record written before this standard existed; several live inside
#: canonical domain directories (docs/architecture/, docs/operations/) because
#: that is where they were filed at the time. They are retained as evidence and
#: are not retro-fitted -- rewriting a milestone record's header would alter
#: historical evidence.
EXEMPT_BASENAME_PATTERNS = (
    re.compile(r"^KF\d{2}[-_]"),
)

#: Domain token -> domain, from docs/governance/document-id-registry.md.
DOMAIN_TOKENS = {
    "PROJ": "project",
    "ARCH": "architecture",
    "KRN": "kernel",
    "SPEC": "specification",
    "SUB": "subsystem",
    "DX": "developer-experience",
    "API": "api",
    "DB": "database",
    "SEC": "security",
    "QA": "quality",
    "BUILD": "build-release",
    "OPS": "operations",
    "COMPAT": "compatibility",
    "GOV": "governance",
    "TPL": "template",
}

#: Directory -> required ``domain`` value.
DIRECTORY_DOMAIN = {
    "docs/00-project": "project",
    "docs/architecture": "architecture",
    "docs/kernel": "kernel",
    "docs/specifications": "specification",
    "docs/subsystems": "subsystem",
    "docs/developer-guide": "developer-experience",
    "docs/api": "api",
    "docs/database": "database",
    "docs/security": "security",
    "docs/quality": "quality",
    "docs/build-release": "build-release",
    "docs/operations": "operations",
    "docs/compatibility": "compatibility",
    "docs/governance": "governance",
}

DOC_ID_PATTERN = re.compile(r"^([A-Z][A-Z0-9]*)(-[A-Z0-9]+)*-(\d{3})$")
VERSION_PATTERN = re.compile(r"^\d+\.\d+\.\d+$")
DATE_PATTERN = re.compile(r"^\d{4}-\d{2}-\d{2}$")

#: Evidence terms that require a ``source_commit`` to be meaningful.
COMMIT_REQUIRED_TERMS = frozenset(
    {
        "UNIT_PASS",
        "INTEGRATION_PASS",
        "CONFORMANCE_PASS",
        "SECURITY_PASS",
        "PERFORMANCE_PASS",
        "CHAOS_PASS",
        "QUALIFIED",
        "PRODUCTION_APPROVED",
    }
)

#: Identifier prefixes whose references must resolve to a registry entry.
REFERENCE_PREFIXES = ("ADR-", "REQ-", "BR-", "SEC-", "TEST-", "EVID-", "REL-", "OPS-")


class Report:
    def __init__(self) -> None:
        self.errors: list[str] = []
        self.warnings: list[str] = []

    def error(self, where: str, message: str) -> None:
        self.errors.append(f"{where}: {message}")

    def warn(self, where: str, message: str) -> None:
        self.warnings.append(f"{where}: {message}")

    @property
    def ok(self) -> bool:
        return not self.errors


def is_governed(relative: str) -> bool:
    return any(relative.startswith(p) for p in GOVERNED_PREFIXES)


def exemption_reason(relative: str) -> str | None:
    for prefix, reason in EXEMPT_PREFIXES.items():
        if relative.startswith(prefix):
            return reason
    if is_retained_engineering(relative):
        return "KF milestone record, predates the standard"
    name = Path(relative).name
    for pattern in EXEMPT_BASENAME_PATTERNS:
        if pattern.match(name):
            return "retained non-standard document, predates the standard"
    return None


def expected_domain(relative: str) -> str | None:
    for prefix, domain in DIRECTORY_DOMAIN.items():
        if relative.startswith(prefix + "/"):
            return domain
    return None


def check_document(
    root: Path,
    path: Path,
    report: Report,
    seen_ids: dict[str, str],
    check_references: bool,
) -> None:
    relative = lib.rel_posix(path, root)
    text = path.read_text(encoding="utf-8", errors="replace")
    frontmatter = lib.parse_frontmatter(text)

    if not frontmatter.present:
        report.error(
            relative,
            "no frontmatter; a governed document must declare metadata "
            "(see docs/governance/document-metadata-schema.md)",
        )
        return

    for problem in frontmatter.errors:
        report.error(relative, f"frontmatter: {problem}")

    values = frontmatter.values

    # --- required keys -----------------------------------------------------
    for key in (
        "doc_id",
        "title",
        "document_type",
        "domain",
        "status",
        "version",
        "owner",
        "audience",
        "classification",
        "created",
        "updated",
        "review_cycle",
    ):
        if key not in values:
            report.error(relative, f"missing required field '{key}'")

    # --- doc_id ------------------------------------------------------------
    doc_id = frontmatter.get_str("doc_id")
    if doc_id:
        match = DOC_ID_PATTERN.match(doc_id)
        if not match:
            report.error(
                relative,
                f"doc_id {doc_id!r} does not match the required pattern "
                "(see docs/governance/document-id-registry.md)",
            )
        else:
            token = match.group(1)
            if token != "KELSON":
                report.warn(relative, f"doc_id does not use the KELSON prefix: {doc_id}")
            elif not any(part in DOMAIN_TOKENS for part in doc_id.split("-")):
                report.error(
                    relative,
                    f"doc_id {doc_id!r} carries no recognised domain token",
                )
        previous = seen_ids.get(doc_id)
        if previous:
            report.error(
                relative,
                f"duplicate doc_id {doc_id!r}; already used by {previous}",
            )
        else:
            seen_ids[doc_id] = relative

    # --- title vs first heading -------------------------------------------
    body = lib.body_after_frontmatter(text, frontmatter)
    headings = [h for h in lib.iter_headings(body) if h[1] == 1]
    declared_title = frontmatter.get_str("title")
    if not headings:
        report.error(relative, "no level-1 heading")
    else:
        first_line, _, first_title = headings[0]
        if declared_title and first_title.strip() != declared_title.strip():
            report.error(
                relative,
                f"title {declared_title!r} does not match the H1 {first_title.strip()!r} "
                f"(line {first_line})",
            )
        if len(headings) > 1:
            report.error(
                relative,
                f"{len(headings)} level-1 headings; exactly one is required",
            )

    # --- enums -------------------------------------------------------------
    document_type = frontmatter.get_str("document_type")
    if document_type and document_type not in lib.DOCUMENT_TYPES:
        report.error(
            relative,
            f"document_type {document_type!r} is not a permitted value",
        )

    status = frontmatter.get_str("status")
    if status and status not in lib.DOC_STATUSES:
        report.error(relative, f"status {status!r} is not a permitted value")

    domain = frontmatter.get_str("domain")
    if domain:
        expected = expected_domain(relative)
        if expected and domain != expected:
            report.error(
                relative,
                f"domain {domain!r} disagrees with the directory "
                f"(expected {expected!r})",
            )

    classification = frontmatter.get_str("classification")
    if classification and classification not in lib.CLASSIFICATIONS:
        report.error(
            relative, f"classification {classification!r} is not a permitted value"
        )

    review_cycle = frontmatter.get_str("review_cycle")
    if review_cycle and review_cycle not in ("on-change", "quarterly", "annual"):
        report.error(relative, f"review_cycle {review_cycle!r} is not permitted")

    audience = frontmatter.get_list("audience")
    if not audience:
        report.error(relative, "audience must list at least one value")

    implementation_status = frontmatter.get_str("implementation_status")
    if implementation_status and implementation_status not in lib.ENGINEERING_STATUSES:
        report.error(
            relative,
            f"implementation_status {implementation_status!r} is not a permitted value",
        )

    # --- version and dates -------------------------------------------------
    version = frontmatter.get_str("version")
    if version and not VERSION_PATTERN.match(version):
        report.error(relative, f"version {version!r} is not MAJOR.MINOR.PATCH")

    created = frontmatter.get_str("created")
    updated = frontmatter.get_str("updated")
    for name, value in (("created", created), ("updated", updated)):
        if value and not DATE_PATTERN.match(value):
            report.error(relative, f"{name} {value!r} is not YYYY-MM-DD")
    if DATE_PATTERN.match(created) and DATE_PATTERN.match(updated):
        if updated < created:
            report.error(
                relative, f"updated {updated} is earlier than created {created}"
            )

    # --- owner -------------------------------------------------------------
    owner = frontmatter.get_str("owner")
    if owner == "UNASSIGNED":
        report.warn(
            relative,
            "owner is UNASSIGNED (honest, but the document has no accountable owner)",
        )

    # --- unresolved markers in a published document ------------------------
    # Templates are exempt: they are forms, and a form with no blanks is not a
    # form. Every other document must have its placeholders resolved before it
    # can be approved.
    if status in ("APPROVED", "PUBLISHED") and not relative.startswith(
        PLACEHOLDER_TOLERANT_PREFIXES
    ):
        for marker in lib.UNRESOLVED_MARKERS:
            if marker in text:
                report.error(
                    relative,
                    f"status {status} but the document still contains {marker!r}",
                )

    # --- evidence claims need a commit ------------------------------------
    if implementation_status in COMMIT_REQUIRED_TERMS and not frontmatter.get_str(
        "source_commit"
    ):
        report.error(
            relative,
            f"implementation_status {implementation_status} asserts executed evidence "
            "but no source_commit is recorded",
        )

    # --- related_* references resolve -------------------------------------
    if check_references:
        for key in (
            "related_adrs",
            "related_specs",
            "related_requirements",
            "related_tests",
            "related_evidence",
            "related_releases",
        ):
            for reference in frontmatter.get_list(key):
                if reference.startswith(REFERENCE_PREFIXES):
                    # Registry identifiers resolve through check_traceability.py;
                    # a bare path-like value must exist on disk.
                    continue
                if "/" in reference or reference.endswith(".json") or reference.endswith(".md"):
                    if not (root / reference).exists():
                        report.error(
                            relative, f"{key} names a path that does not exist: {reference}"
                        )

        for package in frontmatter.get_list("related_packages"):
            if not any(
                (root / member).is_dir() for member in lib.workspace_members(root)
                if Path(member).name == package or member == package
            ):
                report.warn(
                    relative,
                    f"related_packages names {package!r}, which is not a workspace member",
                )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--path", type=Path, default=None, help="limit the run to one directory"
    )
    parser.add_argument(
        "--quiet", action="store_true", help="report only failures"
    )
    parser.add_argument(
        "--no-reference-check",
        action="store_true",
        help="skip related_* path resolution",
    )
    args = parser.parse_args(argv)

    root = lib.repo_root()
    report = Report()
    seen_ids: dict[str, str] = {}
    checked = 0
    exempt = 0

    targets = [args.path] if args.path else None
    documents = (
        sorted(p for p in targets[0].rglob("*.md")) if targets else list(lib.iter_documents(root))
    )

    for path in documents:
        if not path.is_file():
            continue
        relative = lib.rel_posix(path, root)
        reason = exemption_reason(relative)
        if reason:
            exempt += 1
            continue
        if not is_governed(relative):
            continue
        checked += 1
        check_document(
            root, path, report, seen_ids, not args.no_reference_check
        )

    for warning in report.warnings:
        if not args.quiet:
            print(f"metadata [WARN] {warning}")
    for error in report.errors:
        print(f"metadata [!!] {error}")

    print(
        f"metadata: {checked} governed document(s) checked, {exempt} exempt, "
        f"{len(seen_ids)} unique doc_id(s), "
        f"{len(report.errors)} error(s), {len(report.warnings)} warning(s)"
    )
    return 0 if report.ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
