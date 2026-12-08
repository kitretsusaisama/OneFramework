---
doc_id: KELSON-TPL-031
title: Documentation Templates
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - engineering
  - architecture
  - quality
  - product
classification: internal
created: 2026-12-08
updated: 2026-12-08
source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d
related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence: []
related_releases: []
review_cycle: on-change
---

# Documentation Templates

The 30 reusable document templates for the KELSON documentation programme. Each
file is a blank form: it supplies the structure, the required sections and the
evidence discipline for one document type. A template is copied into a domain
directory, given a new identifier, and filled in; it is never published from
`docs/templates/`.

## Unresolved markers

Every template here carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an
author must supply a value), `TBD` (not yet decided), `TODO` (known work owed on
the document) and `FIXME` (content known to be wrong). All four must be removed
from a document before its `status` becomes `APPROVED` or `PUBLISHED`.

`tools/docs/validate_metadata.py` fails a governed document that still carries one
of these markers at those statuses. `docs/templates/` is exempt from that check,
and only from that check: a template is the blank form, so the markers are the
content. Every other rule in
[the metadata schema](../governance/document-metadata-schema.md) still applies to
the files in this directory.

## 1. Using a template

1. Copy the template to the canonical directory for its domain — see §4 of
   [the metadata schema](../governance/document-metadata-schema.md).
2. Allocate a new `doc_id` under that domain's token, following
   [the identifier registry](../governance/document-id-registry.md). Identifiers
   are never reused and never renumbered.
3. Set `document_type` to the real type (not `template`), `status: DRAFT`, and
   keep `owner: UNASSIGNED` until a named person accepts accountability.
4. Replace every `{{PLACEHOLDER}}`. Delete sections that do not apply rather than
   leaving them empty — an empty section reads as an unmade decision.
5. Record the document's actual `status` and `implementation_status` separately.
   A published document may describe a capability that is only `PROPOSED`.

## 2. Authoring rules that apply to every template

| Rule | Source |
|---|---|
| Frontmatter uses only the strict YAML subset: scalars, block lists, `[]` | [metadata schema §1](../governance/document-metadata-schema.md) |
| Exactly one `H1`, matching `title`, no trailing punctuation | [documentation standard §2](../governance/documentation-standard.md) |
| Short lead before the body; numbered `H2` sections for long pages | [documentation standard §2](../governance/documentation-standard.md) |
| Claims carry a source reference or an evidence tag | [evidence vocabulary](../governance/evidence-vocabulary.md) |
| Revision history table last | [documentation standard §2](../governance/documentation-standard.md) |
| Identifiers are permanent once allocated | [identifier registry §3](../governance/document-id-registry.md) |

## 3. Template index

| # | Template | ID | Use this when |
|---|---|---|---|
| 1 | [project-charter.md](project-charter.md) | `KELSON-TPL-001` | You need authority and a written scope boundary before significant engineering starts. |
| 2 | [product-requirements.md](product-requirements.md) | `KELSON-TPL-002` | You are stating user needs, personas and capabilities before a solution is chosen. |
| 3 | [system-requirements.md](system-requirements.md) | `KELSON-TPL-003` | You are turning product intent into numbered, verifiable engineering requirements. |
| 4 | [architecture-overview.md](architecture-overview.md) | `KELSON-TPL-004` | A reader needs the system's context, containers, components and deployment in one page. |
| 5 | [architecture-decision-record.md](architecture-decision-record.md) | `KELSON-TPL-005` | One architectural decision is being taken and its alternatives must be recorded as they were weighed. |
| 6 | [request-for-comments.md](request-for-comments.md) | `KELSON-TPL-006` | You want structured objection to a cross-cutting proposal before committing to it. |
| 7 | [high-level-design.md](high-level-design.md) | `KELSON-TPL-007` | Boundaries, responsibilities and interfaces are being fixed ahead of implementation. |
| 8 | [low-level-design.md](low-level-design.md) | `KELSON-TPL-008` | One component's types, state, algorithms and error paths need specifying precisely. |
| 9 | [subsystem-specification.md](subsystem-specification.md) | `KELSON-TPL-009` | A subsystem needs its complete engineering contract in a single document. |
| 10 | [kernel-layer-specification.md](kernel-layer-specification.md) | `KELSON-TPL-010` | A foundation layer needs its surface and dependency boundaries written down and enforced. |
| 11 | [api-specification.md](api-specification.md) | `KELSON-TPL-011` | A public surface needs a stability tier, contracts, errors and a deprecation policy. |
| 12 | [database-specification.md](database-specification.md) | `KELSON-TPL-012` | A persisted model needs ownership, isolation, migration, retention and recovery rules. |
| 13 | [security-threat-model.md](security-threat-model.md) | `KELSON-TPL-013` | You need assets, trust boundaries, adversaries and per-boundary STRIDE analysis on record. |
| 14 | [test-plan.md](test-plan.md) | `KELSON-TPL-014` | You are planning what will be verified, how and in which environment, before running it. |
| 15 | [test-report.md](test-report.md) | `KELSON-TPL-015` | You are recording what actually executed, against which commit, including what did not run. |
| 16 | [qualification-report.md](qualification-report.md) | `KELSON-TPL-016` | A capability must be judged against its own acceptance criteria to support a `QUALIFIED` claim. |
| 17 | [implementation-report.md](implementation-report.md) | `KELSON-TPL-017` | An increment is finished and its claims, evidence and deviations must be recorded. |
| 18 | [audit-report.md](audit-report.md) | `KELSON-TPL-018` | A subject is being assessed against a standard and findings must be issued with severities. |
| 19 | [benchmark-report.md](benchmark-report.md) | `KELSON-TPL-019` | A performance number must be recorded with its harness, hardware, dataset and variance. |
| 20 | [deployment-guide.md](deployment-guide.md) | `KELSON-TPL-020` | An operator must go from a known state to a verified deployment, and back out if needed. |
| 21 | [runbook.md](runbook.md) | `KELSON-TPL-021` | An on-call engineer needs a procedure executed under time pressure, with escalation named. |
| 22 | [incident-report.md](incident-report.md) | `KELSON-TPL-022` | A disruption has occurred and the factual record, timeline and impact must be captured. |
| 23 | [postmortem.md](postmortem.md) | `KELSON-TPL-023` | An incident is over and systemic causes and actions must be established blamelessly. |
| 24 | [release-notes.md](release-notes.md) | `KELSON-TPL-024` | A release needs to tell consumers what changed, what breaks and what they must do. |
| 25 | [migration-guide.md](migration-guide.md) | `KELSON-TPL-025` | A consumer must move between versions, schemas or platforms, with a rollback path. |
| 26 | [package-readme.md](package-readme.md) | `KELSON-TPL-026` | A crate or package needs a front page covering purpose, install, quickstart and guarantees. |
| 27 | [developer-tutorial.md](developer-tutorial.md) | `KELSON-TPL-027` | You are teaching one skill by making the reader run a sequence of steps that build to a result. |
| 28 | [troubleshooting-guide.md](troubleshooting-guide.md) | `KELSON-TPL-028` | A reader has a symptom and needs to work back from it to a cause and a fix. |
| 29 | [compatibility-record.md](compatibility-record.md) | `KELSON-TPL-029` | Support must know which versions of which things work together, and which were verified. |
| 30 | [enterprise-assurance-report.md](enterprise-assurance-report.md) | `KELSON-TPL-030` | An external reader needs control objectives, an evidence index, gaps and a statement of limitations. |

## 4. Choosing between similar templates

| Situation | Use | Not |
|---|---|---|
| A decision is being taken now | architecture-decision-record | request-for-comments |
| A decision has not been proposed yet | request-for-comments | architecture-decision-record |
| The whole subsystem needs a contract | subsystem-specification | kernel-layer-specification |
| A single foundation layer needs a contract | kernel-layer-specification | subsystem-specification |
| Tests are being planned | test-plan | test-report |
| Tests have been executed | test-report | test-plan |
| A capability is being judged against criteria | qualification-report | test-report |
| A release is being described to consumers | release-notes | migration-guide |
| The upgrade procedure itself is being described | migration-guide | release-notes |

## 5. What a template does not do

A template cannot supply an owner, an approval, a decision or a measurement. It
supplies the place where each of those belongs, so that a reader can tell the
difference between a document that is complete and a document that merely looks
complete.

## 6. Adding a new template

When a document type has no template and needs one, add it here rather than
inventing a structure in the document itself. Record the addition:

| Field | Value |
|---|---|
| New template file | {{PLACEHOLDER}} |
| Allocated `doc_id` | `KELSON-TPL-NNN` |
| Document type it serves | {{PLACEHOLDER}} |
| Canonical directory for the filled document | {{PLACEHOLDER}} |
| Sections supplied | {{PLACEHOLDER}} |
| Reviewer of the template | {{PLACEHOLDER}} |

Then, in the same change:

1. Add the file to the §3 index with a one-line "use this when".
2. Extend §4 with any new "use this rather than that" distinction the template
   creates.
3. Update §7 so the allocated identifier range stays accurate.

## 7. Identifier allocation

| Range | Allocated to |
|---|---|
| `KELSON-TPL-001` .. `KELSON-TPL-030` | The 30 templates, in the order of §3 |
| `KELSON-TPL-031` | This index |

New templates take the next free `KELSON-TPL-` identifier. The range is not
reused and not compacted if a template is retired.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template index at commit `7bf91e3` |
