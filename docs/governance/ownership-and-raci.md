---
doc_id: EGHIL-GOV-008
title: Ownership and RACI
document_type: governance
domain: governance

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - executive

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs: []
related_specs: []
related_packages: []
related_requirements: []
related_tests: []
related_evidence:
  - docs/architecture/constitution/v2/package-ownership.csv
  - docs/documentation-audit/missing-owner-register.csv
related_releases: []

review_cycle: on-change
---

# Ownership and RACI

Who is accountable for what. **Every owner in this repository is currently
`UNASSIGNED`.** This page defines the roles; assigning them is a human decision
this programme cannot make.

## 1. The standing gap

| Source | Rows | Assigned |
|---|---|---|
| `docs/architecture/constitution/v2/package-ownership.csv` | 79 packages | 0 (`owner_approval_state: NOT_APPROVED`) |
| Documents with declared owner | 253 | 0 |

`ARCHITECTURE_CONSTITUTION.md` principle **A-01** requires "one accountable
owner per capability". The repository has zero. That is a governance finding,
not a documentation defect, and it is recorded as `CONFLICT-006`.

**`UNASSIGNED` is the correct value.** Writing a plausible team name into the
field would convert a visible gap into an invisible lie, and the first person
to rely on it would be relying on nothing.

## 2. RACI definitions

| Letter | Meaning | Test |
|---|---|---|
| **R** — Responsible | Does the work | "Who writes it?" |
| **A** — Accountable | Owns the outcome; the single sign-off | "Who is answerable if it is wrong?" |
| **C** — Consulted | Input required before the decision | "Who must be asked?" |
| **I** — Informed | Told after the decision | "Who must be told?" |

Exactly **one A** per item. Two accountable owners is zero accountable owners.

## 3. Roles

| Role | Accountable for |
|---|---|
| **Kernel architect** | `crates/kernel`, `platform/eghil-core`, `eghil-context`, `eghil-contracts`; layer dependency rules |
| **Runtime architect** | `crates/runtime`, `eghil-engine`, `eghil-application-host`, `eghil-lifecycle`; execution and activation semantics |
| **Platform services architect** | `crates/platform-services`, `eghil-jobs`, `eghil-events`, `eghil-scheduler`, `eghil-transaction` |
| **Data architect** | `crates/adapters`, `database/`, `eghil-entities`, `eghil-query`; PostgreSQL and MySQL independently |
| **Security architect** | `eghil-identity`, `eghil-scopes`, `eghil-policies`, `eghil-integrity`, `eghil-elevation`, `trust/` |
| **Control-plane architect** | `crates/control`, `eghil-runtime-control`, `eghil-deployment` |
| **Release engineer** | `crates/release`, `crates/build`, `install/`, `specs/release/`, `xtask/src/{fuse,dist,sbom,provenance}.rs` |
| **Developer experience engineer** | `framework/eghil`, `tooling/eghil-cli`, `tooling/eghil-templates`, `docs/developer-guide/` |
| **QA architect** | `conformance/`, `xtask/src/{matrix,evidence,gate_evidence}.rs`, `docs/quality/` |
| **SRE architect** | `runbooks/`, `docs/operations/`, deployment and recovery procedures |
| **Documentation architect** | `docs/governance/`, `docs/registry/`, `docs/templates/`, `tools/docs/` |
| **Security officer** | `SECURITY.md`, vulnerability handling, incident response |
| **Engineering director** | Architecture ratification, risk acceptance, release approval |

## 4. RACI matrix

`R` does the work, `A` signs, `C` must be consulted, `I` is notified. `—` means
not involved.

| Activity | Kernel | Runtime | Platform | Data | Security | Control | Release | DX | QA | SRE | Docs | Dir |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Kernel layer specification | R/A | C | C | — | C | — | — | I | C | — | I | I |
| Runtime/activation design | C | R/A | C | I | C | C | — | I | C | C | I | I |
| Subsystem specification | C | C | R | I | C | — | — | I | C | I | A | I |
| Public API change | C | C | C | C | C | — | I | R/A | I | — | I | I |
| Database schema change | — | — | C | R/A | C | — | — | I | C | C | I | I |
| ADR | C | C | C | C | C | C | C | C | — | C | R | A |
| Security control | C | C | C | C | R/A | C | C | — | C | C | I | I |
| Production readiness | C | C | C | C | C | C | C | — | R | C | I | A |
| Release approval | — | — | — | — | C | C | R | I | C | I | I | A |
| Runbook | I | C | C | C | C | C | I | — | I | R/A | I | I |
| Documentation domain | I | I | I | I | I | I | I | I | I | I | R/A | I |
| Governance change | C | C | C | C | C | C | C | C | C | C | R | A |

Read a row as: *"for this activity, the Docs role does the work and the
Engineering director signs."*

## 5. Assignment procedure

To convert an `UNASSIGNED` to a real owner:

1. A named person accepts the role in writing.
2. Record `owner` in the document frontmatter and `accountable_owner` +
   `owner_approved_by` + `owner_approved_at` in
   `package-ownership.csv`.
3. Set `owner_approval_state: APPROVED`.
4. Record the decision reference.
5. Re-run `python tools/docs/check_coverage.py` — the owner-coverage metric
   should move.

Setting the field without steps 1–3 is exactly the fabrication this governance
forbids.

## 6. Escalation when no owner exists

An owned decision with no owner is `BLOCKED`. State it that way:

```markdown
**Status:** BLOCKED — requires an accountable owner for `eghil-tenancy`.
No owner is assigned (see `package-ownership.csv`).
```

This is a complete, honest statement. "The tenant architect will confirm" is
not, because there is no tenant architect.

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Initial RACI at commit `7bf91e3`; all owners `UNASSIGNED` |
