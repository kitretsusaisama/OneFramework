# ADR-P0-06 — Runtime Generation and Control-Plane Boundary

- Status: PROPOSED / NOT RATIFIED
- Decision owners: UNASSIGNED

## Proposed decision

`platform/keel-runtime-control` and `crates/control` must be reconciled at the state-machine/capability level. One authority owns durable candidate approval, activation intent, fencing, commit and recovery. The serving runtime consumes immutable, verified generation snapshots. The data plane cannot self-authorize activation. The exact package owner remains open until current state stores and consumers are mapped.

## Acceptance

Crash-point matrix, stale-fence tests, duplicate activation tests, split-brain tests and post-commit acknowledgement-loss recovery pass on qualified persistence backends.
