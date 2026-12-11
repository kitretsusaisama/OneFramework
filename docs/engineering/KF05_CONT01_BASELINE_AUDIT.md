# KF05 CONT-01 — Baseline Audit and Threat Model

## Decision

Start KF05 as **Distributed Coordination and Fenced Locks**. The repository's LF-071 feature catalog names atomic locks/cache coordination as a P0 capability and marks it partial. Source inspection also shows that the current coordination primitives are split across cache, jobs and adapter crates.

## Findings

| ID | Finding | Severity | Evidence in source | Required response |
|---|---|---:|---|---|
| KF05-001 | Distributed lease authority originally used `holder_id` only | Critical | `crates/adapters/src/coordination/distributed_lock.rs` | Add per-acquisition secret token and fencing generation |
| KF05-002 | In-memory acquire allowed same-holder overwrite | High | Original `InMemoryDistributedLock::acquire` | Deny all live second acquisitions |
| KF05-003 | Redis lock code used a synchronous connection in async methods | High | Original `RedisDistributedLock` | Use multiplexed async connection |
| KF05-004 | No fencing generation existed in lock lease | Critical | `LockLease` model | Add generation now; implement durable authority and resource-side validation in CONT-02 |
| KF05-005 | Job uniqueness releases by key | Critical | `UniqueLock::release(&str)` in `platform/eghil-jobs` | Replace with lease-handle release in CONT-04 |
| KF05-006 | Worker example uses token-free force release | Critical | `examples/eghil-host-worker/src/main.rs::CacheUniqueLock::release` | Remove from normal path in CONT-04 |
| KF05-007 | Leader election is process-local only and unfenced | High | `coordination/leader_election.rs` | Lease-backed epoch and durable authority in CONT-05 |
| KF05-008 | Singleflight is process-local; leader cancellation/panic can strand in-flight state | High | `crates/adapters/src/cache/singleflight.rs` | Cancellation-safe completion cleanup in CONT-05 |
| KF05-009 | Redis `INCR` can only be trusted under explicit persistence/failover assumptions | Critical | Redis counter semantics; adapter code comment | Use durable authority for irreversible protected writes |
| KF05-010 | Lock TTL zero/overflow semantics were not unified | High | Old in-memory/Redis paths | Shared positive, representable TTL validation |

## Threat scenarios

1. **Stale release after turnover:** A worker's lease expires, a successor acquires the key, then the old worker releases by key and deletes the successor's lease.
2. **Stale write after turnover:** A worker continues a protected DB write after its lock TTL expires. A lease token alone does not stop the write; the resource must reject stale fencing generations in the same transaction as the mutation.
3. **Holder identity reuse:** A process restarts with the same holder ID. Without unique acquisition identity, an old attempt can renew or release the new attempt.
4. **Redis failover rollback:** A primary acknowledges a fence increment, then fails before replication. A promoted replica may issue a lower generation. Redis-local generation cannot be called durable fencing without topology-specific proof.
5. **Event-loop starvation:** Blocking Redis connection operations execute inside async methods and serialize callers behind one mutex.
6. **Unique job split-brain:** The worker example releases a uniqueness key without presenting the acquisition token.
7. **Leader split-brain:** Leadership expiry is not tied to a resource-side fencing check.
8. **Singleflight orphan:** Leader future is cancelled or panics after map insertion; in-flight state remains and followers can wait indefinitely.

## CONT-01 code changes

- `LockLease` now carries a private, unique per-acquisition token and a fencing generation.
- Debug formatting redacts the lease token.
- In-memory lock acquisition denies same-holder reacquisition while a lease is live.
- Release and renewal compare holder ID, token and generation.
- Expired leases cannot be revived.
- Lock IDs and holder IDs have explicit byte limits; TTL values are validated as positive and must fit the shared signed-millisecond limit.
- Redis acquisition atomically checks the lock, increments a generation and stores the acquisition token via Lua.
- Redis release and renewal compare the unique acquisition token.
- Redis uses a multiplexed asynchronous connection rather than a blocking connection in async methods.

## Qualification status

The source guard reports **20/20 checks passing** and the repository Python regression suite reports **76/76 tests passing**. An explicitly ignored live Redis turnover test is authored; it has not been executed. These are source/static checks and Python tooling tests, not Rust execution.

Source review only. Rust compilation, Rust tests, Redis integration, Redis failover, durable fencing and resource-side stale-write rejection are **NOT RUN**. Do not mark CONT-01 runtime accepted from source checks.
