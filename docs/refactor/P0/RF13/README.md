# RF13 — Control-Plane Activation, Fencing and Recovery

**Status:** source bridge present; distributed crash consistency remains unqualified.

## Existing authority split

- `platform/keel-runtime-control` owns activation decisions and the `ServingBridge` edge.
- `crates/control` contains broader control/desired-state concepts and remains an overlapping authority candidate.
- `platform/keel-runtime-data-plane` carries immutable runtime snapshots.
- `crates/runtime` owns local request execution and generation pinning.
- `platform/keel-runtime-control/src/serving_bridge.rs` blocks admission, validates activation, publishes the exact serving generation, and keeps ingress blocked until a generation-bound readiness acknowledgement.

## Known limitation

The bridge source explicitly documents that the control snapshot, journal and serving generation registry are separate stores. In-process locking does not make their commits atomic across process crash, host restart or multiple nodes. Recovery must reconcile a durable activation intent to an exact immutable artifact and serving identity before reopening admission.

## Required integration

1. Ratify one authority for desired state, rollout policy, activation journal, fencing token and serving publication.
2. Define monotonic fencing semantics with DB-backed lease issuance and expiry; stale writers must be rejected at every mutation boundary.
3. Persist candidate digest, executable artifact digest, policy/approval evidence, prior generation, new generation, epoch, fence, transaction/commit receipts and rollback status.
4. On restart, block ingress, load durable authority, reconstruct the exact artifact bundle, reconcile the serving pointer and verify readiness before admission.
5. Test crash injection after every durable write and pointer swap, duplicate/reordered events, lease expiry, network partition and concurrent activators.
6. Prove PostgreSQL and MySQL implementations enforce equivalent fencing/uniqueness guarantees.

## Acceptance

No stale process can publish after lease/fence loss. An uncertain commit blocks serving. Restart is deterministic and idempotent. Rollback restores a previously verified immutable generation, never an unverified or reconstructed approximation. Multi-host races and process crashes are tested against live stores.
