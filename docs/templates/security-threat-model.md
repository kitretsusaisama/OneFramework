---
doc_id: KELSON-TPL-013
title: Security Threat Model Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - security
  - architecture
  - engineering
  - auditor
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

# Security Threat Model Template

A threat model enumerates what an attacker could take or break, where the trust
boundaries are, how an adversary would actually proceed, and which control stops
each step. It is written before the system is attacked so that the controls are
designed rather than discovered.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Scope and system description

| Field | Value |
|---|---|
| System modelled | {{PLACEHOLDER}} |
| Packages in scope | {{PLACEHOLDER}} |
| Deployed where | {{PLACEHOLDER}} |
| Modelled at | commit {{PLACEHOLDER}} |
| Model owner | {{PLACEHOLDER}} |
| Review cadence | {{PLACEHOLDER}} |

## 2. Assets

What is worth attacking. Rank by the consequence of loss, not by how interesting
it is to protect.

| Asset | Why an attacker wants it | Impact if lost | Owner |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 3. Trust boundaries

| Boundary | Between | Crossed by | Authenticated how | Authorized how |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

```mermaid
flowchart LR
    subgraph untrusted[Untrusted]
        u[{{actor}}]
    end
    subgraph trusted[Trusted]
        t[{{component}}]
    end
    u -->|boundary: {{name}}| t
```

Every boundary is a place where a control must exist. A boundary with no control
is a finding, not a diagram detail.

## 4. Adversary model

| Adversary | Capability | Motivation | Access assumed | Out of scope |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

State explicitly what is *not* defended against — insider with database access,
compromised build toolchain, physical access — so that the model's silence is not
mistaken for coverage.

## 5. STRIDE analysis

One subsection per trust boundary.

### Boundary — {{boundary name}}

| STRIDE class | Threat | Affected asset | Control | Residual risk | Verified |
|---|---|---|---|---|---|
| Spoofing | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `SEC-NNNN` | {{PLACEHOLDER}} | `{{evidence_term}}` |
| Tampering | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `SEC-NNNN` | {{PLACEHOLDER}} | `{{evidence_term}}` |
| Repudiation | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `SEC-NNNN` | {{PLACEHOLDER}} | `{{evidence_term}}` |
| Information disclosure | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `SEC-NNNN` | {{PLACEHOLDER}} | `{{evidence_term}}` |
| Denial of service | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `SEC-NNNN` | {{PLACEHOLDER}} | `{{evidence_term}}` |
| Elevation of privilege | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `SEC-NNNN` | {{PLACEHOLDER}} | `{{evidence_term}}` |

Repeat per boundary. A boundary analysed for only one STRIDE class is
half-analysed.

## 6. Attack trees

### Attack — {{objective}}

```mermaid
flowchart TD
    goal["{{attacker objective}}"] --> pathA["{{step}}"]
    goal --> pathB["{{step}}"]
    pathA --> leaf["{{enabling condition}}"]
```

| Step | Control that blocks it | Control status | If the control fails |
|---|---|---|---|
| {{PLACEHOLDER}} | `SEC-NNNN` | present / absent / unverified | {{PLACEHOLDER}} |

An attack tree is useful only when each leaf names a control or admits there is
none.

## 7. Controls

| Control | Kind | Protects | Implemented at | Evidence | Residual gap |
|---|---|---|---|---|---|
| `SEC-NNNN` | preventive / detective / corrective | {{PLACEHOLDER}} | `{{path}}` | `{{evidence_term}}` | {{PLACEHOLDER}} |

Record the evidence term honestly. A control implemented but never exercised is
`SOURCE_PRESENT`, not `SECURITY_PASS`.

## 8. Residual risk

| Risk | Likelihood | Impact | Accepted by | Acceptance reference | Review by |
|---|---|---|---|---|---|
| {{PLACEHOLDER}} | high / medium / low | high / medium / low | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Risk accepted by nobody is risk assumed silently by everyone.

## 9. Verification

| Claim | Test or scan | Evidence term | Commit | Result |
|---|---|---|---|---|
| {{PLACEHOLDER}} | `SEC-NNNN` / `TEST-NNNN` | `{{evidence_term}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 10. Open findings

| Finding | Severity | Status | Owner | Target |
|---|---|---|---|---|
| {{PLACEHOLDER}} | critical / high / medium / low | open / mitigated / accepted | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
