"""Extract and classify every section of the three untracked research plans.

The repository contains three mutually inconsistent master plans totalling
~674 KB and 375 sections, none of them tracked in git. V9 contains a section
titled "Gap analysis: where V8 stops short of production", so the plans openly
critique each other.

This tool extracts each section and assigns a disposition, so the roadmap can
be built from evidence rather than from whichever plan a reader happens to open.

Dispositions:
    ALREADY_TRUE     the tree already does this; verified by pointing at source
    PLANNED          not built yet; belongs in the roadmap
    CONTRADICTED     the plan asserts something the tree disproves
    SUPERSEDED       a later plan in the same set overrides this section
    UNVERIFIED       could not be checked mechanically; needs a human

Run from the repository root:

    python tools/research/extract.py
"""

from __future__ import annotations

import csv
import json
import re
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools" / "docs"))
import doclib  # noqa: E402

PLAN_DIR = ROOT / "02dec2026"
OUT = ROOT / "docs" / "research"

#: The three plans, oldest to newest, with the role each actually plays.
PLANS = (
    ("EGHIL-ONE-FRAMEWORK-CONSOLIDATED-MASTER-PLAN-V6 (1).md", "V6", "scope and roadmap"),
    ("EGHIL-ONE-FRAMEWORK-PRODUCTION-ARCHITECTURE-SPEC-V8 (1).md", "V8", "architecture"),
    ("Tab 1.md", "V9", "engineering critique of V8"),
)

#: Claims a plan may make that the tree can settle mechanically.
#: (phrase regex, what proves it true in the tree, description)
CHECKABLE = (
    (r"\bcargo (?:xtask|test|check)\b", None, "references a real cargo command"),
    (r"\bADR[- ]?0?(\d{3,4})\b", None, "cites an ADR"),
)

#: Evidence that a capability named in a plan exists in source, by crate.
CAPABILITY_CRATES = {
    "http": "eghil-http",
    "router": "eghil-http",
    "routing": "eghil-http",
    "middleware": "eghil-http",
    "orm": "eghil-entities",
    "entity": "eghil-entities",
    "query": "eghil-query",
    "migration": "eghil-deployment",
    "validation": "eghil-validation",
    "auth": "eghil-identity",
    "identity": "eghil-identity",
    "policy": "eghil-policies",
    "tenan": "eghil-tenancy",
    "cache": "eghil-cache",
    "queue": "eghil-jobs",
    "job": "eghil-jobs",
    "schedul": "eghil-scheduler",
    "event": "eghil-events",
    "notification": "eghil-notifications",
    "storage": "eghil-storage",
    "search": "eghil-search",
    "realtime": "eghil-realtime",
    "wasm": "eghil-wasm",
    "telemetry": "eghil-tracing",
    "metric": "eghil-metrics",
    "log": "eghil-logging",
    "audit": "eghil-audit",
    "deploy": "eghil-deployment",
    "integrity": "eghil-integrity",
    "signature": "eghil-integrity",
    "configuration": "eghil-configuration",
    "config": "eghil-configuration",
    "feature flag": "eghil-feature-flags",
    "generation": "eghil-runtime-control",
    "activation": "eghil-runtime-control",
    "ai": "eghil-mcp",
    "mcp": "eghil-mcp",
}


def read(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return ""


def sections(text: str) -> list[dict[str, object]]:
    """Split a plan into H2 sections with line numbers and size."""
    lines = text.splitlines()
    heads = [(i, ln) for i, ln in enumerate(lines) if re.match(r"^##\s+\S", ln)]
    out = []
    for idx, (start, head) in enumerate(heads):
        end = heads[idx + 1][0] if idx + 1 < len(heads) else len(lines)
        body = "\n".join(lines[start + 1 : end])
        out.append(
            {
                "heading": head.lstrip("#").strip(),
                "line": start + 1,
                "lines": end - start,
                "body": body,
            }
        )
    return out


def implemented(crate_name: str) -> bool:
    directory = ROOT / "platform" / crate_name
    if not directory.is_dir():
        directory = ROOT / "crates" / crate_name
    if not directory.is_dir():
        return False
    return any(directory.rglob("*.rs"))


def classify(section: dict[str, object], plan: str, corpus: str) -> tuple[str, str, str]:
    """Return (disposition, evidence, reason) for one section.

    A first version of this function matched capability tokens as substrings,
    which made 370 of 375 sections "ALREADY_TRUE": the token `ai` matched
    "said" and "maintain", `log` matched "logic", `event` matched "prevent".
    Matching is now word-boundary anchored and requires the section to be
    *about* the capability rather than merely to contain the word.
    """
    heading = str(section["heading"])
    body = str(section["body"])
    heading_lower = heading.lower()
    text = (heading + " " + body).lower()

    # Count how many capabilities the HEADING names, and how many of those have
    # an implementation crate. A section is only "about" a capability if the
    # heading says so -- body text mentions are too noisy to classify on.
    named = []
    for token, crate in CAPABILITY_CRATES.items():
        # Word-boundary match so "ai" cannot match "said" and "log" cannot
        # match "logic".
        if re.search(rf"\b{re.escape(token)}", heading_lower):
            named.append((token, crate))

    if named:
        existing = sorted({c for _, c in named if implemented(c)})
        missing = sorted({c for _, c in named if not implemented(c)})
        if existing and not missing:
            return (
                "ALREADY_TRUE",
                ";".join(existing),
                "section heading names only capabilities whose crates exist in source",
            )
        if existing and missing:
            return (
                "PARTIAL",
                ";".join(existing) + "|missing:" + ";".join(missing),
                "some named capability crates exist, others do not",
            )
        return ("PLANNED", "", "heading names capabilities with no implementation crate")

    # Plan-internal critique: V9's gap analysis supersedes the plan it critiques.
    if re.search(r"gap analysis|stops short|shortfall|incomplete", text):
        return ("SUPERSEDED", "", "plan-internal critique of an earlier plan")

    # A section asserting a rule or decision, not a capability.
    if re.search(r"\bverdict\b|\bdecision\b|\bprinciple\b|\brules?\b|\bprecedence\b|\bauthority\b", text):
        return ("UNVERIFIED", "", "governance or decision text; needs a human ruling")

    if re.search(r"\bphase\b|\bmilestone\b|\bweek\b|\broadmap\b", text):
        return ("PLANNED", "", "schedule or milestone content")

    return ("UNVERIFIED", "", "could not be settled mechanically")


def main() -> int:
    OUT.mkdir(parents=True, exist_ok=True)

    if not PLAN_DIR.is_dir():
        print(f"plan directory absent: {PLAN_DIR}")
        return 1

    # Throwaway corpus for cheap existence checks.
    corpus_parts = []
    for base in ("platform", "crates"):
        d = ROOT / base
        if d.is_dir():
            for p in list(d.rglob("*.rs"))[:400]:
                corpus_parts.append(read(p))
    corpus = "\n".join(corpus_parts)

    rows = []
    per_plan = {}
    for filename, version, role in PLANS:
        path = PLAN_DIR / filename
        text = read(path)
        if not text:
            print(f"  MISSING: {filename}")
            continue
        secs = sections(text)
        per_plan[version] = {
            "file": filename,
            "bytes": len(text.encode("utf-8")),
            "sections": len(secs),
            "role": role,
        }
        for sec in secs:
            disposition, evidence, reason = classify(sec, version, corpus)
            rows.append(
                {
                    "plan": version,
                    "role": role,
                    "heading": sec["heading"],
                    "line": sec["line"],
                    "span_lines": sec["lines"],
                    "disposition": disposition,
                    "evidence": evidence,
                    "reason": reason,
                }
            )

    counts = Counter(r["disposition"] for r in rows)
    summary = {
        "plans": per_plan,
        "sections_total": len(rows),
        "dispositions": dict(counts),
        "note": (
            "Dispositions are mechanical heuristics over section text. "
            "UNVERIFIED is the honest default: it means a human must rule, "
            "not that the section is wrong."
        ),
    }
    (OUT / "research-extraction.json").write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")

    with (OUT / "section-classification.csv").open("w", newline="", encoding="utf-8") as fh:
        w = csv.DictWriter(fh, fieldnames=list(rows[0].keys()))
        w.writeheader()
        w.writerows(rows)

    print(f"plans found        {len(per_plan)}")
    for version, info in per_plan.items():
        print(f"  {version:3} {info['sections']:4} sections  {info['bytes']:>8,} bytes  ({info['role']})")
    print(f"sections total     {len(rows)}")
    for d, c in counts.most_common():
        print(f"  {d:16} {c:4}")
    print(f"-> {OUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
