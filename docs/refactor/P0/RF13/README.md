# RF13 — Control-Plane Activation, Fencing and Recovery

**Status:** source bridge present; the append-only journal's local crash recovery
is now executed, distributed crash consistency remains unqualified.

## What the journal already proves (local, single process)

`cargo test -p keel-runtime-control --test fault_battery` → 17 passed. The
`JournalMachine` refuses to read a history the engine cannot write, and boot
derives its expectation only from a completed `activated` record:

- `fault_15_prepared_only_record_is_never_replayed_as_active` — converge at
  generation 1, stage a candidate, truncate the journal between the `prepared`
  and `activated` appends (the exact kill window), then boot. The dangling
  intent is discarded and generation 1 serves; a half-prepared candidate never
  reaches traffic (`RUN-004`).
- `fault_13_boot_mismatch_against_activated_journal_fails_closed` — a completed
  activation refuses a boot at the old generation (`BootMismatch`).
- `fault_14_boot_epoch_lower_than_durable_epoch_fails_closed` — an epoch freeze
  survives restart: boot below the durable epoch is refused (`Epoch`).
- `fault_11` / `fault_12` — a torn final line is discarded; a corrupt mid-file
  line fails closed rather than being skipped.

This is one process's journal on one filesystem. It does not make the control
snapshot, journal and serving registry atomic across a host crash or across
nodes, which is why RF13-001/RF13-002 below stay open.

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
