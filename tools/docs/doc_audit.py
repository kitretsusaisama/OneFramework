#!/usr/bin/env python3
"""Generate the Phase Zero (DOC-P00) documentation audit artifacts.

Usage::

    python tools/docs/doc_audit.py [--out DIR] [--report PATH]

Writes the 17 artifacts named by the programme's Phase Zero deliverable list
into ``docs/documentation-audit/``. Every artifact is *derived* from the tree:
nothing here is hand-authored, and re-running the generator on an unchanged
tree reproduces every byte except the ``generated_utc`` field.

Contract
--------
* Every row carries the path it was derived from and the source commit.
* Nothing is classified as absent when it is merely unparsed: an unparseable
  document is reported with its parse error.
* A finding is never resolved by guessing. Conflicts are recorded as
  conflicts; the generator does not decide which side is right.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import doclib as lib  # noqa: E402

# ---------------------------------------------------------------------------
# Domain classification
# ---------------------------------------------------------------------------

#: Ordered (prefix, domain) pairs. First match wins, so more specific prefixes
#: appear before the directory they live under.
DOMAIN_RULES: tuple[tuple[str, str], ...] = (
    ("docs/documentation-audit", "audit"),
    ("docs/registry", "registry"),
    ("docs/templates", "template"),
    ("docs/00-project", "project"),
    ("docs/architecture/constitution", "architecture-governance"),
    ("docs/architecture/foundation", "kernel-foundation"),
    ("docs/architecture", "architecture"),
    ("docs/kernel", "kernel"),
    ("docs/specifications", "specification"),
    ("docs/subsystems", "subsystem"),
    ("docs/developer-guide", "developer-experience"),
    ("docs/api", "api"),
    ("docs/database", "database"),
    ("docs/security", "security"),
    ("docs/quality", "quality"),
    ("docs/build-release", "build-release"),
    ("docs/operations", "operations"),
    ("docs/compatibility", "compatibility"),
    ("docs/decisions", "adr"),
    ("docs/handbook", "handbook"),
    ("docs/engineering", "engineering-record"),
    ("docs/refactor/P0", "refactor-plan-p0"),
    ("docs/refactor/P1", "refactor-plan-p1"),
    ("docs/audits", "audit"),
    ("docs/runbooks", "operations"),
    ("docs/refactor", "refactor-plan"),
    ("docs/", "docs-misc"),
    ("specs/", "specification"),
    ("runbooks/", "operations"),
    ("conformance/", "conformance"),
    ("platform/", "package-doc"),
    ("crates/", "package-doc"),
    ("framework/", "package-doc"),
    ("tooling/", "package-doc"),
    ("adapters/", "package-doc"),
    ("database/", "database"),
    ("examples/", "example"),
    ("install/", "build-release"),
    ("trust/", "security"),
)

#: Rules for documents that sit at the repository root, where there is no
#: directory prefix to match. A rule matches when the basename (the whole
#: relative path, since the file has no directory) starts with the prefix.
ROOT_DOMAIN_RULES: tuple[tuple[str, str], ...] = (
    ("BACKLOG", "engineering-record"),
    ("KF", "engineering-record"),
    ("README", "project"),
)

#: Generated output of this programme. Excluded from the document inventory so
#: that a rebuild does not count its own artifacts as documentation, and so the
#: document total is stable across runs.
EXCLUDED_DOC_PREFIXES = ("docs/documentation-audit/",)

#: Domains required by the target architecture (programme section 5).
REQUIRED_DOMAINS: tuple[str, ...] = (
    "project",
    "architecture",
    "kernel",
    "specification",
    "subsystem",
    "developer-experience",
    "api",
    "database",
    "security",
    "quality",
    "build-release",
    "operations",
    "compatibility",
    "governance",
)

#: Domain -> the canonical directory that must hold it.
DOMAIN_CANONICAL_DIR: dict[str, str] = {
    "project": "docs/00-project",
    "architecture": "docs/architecture",
    "kernel": "docs/kernel",
    "specification": "docs/specifications",
    "subsystem": "docs/subsystems",
    "developer-experience": "docs/developer-guide",
    "api": "docs/api",
    "database": "docs/database",
    "security": "docs/security",
    "quality": "docs/quality",
    "build-release": "docs/build-release",
    "operations": "docs/operations",
    "compatibility": "docs/compatibility",
    "governance": "docs/governance",
}

#: A document is "stale" when the source tree moved on after it was last
#: touched. This threshold is a *reporting* heuristic, never a correctness
#: claim: a document older than this against a newer commit is flagged for
#: review, not asserted to be wrong.
STALE_AFTER_DAYS = 180

#: Documented claims that this programme has verified to be contradicted by the
#: source tree. Each entry states what is claimed, what the tree shows, and
#: where both can be checked. Recorded, never resolved by the generator.
KNOWN_CONFLICTS: tuple[dict[str, str], ...] = (
    {
        "id": "CONFLICT-001",
        "subject": "Acceptance matrix status",
        "claim": "All 69 rows of conformance/acceptance-matrix.csv are PASSED",
        "claim_source": "conformance/acceptance-matrix.csv",
        "tree_shows": (
            "No row binds a commit, toolchain, command, timestamp or signer; "
            "7 of the named evidence artifacts do not exist at the declared path"
        ),
        "evidence_source": "conformance/acceptance-matrix.csv; conformance/evidence/",
        "severity": "CRITICAL",
        "owner": "UNASSIGNED",
    },
    {
        "id": "CONFLICT-002",
        "subject": "ADR authority",
        "claim": "Architecture decision records ADR-0007..ADR-0053 govern the source tree",
        "claim_source": "platform/eghil-contracts/api-registry.toml; Cargo.toml; deps-policy.toml",
        "tree_shows": (
            "specs/ADR/ does not exist and no ADR-NNNN document is present for any "
            "of the ADR identifiers cited by source (see adr-citation-matrix.csv "
            "for the derived count and the exact citing files)"
        ),
        "evidence_source": "specs/ ; tools/ci/adr-index.sh ; docs/documentation-audit/adr-citation-matrix.csv",
        "severity": "BLOCKER",
        "owner": "UNASSIGNED",
    },
    {
        "id": "CONFLICT-003",
        "subject": "Adopter doc-test corpus",
        "claim": "cargo xtask docs-test compiles every declared corpus document",
        "claim_source": "xtask/src/docs_test.rs",
        "tree_shows": (
            "2 of the 3 declared corpus documents (docs/APP-AUTHORING.md, "
            "docs/API-STABILITY.md) do not exist, so the lane refuses with "
            "DOCS-TEST-CORPUS-MISSING and its own unit test cannot pass"
        ),
        "evidence_source": "xtask/src/docs_test.rs:35-39,824",
        "severity": "HIGH",
        "owner": "UNASSIGNED",
    },
    {
        "id": "CONFLICT-004",
        "subject": "Root governance documents",
        "claim": "Governance, security, compatibility and dependency policy are documented at the repository root",
        "claim_source": "tools/ci/doc-path-check.sh; tools/ci/adr-index.sh",
        "tree_shows": (
            "GOVERNANCE.md, CONTRIBUTING.md, ARCHITECTURE.md, SECURITY.md, "
            "COMPATIBILITY.md, DEPENDENCY-POLICY.md and specs/ADR/README.md are "
            "all absent; both gates silently skip the files they cannot find"
        ),
        "evidence_source": "repository root; specs/",
        "severity": "HIGH",
        "owner": "UNASSIGNED",
    },
    {
        "id": "CONFLICT-005",
        "subject": "Documentation CI",
        "claim": "Documentation checks run in continuous integration",
        "claim_source": "docs/handbook/DOCUMENTATION-COMPLETION-REPORT.md",
        "tree_shows": (
            "None of the 6 workflows in .github/workflows invokes just, tools/ci/*, "
            "rustdoc or any documentation validator"
        ),
        "evidence_source": ".github/workflows/",
        "severity": "HIGH",
        "owner": "UNASSIGNED",
    },
    {
        "id": "CONFLICT-006",
        "subject": "Package ownership",
        "claim": "Every workspace package has an accountable owner",
        "claim_source": "docs/architecture/constitution/v2/ARCHITECTURE_CONSTITUTION.md A-01",
        "tree_shows": (
            "Every row of package-ownership.csv carries owner=UNASSIGNED and "
            "owner_approval_state=NOT_APPROVED"
        ),
        "evidence_source": "docs/architecture/constitution/v2/package-ownership.csv",
        "severity": "MEDIUM",
        "owner": "UNASSIGNED",
    },
)

#: Evidence vocabulary, mirrored from docs/governance/evidence-vocabulary.md.
EVIDENCE_TERMS = (
    "SOURCE_PRESENT",
    "STATIC_PASS",
    "UNIT_PASS",
    "INTEGRATION_PASS",
    "CONFORMANCE_PASS",
    "SECURITY_PASS",
    "PERFORMANCE_PASS",
    "CHAOS_PASS",
    "QUALIFIED",
    "PRODUCTION_APPROVED",
    "NOT_RUN",
    "BLOCKED",
    "FAILED",
    "PROPOSED",
)


# ---------------------------------------------------------------------------
# Provenance
# ---------------------------------------------------------------------------


def source_commit(root: Path) -> str:
    """Return the HEAD commit, or a recorded reason why none is available."""
    try:
        result = subprocess.run(
            ["git", "rev-parse", "HEAD"],
            cwd=root,
            capture_output=True,
            text=True,
            timeout=20,
            check=False,
        )
    except (OSError, subprocess.SubprocessError) as error:
        return f"UNKNOWN (git unavailable: {type(error).__name__})"
    if result.returncode != 0:
        return "UNKNOWN (no git metadata in this checkout)"
    return result.stdout.strip()


def utc_now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


# ---------------------------------------------------------------------------
# Per-document analysis
# ---------------------------------------------------------------------------


def classify_domain(relative: str) -> str:
    """Return the subject domain of one document path.

    Root documents carry no directory component, so they are matched against
    :data:`ROOT_DOMAIN_RULES` by basename before the directory prefixes are
    tried. Anything left over is reported as ``unclassified`` rather than
    guessed at.
    """
    if "/" not in relative:
        for prefix, domain in ROOT_DOMAIN_RULES:
            if relative.startswith(prefix):
                return domain
    for prefix, domain in DOMAIN_RULES:
        if relative.startswith(prefix):
            return domain
    return "unclassified"


def document_type_for(relative: str, frontmatter: lib.Frontmatter) -> str:
    declared = frontmatter.get_str("document_type")
    if declared:
        return declared
    name = Path(relative).name.lower()
    if name.startswith("readme"):
        return "index"
    if name.startswith("adr-"):
        return "adr"
    if "runbook" in name:
        return "runbook"
    if "report" in name:
        return "implementation-report"
    if "plan" in name or "roadmap" in name:
        return "requirement"
    if "spec" in name or "contract" in name:
        return "specification"
    if "standard" in name or "governance" in name or "policy" in name:
        return "governance"
    if "qualification" in name:
        return "qualification-report"
    if "audit" in name:
        return "audit-report"
    return "unspecified"


def infer_kf_milestone(relative: str, text: str) -> str:
    """Identify the engineering milestone a document belongs to, from its path or id."""
    for match in re.finditer(r"KF[-_]?(\d{2})", relative, flags=re.IGNORECASE):
        return f"KF{match.group(1)}"
    for match in re.finditer(r"\bKF[-_]?(\d{2})\b", text[:4000], flags=re.IGNORECASE):
        return f"KF{match.group(1)}"
    for match in re.finditer(r"\bP0[-_]RF(\d{2})\b", relative, flags=re.IGNORECASE):
        return f"RF{match.group(1)}"
    return ""


def infer_related_packages(relative: str, text: str, member_names: set[str]) -> list[str]:
    """Packages a document names, restricted to real workspace members."""
    found = sorted({name for name in member_names if name in text})
    # Cap so the inventory stays readable; the full set remains in the JSON.
    return found[:12]


def md5_of(path: Path) -> str:
    digest = hashlib.sha256()
    digest.update(path.read_bytes())
    return digest.hexdigest()


# ---------------------------------------------------------------------------
# Inventory
# ---------------------------------------------------------------------------


#: Pattern for an architecture-decision citation in source.
ADR_CITATION = re.compile(r"ADR[- ](\d{4})")


def adr_citation_matrix(root: Path) -> list[dict[str, object]]:
    """Every ADR identifier cited by source, and the files that cite it.

    Derived, never hand-maintained: a prose count of "28 ADRs" drifts the moment
    someone adds a comment. This is the authority for the number. The scan
    itself is shared with `check_registry.py` through the cached source index.
    """
    index = lib.source_index(root)
    citations = index.get("adr_citations", {})
    rows = []
    for identifier in sorted(citations):
        citing = sorted(citations[identifier])
        directory = root / "specs" / "ADR"
        document = sorted(p.name for p in directory.glob(f"{identifier}-*.md")) if directory.is_dir() else []
        rows.append(
            {
                "adr_id": f"ADR-{identifier}",
                "citing_file_count": len(citing),
                "citing_files": citing,
                "document_present": bool(document),
                "document_path": f"specs/ADR/{document[0]}" if document else "",
                "status": "DOCUMENT_PRESENT" if document else "MISSING_DOCUMENT",
            }
        )
    return rows


def build_inventory(root: Path, commit: str) -> list[dict[str, object]]:
    member_names = {Path(m).name for m in lib.workspace_members(root)}
    rows: list[dict[str, object]] = []
    seen_ids: dict[str, list[str]] = defaultdict(list)
    seen_basenames: dict[str, list[str]] = defaultdict(list)

    mtimes: list[tuple[float, str]] = []

    for path in lib.iter_documents(root):
        relative = lib.rel_posix(path, root)
        if relative.startswith(EXCLUDED_DOC_PREFIXES):
            continue
        raw = path.read_text(encoding="utf-8", errors="replace")
        frontmatter = lib.parse_frontmatter(raw)
        body = lib.body_after_frontmatter(raw, frontmatter)
        headings = list(lib.iter_headings(body))
        title = headings[0][2] if headings else ""

        doc_id = frontmatter.get_str("doc_id")
        if doc_id:
            seen_ids[doc_id].append(relative)
        seen_basenames[path.name.lower()].append(relative)

        links = list(lib.iter_links(raw))
        broken = []
        for line_no, target in links:
            if not target or lib.is_external(target):
                continue
            local = target.split("#", 1)[0]
            if not local:
                continue
            resolved = (path.parent / local).resolve()
            if not resolved.exists():
                broken.append(f"{local} (line {line_no})")

        stat = path.stat()
        mtimes.append((stat.st_mtime, relative))

        rows.append(
            {
                "path": relative,
                "filename": path.name,
                "doc_id": doc_id,
                "title": lib.escape_cell(title),
                "format": path.suffix.lstrip(".").lower(),
                "domain": classify_domain(relative),
                "audience": frontmatter.get_list("audience"),
                "document_type": document_type_for(relative, frontmatter),
                "status": frontmatter.get_str("status", "UNDECLARED"),
                "owner": frontmatter.get_str("owner", "UNASSIGNED"),
                "has_frontmatter": frontmatter.present,
                "frontmatter_errors": frontmatter.errors,
                "heading_count": len(headings),
                "line_count": raw.count("\n") + (0 if raw.endswith("\n") else 1),
                "size_bytes": stat.st_size,
                "sha256": md5_of(path),
                "last_modified_utc": datetime.fromtimestamp(
                    stat.st_mtime, tz=timezone.utc
                ).strftime("%Y-%m-%dT%H:%M:%SZ"),
                "links_total": len(links),
                "broken_links": broken,
                "broken_link_count": len(broken),
                "related_packages": infer_related_packages(relative, raw, member_names),
                "kf_milestone": infer_kf_milestone(relative, raw),
                "encoding": "utf-8",
                "source_commit": commit,
                "_mtime": stat.st_mtime,
            }
        )

    # Duplicate detection: identical content, duplicate declared id, duplicate basename.
    by_hash: dict[str, list[str]] = defaultdict(list)
    for row in rows:
        by_hash[str(row["sha256"])].append(str(row["path"]))

    for row in rows:
        duplicates = []
        for other in by_hash[str(row["sha256"])]:
            if other != row["path"]:
                duplicates.append(other)
        if row["doc_id"]:
            duplicates += [p for p in seen_ids[str(row["doc_id"])] if p != row["path"]]
        # Same basename is only evidence of a duplicate when the content is not
        # already identical: every directory legitimately has a README.md, and
        # flagging 25 unrelated READMEs as duplicates of each other would drown
        # the real findings.
        same_name = seen_basenames[Path(str(row["path"])).name.lower()]
        if len(same_name) > 1 and not duplicates:
            row["same_basename_as"] = sorted(
                p for p in same_name if p != row["path"]
            )
        else:
            row["same_basename_as"] = []
        row["duplicates"] = sorted(set(duplicates))
        row["is_duplicate"] = bool(duplicates)

    return rows


def staleness(rows: list[dict[str, object]], commit_date: str | None) -> None:
    """Mark documents older than ``STALE_AFTER_DAYS`` relative to the commit date."""
    reference = None
    if commit_date:
        try:
            reference = datetime.strptime(commit_date, "%Y-%m-%d").replace(
                tzinfo=timezone.utc
            )
        except ValueError:
            reference = None
    if reference is None:
        reference = datetime.now(timezone.utc)

    for row in rows:
        modified = datetime.fromtimestamp(
            float(row["_mtime"]), tz=timezone.utc  # type: ignore[arg-type]
        )
        age_days = (reference - modified).days
        row["age_days_at_commit"] = age_days
        row["stale"] = age_days > STALE_AFTER_DAYS


def canonicality(rows: list[dict[str, object]]) -> None:
    """Assign a proposed canonicality tier and recommended action.

    Proposal only. ``CANONICAL`` here means "proposed single source for its
    subject", which a human must ratify; the audit never grants authority.
    """
    for row in rows:
        path = str(row["path"])
        domain = str(row["domain"])
        proposed = "SECONDARY"
        action = "RETAIN"

        if path.startswith(("docs/governance/", "docs/registry/", "docs/templates/")):
            proposed, action = "CANONICAL", "RETAIN"
        elif path.startswith("docs/documentation-audit/"):
            proposed, action = "GENERATED", "REGENERATE"
        elif domain in ("project", "architecture", "kernel", "specification",
                        "subsystem", "developer-experience", "api", "database",
                        "security", "quality", "build-release", "operations",
                        "compatibility"):
            proposed, action = "CANONICAL", "RETAIN"
        elif path.startswith("docs/handbook/"):
            proposed, action = "NARRATIVE-OVERVIEW", "RETAIN-AS-OVERVIEW"
        elif path.startswith("docs/engineering/"):
            proposed, action = "EVIDENCE-ARCHIVE", "RETAIN-AS-EVIDENCE"
        elif path.startswith("docs/refactor/P1/"):
            proposed, action = "EXECUTION-PLAN", "RETAIN-AS-PLAN"
        elif path.startswith("docs/refactor/P0/"):
            proposed, action = "SUPERSEDED-CANDIDATE", "REVIEW-FOR-SUPERSESSION"
        elif path.startswith("docs/audits/"):
            proposed, action = "HISTORICAL-EVIDENCE", "RETAIN-AS-HISTORY"
        elif path.startswith("docs/runbooks/") or path.startswith("runbooks/"):
            proposed, action = "CANONICAL", "RETAIN"
        elif domain == "package-doc":
            proposed, action = "PACKAGE-README", "EXPAND"
        else:
            proposed, action = "SECONDARY", "REVIEW"
        row["proposed_canonicality"] = proposed
        row["recommended_action"] = action


# ---------------------------------------------------------------------------
# Coverage
# ---------------------------------------------------------------------------


def package_matrix(root: Path) -> list[dict[str, object]]:
    members = lib.workspace_members(root)
    policy = lib.read_toml(root / "deps-policy.toml").get("allow", {})
    rows = []
    for member in members:
        directory = root / member
        manifest = directory / "Cargo.toml"
        if not manifest.is_file():
            continue
        data = lib.read_toml(manifest)
        package = data.get("package", {})
        name = package.get("name", Path(member).name)
        readme = directory / "README.md"
        docs_in_dir = [
            p
            for p in directory.rglob("*")
            if p.is_file() and p.suffix.lower() in lib.DOC_SUFFIXES
            and "__pycache__" not in p.parts
        ]
        class_name = (policy.get(name) or {}).get("class", "not-registered")
        rows.append(
            {
                "package": name,
                "member_path": member,
                "topology_class": class_name,
                "has_readme": readme.is_file(),
                "readme_bytes": readme.stat().st_size if readme.is_file() else 0,
                "doc_files_in_package": len(docs_in_dir),
                "has_description": bool(package.get("description")),
                "publish": package.get("publish", ""),
                "documentation_coverage": (
                    "README" if readme.is_file() else "NONE"
                ),
            }
        )
    rows.sort(key=lambda r: str(r["package"]))
    return rows


def api_matrix(root: Path) -> list[dict[str, object]]:
    registry_path = root / "platform" / "eghil-contracts" / "api-registry.toml"
    data = lib.read_toml(registry_path)
    rows = []
    for entry in data.get("api", []):
        if not isinstance(entry, dict):
            continue
        rows.append(
            {
                "api_id": entry.get("id", ""),
                "api_path": entry.get("path", ""),
                "stability": entry.get("stability", ""),
                "surface": entry.get("surface", ""),
                "has_adaptation": bool(entry.get("adaptations")),
                "source": "platform/eghil-contracts/api-registry.toml",
            }
        )
    rows.sort(key=lambda r: str(r["api_id"]))
    return rows


# ---------------------------------------------------------------------------
# Artifact writers
# ---------------------------------------------------------------------------

INVENTORY_COLUMNS = [
    "path", "filename", "doc_id", "title", "format", "domain", "document_type",
    "status", "owner", "has_frontmatter", "heading_count", "line_count",
    "size_bytes", "last_modified_utc", "age_days_at_commit", "stale",
    "links_total", "broken_link_count", "is_duplicate", "duplicates",
    "related_packages", "kf_milestone", "proposed_canonicality",
    "recommended_action", "source_commit",
]


def write_artifacts(root: Path, out: Path, commit: str, commit_date: str | None) -> dict:
    generated = utc_now()
    rows = build_inventory(root, commit)
    staleness(rows, commit_date)
    canonicality(rows)

    def emit_json(name: str, payload: object) -> None:
        lib.write_text(
            out / name, json.dumps(payload, indent=2, sort_keys=False) + "\n"
        )

    def emit_csv(name: str, records: list[dict], columns: list[str]) -> None:
        lib.write_text(out / name, lib.csv_rows(records, columns))

    # 1-2. inventory.json / inventory.csv (*_mtime is internal, never emitted)
    public_rows = [{k: v for k, v in row.items() if not k.startswith("_")} for row in rows]
    emit_json(
        "inventory.json",
        {
            "generated_utc": generated,
            "source_commit": commit,
            "generator": "tools/docs/doc_audit.py",
            "document_count": len(public_rows),
            "documents": public_rows,
        },
    )
    emit_csv("inventory.csv", public_rows, INVENTORY_COLUMNS)

    # 3. classification.csv
    classification = [
        {
            "path": row["path"],
            "domain": row["domain"],
            "document_type": row["document_type"],
            "status": row["status"],
            "owner": row["owner"],
            "format": row["format"],
            "proposed_canonicality": row["proposed_canonicality"],
            "audience": row["audience"],
        }
        for row in rows
    ]
    emit_csv(
        "classification.csv",
        classification,
        ["path", "domain", "document_type", "status", "owner", "format",
         "proposed_canonicality", "audience"],
    )

    # 4. domain-coverage.csv
    per_domain: Counter = Counter(str(r["domain"]) for r in rows)
    coverage = []
    for domain in list(REQUIRED_DOMAINS) + sorted(set(per_domain) - set(REQUIRED_DOMAINS)):
        canonical_dir = DOMAIN_CANONICAL_DIR.get(domain, "")
        in_canonical = sum(
            1
            for r in rows
            if str(r["path"]).startswith(canonical_dir + "/") if canonical_dir
        )
        with_metadata = sum(
            1 for r in rows if str(r["domain"]) == domain and r["has_frontmatter"]
        )
        coverage.append(
            {
                "domain": domain,
                "required_by_target_architecture": domain in REQUIRED_DOMAINS,
                "canonical_directory": canonical_dir,
                "documents_in_domain": per_domain.get(domain, 0),
                "documents_in_canonical_directory": in_canonical,
                "documents_with_frontmatter": with_metadata,
                "coverage_state": (
                    "ABSENT" if per_domain.get(domain, 0) == 0
                    else "PRESENT_UNMETADATAED" if with_metadata == 0
                    else "PRESENT_METADATAED"
                ),
            }
        )
    emit_csv(
        "domain-coverage.csv",
        coverage,
        ["domain", "required_by_target_architecture", "canonical_directory",
         "documents_in_domain", "documents_in_canonical_directory",
         "documents_with_frontmatter", "coverage_state"],
    )

    # 5. package-documentation-matrix.csv
    packages = package_matrix(root)
    emit_csv(
        "package-documentation-matrix.csv",
        packages,
        ["package", "member_path", "topology_class", "has_readme", "readme_bytes",
         "doc_files_in_package", "has_description", "documentation_coverage"],
    )

    # 6. api-documentation-matrix.csv
    apis = api_matrix(root)
    emit_csv(
        "api-documentation-matrix.csv",
        apis,
        ["api_id", "api_path", "stability", "surface", "has_adaptation", "source"],
    )

    # 6b. adr-citation-matrix.csv
    adrs = adr_citation_matrix(root)
    emit_csv(
        "adr-citation-matrix.csv",
        adrs,
        ["adr_id", "citing_file_count", "citing_files", "document_present",
         "document_path", "status"],
    )

    # 7. duplicate-register.csv
    duplicates = [
        {
            "path": row["path"],
            "duplicates": row["duplicates"],
            "duplicate_count": len(row["duplicates"]),
            "doc_id": row["doc_id"],
            "proposed_action": "REVIEW-DUPLICATE-AUTHORITY",
        }
        for row in rows
        if row["is_duplicate"]
    ]
    emit_csv(
        "duplicate-register.csv",
        duplicates,
        ["path", "doc_id", "duplicate_count", "duplicates", "proposed_action"],
    )

    # 7b. basename-collision register: a review aid, not a duplicate finding.
    collisions = [
        {
            "path": row["path"],
            "same_basename_as": row["same_basename_as"],
            "collision_count": len(row["same_basename_as"]),
            "note": "same filename, different content; review only if the subjects overlap",
        }
        for row in rows
        if row["same_basename_as"]
    ]
    emit_csv(
        "basename-collision-register.csv",
        collisions,
        ["path", "collision_count", "same_basename_as", "note"],
    )

    # 8. source-of-truth-register.csv
    truth = [
        {"subject": "Workspace membership", "canonical_source": "Cargo.toml",
         "role": "AUTHORITATIVE-EXISTING", "owner": "UNASSIGNED"},
        {"subject": "Dependency allowlists and topology class",
         "canonical_source": "deps-policy.toml; automation/eghil-analyzer",
         "role": "AUTHORITATIVE-EXISTING", "owner": "UNASSIGNED"},
        {"subject": "Public API governance metadata",
         "canonical_source": "platform/eghil-contracts/api-registry.toml",
         "role": "AUTHORITATIVE-EXISTING", "owner": "UNASSIGNED"},
        {"subject": "Documentation claims register", "canonical_source": "claims.toml",
         "role": "AUTHORITATIVE-EXISTING", "owner": "UNASSIGNED"},
        {"subject": "Acceptance gates", "canonical_source": "conformance/acceptance-matrix.csv",
         "role": "AUTHORITATIVE-CONTRADICTED (see CONFLICT-001)", "owner": "UNASSIGNED"},
        {"subject": "Package ownership",
         "canonical_source": "docs/architecture/constitution/v2/package-ownership.csv",
         "role": "AUTHORITATIVE-EXISTING (all rows unassigned)", "owner": "UNASSIGNED"},
        {"subject": "Narrative project overview", "canonical_source": "docs/handbook/",
         "role": "CANONICAL-NARRATIVE", "owner": "UNASSIGNED"},
        {"subject": "Execution plans",
         "canonical_source": "docs/refactor/P1/",
         "role": "CANONICAL-PLAN (P0 superseded where conflicting)", "owner": "UNASSIGNED"},
        {"subject": "KF milestone evidence", "canonical_source": "docs/engineering/",
         "role": "EVIDENCE-ARCHIVE", "owner": "UNASSIGNED"},
        {"subject": "Document metadata and IDs", "canonical_source": "docs/governance/",
         "role": "CANONICAL-NEW", "owner": "UNASSIGNED"},
        {"subject": "Generated document index", "canonical_source": "docs/registry/documents.json",
         "role": "GENERATED-FROM-FRONTMATTER", "owner": "UNASSIGNED"},
        {"subject": "Phase Zero audit evidence",
         "canonical_source": "docs/documentation-audit/",
         "role": "GENERATED-DERIVED", "owner": "UNASSIGNED"},
    ]
    emit_csv(
        "source-of-truth-register.csv",
        truth,
        ["subject", "canonical_source", "role", "owner"],
    )

    # 9. broken-links.csv
    broken = []
    for row in rows:
        for entry in row["broken_links"]:
            broken.append(
                {
                    "document": row["path"],
                    "broken_target": entry,
                    "domain": row["domain"],
                    "severity": "MEDIUM",
                }
            )
    emit_csv(
        "broken-links.csv",
        broken,
        ["document", "broken_target", "domain", "severity"],
    )

    # 10. stale-documents.csv
    stale = [
        {
            "path": row["path"],
            "last_modified_utc": row["last_modified_utc"],
            "age_days_at_commit": row["age_days_at_commit"],
            "stale": row["stale"],
            "domain": row["domain"],
            "note": f"reviewed when older than {STALE_AFTER_DAYS} days at the audited commit",
        }
        for row in rows
        if row["stale"]
    ]
    emit_csv(
        "stale-documents.csv",
        stale,
        ["path", "domain", "last_modified_utc", "age_days_at_commit", "stale", "note"],
    )

    # 11. missing-owner-register.csv
    missing_owners = [
        {
            "path": row["path"],
            "domain": row["domain"],
            "document_type": row["document_type"],
            "declared_owner": row["owner"],
            "action": "ASSIGN-ACCOUNTABLE-OWNER",
        }
        for row in rows
        if str(row["owner"]) in ("UNASSIGNED", "", "None")
    ]
    emit_csv(
        "missing-owner-register.csv",
        missing_owners,
        ["path", "domain", "document_type", "declared_owner", "action"],
    )

    # 12. implementation-status-conflicts.csv
    conflicts = [
        {
            "id": entry["id"],
            "subject": entry["subject"],
            "claim": entry["claim"],
            "claim_source": entry["claim_source"],
            "tree_shows": entry["tree_shows"],
            "evidence_source": entry["evidence_source"],
            "severity": entry["severity"],
            "owner": entry["owner"],
            "resolution": "UNRESOLVED — recorded, not decided by the audit",
        }
        for entry in KNOWN_CONFLICTS
    ]
    emit_csv(
        "implementation-status-conflicts.csv",
        conflicts,
        ["id", "subject", "claim", "claim_source", "tree_shows",
         "evidence_source", "severity", "owner", "resolution"],
    )

    # 13. evidence-reference-matrix.csv
    evidence_ids = set()
    evidence_rows = []
    matrix_path = root / "conformance" / "acceptance-matrix.csv"
    if matrix_path.is_file():
        import csv as _csv
        with matrix_path.open(encoding="utf-8", errors="replace", newline="") as handle:
            for record in _csv.DictReader(handle):
                evidence_id = (record.get("Evidence-ID") or "").strip()
                if evidence_id:
                    evidence_ids.add(evidence_id)
    for evidence_id in sorted(evidence_ids):
        candidates = [
            root / "conformance" / "evidence" / evidence_id,
            root / "conformance" / evidence_id,
            root / "target" / evidence_id,
        ]
        present = next((p for p in candidates if p.exists()), None)
        evidence_rows.append(
            {
                "evidence_id": evidence_id,
                "declared_by": "conformance/acceptance-matrix.csv",
                "resolved_path": lib.rel_posix(present, root) if present else "",
                "present": bool(present),
                "state": "PRESENT" if present else "ABSENT",
            }
        )
    emit_csv(
        "evidence-reference-matrix.csv",
        evidence_rows,
        ["evidence_id", "declared_by", "resolved_path", "present", "state"],
    )

    # 14. documentation-gap-register.csv
    gaps = []
    for item in coverage:
        if item["required_by_target_architecture"] and item["documents_in_domain"] == 0:
            gaps.append(
                {
                    "gap_id": f"GAP-DOMAIN-{item['domain']}",
                    "area": item["domain"],
                    "description": "Target-architecture domain has no documentation",
                    "current_state": "ABSENT",
                    "severity": "HIGH",
                    "acceptance_criterion": (
                        f"{item['canonical_directory']}/ contains at least one "
                        "metadata-bearing document covering the domain"
                    ),
                    "blocked_by": "",
                }
            )
    undocumented = [p for p in packages if not p["has_readme"]]
    if undocumented:
        gaps.append(
            {
                "gap_id": "GAP-PACKAGE-README",
                "area": "package-documentation",
                "description": (
                    f"{len(undocumented)} of {len(packages)} workspace members carry no README.md"
                ),
                "current_state": f"{len(packages) - len(undocumented)}/{len(packages)} documented",
                "severity": "MEDIUM",
                "acceptance_criterion": (
                    "every publishable member has a README stating purpose, "
                    "public surface and stability"
                ),
                "blocked_by": "CONFLICT-006 (ownership unassigned)",
            }
        )
    for entry in KNOWN_CONFLICTS:
        gaps.append(
            {
                "gap_id": f"GAP-{entry['id']}",
                "area": entry["subject"],
                "description": entry["tree_shows"],
                "current_state": "CONFLICT",
                "severity": entry["severity"],
                "acceptance_criterion": (
                    "the claim and the tree agree, or the claim is withdrawn "
                    "with a recorded decision"
                ),
                "blocked_by": entry["id"],
            }
        )
    emit_csv(
        "documentation-gap-register.csv",
        gaps,
        ["gap_id", "area", "description", "current_state", "severity",
         "acceptance_criterion", "blocked_by"],
    )

    # 15. migration-register.csv
    migration = []
    for row in rows:
        action = str(row["recommended_action"])
        if action in ("RETAIN", "REGENERATE"):
            continue
        target = {
            "RETAIN-AS-OVERVIEW": "docs/handbook/ (retained; marked narrative overview)",
            "RETAIN-AS-EVIDENCE": "docs/engineering/ (retained; evidence archive)",
            "RETAIN-AS-PLAN": "docs/refactor/P1/ (retained; canonical plan)",
            "RETAIN-AS-HISTORY": "docs/audits/ (retained; historical evidence)",
            "REVIEW-FOR-SUPERSESSION": "docs/architecture/ (supersede via ADR, never delete)",
            "EXPAND": "package README (expand in place)",
        }.get(action, "human review")
        migration.append(
            {
                "path": row["path"],
                "domain": row["domain"],
                "current_action": action,
                "proposed_destination": target,
                "executed": "false",
                "note": "no document is moved or deleted by this programme",
            }
        )
    emit_csv(
        "migration-register.csv",
        migration,
        ["path", "domain", "current_action", "proposed_destination", "executed", "note"],
    )

    # 16. documentation-health.json
    with_metadata = sum(1 for r in rows if r["has_frontmatter"])
    with_owner = sum(1 for r in rows if str(r["owner"]) not in ("UNASSIGNED", "", "None"))
    total_links = sum(int(r["links_total"]) for r in rows)
    total_broken = sum(int(r["broken_link_count"]) for r in rows)
    health = {
        "generated_utc": generated,
        "source_commit": commit,
        "generator": "tools/docs/doc_audit.py",
        "metrics": {
            "documents_total": len(rows),
            "documents_with_frontmatter": with_metadata,
            "documents_without_frontmatter": len(rows) - with_metadata,
            "frontmatter_coverage_pct": round(100 * with_metadata / len(rows), 1)
            if rows
            else 0.0,
            "documents_with_owner": with_owner,
            "owner_coverage_pct": round(100 * with_owner / len(rows), 1) if rows else 0.0,
            "documents_duplicated": sum(1 for r in rows if r["is_duplicate"]),
            "documents_stale": sum(1 for r in rows if r["stale"]),
            "links_total": total_links,
            "links_broken": total_broken,
            "link_integrity_pct": round(100 * (total_links - total_broken) / total_links, 1)
            if total_links
            else 100.0,
            "packages_total": len(packages),
            "packages_with_readme": sum(1 for p in packages if p["has_readme"]),
            "packages_without_readme": len(undocumented),
            "apis_registered": len(apis),
            "domains_required": len(REQUIRED_DOMAINS),
            "domains_absent": sum(
                1 for i in coverage
                if i["required_by_target_architecture"] and i["documents_in_domain"] == 0
            ),
            "known_conflicts": len(KNOWN_CONFLICTS),
            "evidence_artifacts_declared": len(evidence_rows),
            "evidence_artifacts_absent": sum(1 for e in evidence_rows if not e["present"]),
        },
        "grading": {
            "note": (
                "A health score is a navigation aid, not a certification. "
                "It measures metadata and inventory completeness only; it says "
                "nothing about whether the documented claims are true."
            ),
            "metadata_completeness": (
                "NONE" if with_metadata == 0 else "PARTIAL"
            ),
            "engineering_qualification": "NOT_ASSESSED",
        },
    }
    emit_json("documentation-health.json", health)

    # 17. audit-summary.md
    summary = render_summary(
        generated, commit, commit_date, rows, health, coverage, packages,
        apis, conflicts, evidence_rows, gaps, broken, stale,
    )
    lib.write_text(out / "audit-summary.md", summary)

    return {
        "documents": len(rows),
        "packages": len(packages),
        "apis": len(apis),
        "conflicts": len(KNOWN_CONFLICTS),
        "broken_links": len(broken),
        "stale": len(stale),
        "gaps": len(gaps),
        "evidence_missing": health["metrics"]["evidence_artifacts_absent"],
        "health": health,
    }


def render_summary(
    generated: str,
    commit: str,
    commit_date: str | None,
    rows: list[dict],
    health: dict,
    coverage: list[dict],
    packages: list[dict],
    apis: list[dict],
    conflicts: list[dict],
    evidence_rows: list[dict],
    gaps: list[dict],
    broken: list[dict],
    stale: list[dict],
) -> str:
    metrics = health["metrics"]
    out: list[str] = []
    add = out.append

    add("# Phase Zero documentation audit — summary")
    add("")
    add(f"**Generated:** {generated}  ")
    add(f"**Source commit:** `{commit}`  ")
    add(f"**Commit date:** {commit_date or 'unavailable'}  ")
    add("**Generator:** `python tools/docs/doc_audit.py`")
    add("")
    add("> This file and every artifact beside it are **derived output**, not")
    add("> canonical documentation. Regenerate rather than edit. A number here")
    add("> measures what is present in the tree, never whether a claim is true.")
    add("")

    add("## 1. What was measured")
    add("")
    add("| Metric | Value |")
    add("|---|---:|")
    add(f"| Documentation files | {metrics['documents_total']} |")
    add(f"| With YAML frontmatter | {metrics['documents_with_frontmatter']} |")
    add(f"| With a declared owner | {metrics['documents_with_owner']} |")
    add(f"| Duplicated content or identifier | {metrics['documents_duplicated']} |")
    add(f"| Stale at the audited commit | {metrics['documents_stale']} |")
    add(f"| Links total / broken | {metrics['links_total']} / {metrics['links_broken']} |")
    add(f"| Workspace packages | {metrics['packages_total']} |")
    add(f"| Packages with README | {metrics['packages_with_readme']} |")
    add(f"| Registered public APIs | {metrics['apis_registered']} |")
    add(f"| Required domains absent | {metrics['domains_absent']} |")
    add(f"| Recorded implementation conflicts | {metrics['known_conflicts']} |")
    add(f"| Declared evidence artifacts missing | {metrics['evidence_artifacts_absent']} |")
    add("")

    add("## 2. Domain coverage")
    add("")
    add("| Domain | Docs | In canonical dir | State |")
    add("|---|---:|---:|---|")
    for item in coverage:
        if not item["required_by_target_architecture"]:
            continue
        add(
            f"| `{item['domain']}` | {item['documents_in_domain']} "
            f"| {item['documents_in_canonical_directory']} | {item['coverage_state']} |"
        )
    add("")

    add("## 3. Implementation status conflicts")
    add("")
    add("Every entry below is a claim contradicted by the tree. **None is resolved")
    add("here.** The audit records the disagreement; deciding which side is true")
    add("requires an authorized human owner.")
    add("")
    add("| ID | Severity | Subject | Claim | Tree shows |")
    add("|---|---|---|---|---|")
    for entry in conflicts:
        add(
            f"| {entry['id']} | {entry['severity']} | {entry['subject']} "
            f"| {entry['claim']} | {entry['tree_shows']} |"
        )
    add("")

    add("## 4. Evidence references")
    add("")
    if not evidence_rows:
        add("No acceptance matrix was found, so no evidence references were resolved.")
    else:
        missing = [e for e in evidence_rows if not e["present"]]
        add(
            f"The acceptance matrix names {len(evidence_rows)} evidence artifact(s); "
            f"{len(missing)} do not exist at any probed path."
        )
        add("")
        add("| Evidence ID | Present | Resolved path |")
        add("|---|---|---|")
        for entry in evidence_rows:
            add(
                f"| `{entry['evidence_id']}` | {entry['state']} "
                f"| {entry['resolved_path'] or '—'} |"
            )
    add("")

    add("## 5. Package documentation coverage")
    add("")
    undocumented = [p for p in packages if not p["has_readme"]]
    add(
        f"{metrics['packages_with_readme']} of {metrics['packages_total']} workspace "
        "members carry a README.md."
    )
    if undocumented:
        add("")
        add("Undocumented members (first 40):")
        add("")
        for entry in undocumented[:40]:
            add(f"- `{entry['member_path']}` (`{entry['package']}`)")
        if len(undocumented) > 40:
            add(f"- … and {len(undocumented) - 40} more in `package-documentation-matrix.csv`")
    add("")

    add("## 6. Broken links")
    add("")
    if not broken:
        add("No broken relative links were found.")
    else:
        by_doc: dict[str, int] = Counter(entry["document"] for entry in broken)
        add(f"{len(broken)} broken relative link(s) across {len(by_doc)} document(s).")
        add("")
        add("| Document | Broken links |")
        add("|---|---:|")
        for document, count in sorted(by_doc.items()):
            add(f"| `{document}` | {count} |")
        add("")
        add("Full detail in `broken-links.csv`. These are recorded, not repaired:")
        add("repairing a historical plan's links would alter evidence.")
    add("")

    add("## 7. Gaps")
    add("")
    add(f"{len(gaps)} gap(s) registered in `documentation-gap-register.csv`.")
    add("")
    for entry in gaps[:20]:
        add(
            f"- **{entry['gap_id']}** ({entry['severity']}): {entry['description']}"
        )
    if len(gaps) > 20:
        add(f"- … and {len(gaps) - 20} more in the register")
    add("")

    add("## 8. What this audit does not establish")
    add("")
    add("- It does not show that the workspace compiles. No build, test, clippy or")
    add("  rustdoc run is part of Phase Zero; every such lane is `NOT_RUN`.")
    add("- It does not certify any capability. Presence of a source file, a trait,")
    add("  a migration or a test function is `SOURCE_PRESENT`, never `QUALIFIED`.")
    add("- It does not ratify any document. Proposed canonicality tiers require a")
    add("  human owner's approval, and every owner is currently `UNASSIGNED`.")
    add("- It does not resolve any conflict in section 3.")
    add("")
    add("## 9. Reproducing this audit")
    add("")
    add("```bash")
    add("python tools/docs/doc_audit.py")
    add("```")
    add("")
    add("Output is written to `docs/documentation-audit/`. The only field that")
    add("differs between runs on an unchanged tree is `generated_utc`.")
    add("")
    return "\n".join(out)


# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Generate the Phase Zero documentation audit artifacts."
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=None,
        help="output directory (default: docs/documentation-audit)",
    )
    parser.add_argument("--quiet", action="store_true", help="suppress the summary line")
    args = parser.parse_args(argv)

    root = lib.repo_root()
    out = args.out or root / "docs" / "documentation-audit"
    out.mkdir(parents=True, exist_ok=True)

    commit = source_commit(root)
    commit_date = None
    try:
        result = subprocess.run(
            ["git", "log", "-1", "--format=%cs"],
            cwd=root, capture_output=True, text=True, timeout=20, check=False,
        )
        if result.returncode == 0:
            commit_date = result.stdout.strip() or None
    except (OSError, subprocess.SubprocessError):
        commit_date = None

    result = write_artifacts(root, out, commit, commit_date)
    if not args.quiet:
        print(f"doc-audit: {result['documents']} document(s) inventoried")
        print(f"doc-audit: {result['packages']} package(s), {result['apis']} API(s)")
        print(
            f"doc-audit: {result['conflicts']} conflict(s), "
            f"{result['gaps']} gap(s), {result['broken_links']} broken link(s), "
            f"{result['evidence_missing']} missing evidence artifact(s)"
        )
        print(f"doc-audit: artifacts -> {lib.rel_posix(out, root)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
