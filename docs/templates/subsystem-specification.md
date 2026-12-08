---
doc_id: KELSON-TPL-009
title: Subsystem Specification Template
document_type: template
domain: governance
status: DRAFT
version: 0.1.0
owner: UNASSIGNED
reviewers: []
audience:
  - engineering
  - architecture
  - security
  - quality
  - operations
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

# Subsystem Specification Template

A subsystem specification is the complete engineering contract for one subsystem:
what it must do, how it is built, what it exposes, what it assumes, how it fails,
and how an auditor could verify all of it. It is the document a new owner reads
instead of the source, and the document a reviewer reads to avoid having to read
the source.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Executive summary and purpose

### Executive summary

Five to eight sentences covering: what the subsystem exists to do, what depends
on it, its current engineering maturity, its most significant risk, and what is
not yet proven about it.

{{PLACEHOLDER}}

### Purpose

| Field | Value |
|---|---|
| Subsystem | {{PLACEHOLDER}} |
| Package | `{{package}}` |
| Accountable owner | {{PLACEHOLDER}} |
| Maturity | `PROPOSED` / `SOURCE_PRESENT` / `IMPLEMENTED` / `INTEGRATED` / `TESTED` / `QUALIFIED` |
| Primary consumers | {{PLACEHOLDER}} |

Maturity vocabulary is defined in
[engineering maturity](../governance/engineering-maturity.md). It is a separate
axis from the document's own `status`.

## 2. Scope and non-goals

### Scope

- {{PLACEHOLDER}}

### Non-goals

| Non-goal | Why excluded | Where it lives instead |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Terminology

| Term | Meaning in this document | Not to be confused with |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 3. Requirements

| ID | Requirement | Source | Verification method |
|---|---|---|---|
| `REQ-NNNN` | The subsystem shall {{PLACEHOLDER}}. | `BR-NNNN` / `CAP-NNNN` | {{PLACEHOLDER}} |

Requirements served directly by this subsystem belong here; requirements it only
supports belong in the parent product requirements.

## 4. Architecture and component model

### Architecture

Positions this subsystem within its layer, the layer rules it must not violate,
and the documented decisions that shape it.

```mermaid
flowchart TD
    caller[{{caller}}] --> sub[{{subsystem}}]
    sub --> dep[{{dependency}}]
```

### Component model

| Component | Responsibility | Visibility | Owner |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | public / internal / private | {{PLACEHOLDER}} |

### Dependency model

| Dependency | Kind | Direction | Permitted by layer rules | Failure behaviour |
|---|---|---|---|---|
| `{{package}}` | workspace / external crate / service / data store | inbound / outbound | yes / no — {{PLACEHOLDER}} | {{PLACEHOLDER}} |

A dependency in the "not permitted" column is a layer violation and must be
recorded as one, not quietly tolerated.

## 5. Interfaces and type definitions

### Public interfaces

| Item | Signature | Stability tier | Contract document |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{signature}}` | stable / experimental / deprecated | `API-NNNN` |

### Internal interfaces

| Item | Consumers | Guarantee |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Type definitions

| Type | Kind | Meaning | Invariants |
|---|---|---|---|
| {{PLACEHOLDER}} | struct / enum / trait / alias / newtype | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Data structures

| Structure | Owner | Persisted | Mutation rules |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no | {{PLACEHOLDER}} |

## 6. State, lifecycle and execution

### State machines

| Machine | States | Terminal states | Transition guarded by |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Lifecycle

| Phase | Trigger | Work performed | Failure means |
|---|---|---|---|
| construction | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| activation | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| running | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| shutdown | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Runtime execution

| Property | Value |
|---|---|
| Execution context | sync / async task / background thread / separate process |
| Entry points | {{PLACEHOLDER}} |
| Ordering guarantees | {{PLACEHOLDER}} |
| Bound on work per call | {{PLACEHOLDER}} |

## 7. Integration contracts

| Counterparty | Contract | Version policy | Compatibility promise | Failure handling |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

State the contract's direction of obligation: what this subsystem guarantees to
the counterparty, and what it requires from them.

## 8. Configuration and feature gates

### Configuration

| Key | Type | Default | Required | Effect |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no | {{PLACEHOLDER}} |

### Feature gates

| Gate | Default state | What it enables | Removal criterion |
|---|---|---|---|
| {{PLACEHOLDER}} | off / on | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

A gate with no removal criterion is a permanent branch, not a feature gate.

## 9. Security and threat model

### Security assumptions

| Assumption | Trusted party | Consequence if false |
|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Threat model

| Threat | STRIDE class | Boundary crossed | Control | Residual risk |
|---|---|---|---|---|
| {{PLACEHOLDER}} | spoofing / tampering / repudiation / information disclosure / denial of service / elevation | {{PLACEHOLDER}} | `SEC-NNNN` | {{PLACEHOLDER}} |

## 10. Concurrency and error semantics

### Concurrency

| Concern | Mechanism | Guarantee | Verified by |
|---|---|---|---|
| Concurrent access | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `TEST-NNNN` |
| Ordering | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `TEST-NNNN` |
| Cancellation | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `TEST-NNNN` |

### Error handling

| Error | Cause | Reported as | Recoverable | Caller obligation |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{type}}` | yes / no | {{PLACEHOLDER}} |

### Retry behaviour

| Operation | Retryable failures | Retry policy | Idempotency requirement | Backoff |
|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | none / bounded / background | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Failure modes

| Mode | Observable symptom | Blast radius | Detected by |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Recovery

| Failure | Recovery path | Time to recover | Data loss | Runbook |
|---|---|---|---|---|
| {{PLACEHOLDER}} | automatic / manual | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `OPS-NNNN` |

## 11. Performance and resource budgets

### Performance characteristics

| Operation | Target p50 | Target p99 | Measured | Method | Commit |
|---|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | `{{evidence_term}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Resource budgets

| Resource | Budget | Measured | Bound enforced by |
|---|---|---|---|
| CPU per call | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Memory per instance | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Open handles | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |
| Queue depth | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Leave `measured` empty until a run exists; an unmeasured target is a target, not
a result.

## 12. Observability

| Signal | Kind | Name | Emitted when | Consumer |
|---|---|---|---|---|
| {{PLACEHOLDER}} | metric / log / trace span / event | `{{name}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

State what is deliberately not instrumented and why. An unbounded log field is a
cost, not information.

## 13. Verification

### Testing

| Level | Scope | Identifiers | Evidence term |
|---|---|---|---|
| unit | {{PLACEHOLDER}} | `TEST-NNNN` | `UNIT_PASS` |
| integration | {{PLACEHOLDER}} | `TEST-NNNN` | `INTEGRATION_PASS` |
| conformance | {{PLACEHOLDER}} | `TEST-NNNN` | `CONFORMANCE_PASS` |

### Conformance

| Contract | Suite | Adapters covered | Result |
|---|---|---|---|
| {{PLACEHOLDER}} | `{{suite_id}}` | {{PLACEHOLDER}} | `{{evidence_term}}` |

### Acceptance criteria

| Criterion | Method | Recorded evidence | Commit |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | `EVID-NNNN` / {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 14. Deployment and operations

| Aspect | Value |
|---|---|
| Deployed as | {{PLACEHOLDER}} |
| Deployment constraint | {{PLACEHOLDER}} |
| Rollback unit | {{PLACEHOLDER}} |
| Startup dependency | {{PLACEHOLDER}} |
| Operational owner | {{PLACEHOLDER}} |
| Runbook | `OPS-NNNN` |

## 15. Compatibility and limitations

### Compatibility

| Consumer | Compatibility promise | Breaking change policy | Current state |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Known limitations

| Limitation | Consequence | Workaround | Accepted by |
|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

### Open risks

| Risk | Likelihood | Impact | Owner | Tracking |
|---|---|---|---|---|
| {{PLACEHOLDER}} | high / medium / low | high / medium / low | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 16. Implementation references

| Element | Path or symbol | Evidence term |
|---|---|---|
| Crate root | `{{path}}` | `SOURCE_PRESENT` |
| Entry point | `{{symbol}}` | `SOURCE_PRESENT` |
| Primary tests | `{{path}}` | {{PLACEHOLDER}} |
| Configuration schema | `{{path}}` | {{PLACEHOLDER}} |

Every reference must resolve. A path that does not exist is a documentation
defect, not a hint.

## 17. Related decisions

| Decision | Title | Status | Relationship |
|---|---|---|---|
| `ADR-NNNN` | {{PLACEHOLDER}} | {{PLACEHOLDER}} | constrains / implements / supersedes |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
