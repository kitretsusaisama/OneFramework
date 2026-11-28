# KF13 scope reconciliation

The repository contains two materially different uses of the label “Phase 13”. They must not be blended.

## Governing KF13 scope

`docs/engineering/KF07_KF20_IMPLEMENTATION_MASTER_PLAN.md`, section **KF13 — Durable events, outbox/inbox, jobs, schedulers, workflows and sagas**, defines the engineering phase being continued here. Its required packages are:

- KF13.01 close KF06 recovery/host-loop prerequisites.
- KF13.02 transactional outbox, ordered per-aggregate sequencing, bounded leases and durable inbox deduplication.
- KF13.03 durable job state and fenced claims/heartbeats/cancellation/retry/deadline/dead-letter semantics.
- KF13.04 durable scheduler definitions/versions/occurrences, uniqueness, misfire/DST and leadership fencing.
- KF13.05 workflow version pinning, stable steps and checkpoints.
- KF13.06 saga compensation ledger and indeterminate external-effect resolution.
- KF13.07 supervised worker loops and crash recovery.

## Conflicting artifact

`conformance/phase-13/acceptance-matrix.csv` uses `P13-DATA-*`, `P13-MODEL-*`, `P13-AGENT-*` and `P13-TOOL-*` gate IDs for data governance, model providers, agent runtime and tool sandbox work. Those subjects overlap later AI/data-governance phases and do not match the KF13 master-plan objective above. The CSV is preserved unchanged as historical/other-phase evidence; its status values are not treated as evidence for durable async execution.

## Authority rule

For KF13 implementation and acceptance, use the KF07–KF20 master plan's KF13 section and its stated source paths/exit criteria. If the project owner intends the `phase-13` CSV to define a different phase numbering system, that requires an explicit master-plan/ledger migration; do not silently move data/agent requirements into durable events or vice versa.
