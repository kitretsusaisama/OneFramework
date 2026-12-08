---
doc_id: KELSON-TPL-019
title: Benchmark Report Template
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

# Benchmark Report Template

A benchmark report records a measured performance result with enough surrounding
detail that the measurement can be repeated, challenged or compared later: the
harness, the hardware, the dataset, the statistical treatment and the envelope
within which the number is true.

## Unresolved markers

This template carries fill-in points of four kinds: `{{PLACEHOLDER}}` (an author
must supply a value), `TBD` (not yet decided), `TODO` (known work owed on this
document) and `FIXME` (content known to be wrong). All four must be removed
before `status` becomes `APPROVED` or `PUBLISHED`.
`tools/docs/validate_metadata.py` enforces that rule; `docs/templates/` is exempt
only because a template is the blank form, never the filled document.

## 1. Measurement identity

| Field | Value |
|---|---|
| Benchmark | {{PLACEHOLDER}} |
| Commit | {{PLACEHOLDER}} |
| Harness | {{PLACEHOLDER}} |
| Command | `{{command}}` |
| Run at | {{PLACEHOLDER}} |
| Operator | {{PLACEHOLDER}} |
| Target | {{PLACEHOLDER}} |

## 2. Claim

State the single claim this report supports, and the target it is compared with.

> At commit `{{commit}}`, on {{hardware}}, {{operation}} completed with a
> p99 of `{{measured}}` against a target of `{{target}}`. **`PERFORMANCE_PASS`**
> / **`FAILED`**.

One claim per report keeps the evidence traceable. Additional observations belong
in §8.

## 3. Method

| Aspect | Value |
|---|---|
| Workload | {{PLACEHOLDER}} |
| Warm-up | {{PLACEHOLDER}} |
| Measurement duration | {{PLACEHOLDER}} |
| Sample count | {{PLACEHOLDER}} |
| Concurrency | {{PLACEHOLDER}} |
| Isolation from other load | {{PLACEHOLDER}} |

## 4. Environment

| Aspect | Value |
|---|---|
| CPU | {{PLACEHOLDER}} |
| Core count and frequency | {{PLACEHOLDER}} |
| Memory | {{PLACEHOLDER}} |
| Storage | {{PLACEHOLDER}} |
| Operating system and kernel | {{PLACEHOLDER}} |
| Runtime version | {{PLACEHOLDER}} |
| Build profile | {{PLACEHOLDER}} |
| Virtualisation | {{PLACEHOLDER}} |

A performance number without its hardware is not a measurement; it is an opinion
about a machine.

## 5. Dataset

| Property | Value |
|---|---|
| Source | {{PLACEHOLDER}} |
| Size | {{PLACEHOLDER}} |
| Cardinality | {{PLACEHOLDER}} |
| Distribution | {{PLACEHOLDER}} |
| Generated or real | {{PLACEHOLDER}} |

State whether the dataset is representative and what it is not representative of.

## 6. Results

| Metric | p50 | p90 | p99 | p99.9 | Max | Unit |
|---|---|---|---|---|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | ms / µs / ops/s |

| Resource | Measured | Budget | Within budget |
|---|---|---|---|
| CPU | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |
| Memory | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |
| Allocations per operation | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |
| I/O per operation | {{PLACEHOLDER}} | {{PLACEHOLDER}} | yes / no |

## 7. Statistics and variance

| Aspect | Value |
|---|---|
| Runs performed | {{PLACEHOLDER}} |
| Reported statistic | median of runs / single run |
| Observed variance | {{PLACEHOLDER}} |
| Outliers removed | {{PLACEHOLDER}} |
| Confidence | {{PLACEHOLDER}} |

Report the variance. A single run with unknown variance cannot distinguish a
regression from noise.

## 8. Comparison

| Variant | Metric | Result | Change | Notes |
|---|---|---|---|---|
| baseline `{{commit}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} | — | {{PLACEHOLDER}} |
| candidate `{{commit}}` | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} | {{PLACEHOLDER}} |

## 9. Findings

| ID | Finding | Kind | Disposition |
|---|---|---|---|
| BF-001 | {{PLACEHOLDER}} | regression / improvement / anomaly / measurement defect | accept / investigate / re-measure |

Record anomalies even when they were not explained. An unexplained outlier
silently removed from the statistics is the most common way a benchmark report
misleads.

## 10. Limitations

| Limitation | Effect on the conclusion |
|---|---|
| {{PLACEHOLDER}} | {{PLACEHOLDER}} |

Mandatory. Name what the measurement does not cover: other hardware, larger
datasets, different concurrency, sustained load over hours, failures.

## 11. Reproduction

```bash
{{command}}
```

| Aspect | Expected on a comparable machine |
|---|---|
| Runtime | {{PLACEHOLDER}} |
| Variance | {{PLACEHOLDER}} |

## 12. Disposition

| Field | Value |
|---|---|
| Target met | yes / no / partially |
| Evidence term | `{{evidence_term}}` |
| Accepted by | {{PLACEHOLDER}} |
| Follow-up | {{PLACEHOLDER}} |

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 0.1.0 | Initial template at commit `7bf91e3` |
