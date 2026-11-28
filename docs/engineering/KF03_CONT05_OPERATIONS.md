# KF-03 CONT-05 — Operations, telemetry and rollout

**Status:** source telemetry port and runbook started; production adapters, dashboards, alerts and soak evidence remain open. This document is not evidence of live telemetry or operational SLO attainment.

## 1. Telemetry contract

`JobLeaseObserver` is a host-supplied, synchronous, low-cardinality observation port. Implementations must enqueue observations to a bounded, non-blocking in-process buffer; do not perform network I/O or block on a metrics backend inside `observe()`.

Current event vocabulary:

- `RenewalAttempt`
- `RenewalSucceeded`
- `RenewalFailed`
- `AttestationSucceeded`
- `AttestationFailed`

Current observation fields:

- event
- duration in microseconds
- optional remaining lease seconds

Do not attach job IDs, tenant IDs, worker IDs, raw errors, payload data, credentials, signing keys or replay nonces to metric labels. Correlate individual incidents through access-controlled, redacted logs/traces, not high-cardinality metrics.

The default observer is intentionally a no-op. Until the production host wires a real adapter, no operational telemetry should be claimed.

## 2. Recommended metric families

Host adapter should export:

- counter: `kelson_job_lease_renewal_total{result}`
- histogram: `kelson_job_lease_renewal_duration_seconds`
- histogram: `kelson_job_lease_remaining_seconds`
- counter: `kelson_job_attestation_refresh_total{result}`
- counter: `kelson_job_fence_rejection_total{boundary}`
- gauge: `kelson_job_running_claims`
- counter: `kelson_job_reclaims_total{reason}`
- histogram: `kelson_job_handler_duration_seconds`
- gauge: `kelson_job_control_pool_wait_seconds`

These are metric names and dimensions to implement, not metrics that already exist in the repo.

## 3. Initial alert proposals — tune before production

The values below are candidate starting points only. They are not validated SLOs:

| Signal | Initial proposal | Response |
|---|---|---|
| renewal failures | >1% over 5m with at least 100 attempts | Stop increasing worker concurrency; inspect DB latency/pool and credential status |
| lease remaining at renewal | p99 below configured safety margin + 2× observed renewal latency | Increase interval safety or reduce load; do not extend hard deadlines |
| stale-fence rejection | any unexpected sustained increase | Treat as correctness/security event; inspect worker pause, reclaim and cancellation path |
| running jobs past hard deadline | any | Stop worker; investigate store sweep and cancellation |
| control pool wait | p99 > 100ms for 5m | Increase reserved pool capacity or reduce concurrency; check for transaction/pool deadlock |
| reclaim storm | >3× rolling baseline for 10m | Check deploy compatibility, process restarts, network/DB failover and heartbeat cadence |

Alert on rates and ratios with minimum sample sizes; don't page on one isolated low-volume event without examining severity.

## 4. Deployment ordering

1. **Inventory:** identify all job producers, workers, terminal mutation callers, database schemas and queue readers.
2. **Schema-first:** apply additive lease-expiry and claim-generation migrations; validate constraints and query plans.
3. **Compatibility workers:** deploy workers that understand `lease_expires_at`, generation and the broker API, but keep old claim paths disabled/fail-closed.
4. **Trust bootstrap:** configure worker credential authentication, issuer key, verifier trust root, shared replay store, revocation/rotation and observer adapter.
5. **Control-plane capacity:** provision a reserved job-store pool for lease fencing; set finite acquire, lock and statement timeouts.
6. **Canary:** start with a small worker cohort, conservative concurrency, 900s lease, 15s heartbeat interval, 5s max jitter and 10s safety margin. These are source defaults, not proven production values.
7. **Enforcement:** verify all business writes use the approved fenced transaction/outbox model before enabling full concurrency.
8. **Soak:** run production-like load, restarts, suspend/resume, network partitions, DB failover, key rotation and cancellation races before broad rollout.

Never roll out a shorter lease before every active worker renews and validates it. Mixed versions must not silently fall back to an unfenced claim path.

## 5. Incident response

### Renewal failure / database unavailable

- Stop dispatching new claims on the affected worker cohort.
- Do not report handler success after heartbeat failure.
- Let the store's lease/reaper rules recover the claim unless exact fenced defer has succeeded.
- Do not retry renewal after the current generation is known stale.
- Inspect control-pool pressure, row-lock waits, DB health and worker process pause durations.

### Stale generation or commit-fence rejection

- Treat as a security/correctness incident, not a transient business error.
- Verify the worker did not acknowledge, complete or emit external effects.
- Inspect the current stored generation and owner through privileged, audited tooling.
- Preserve redacted traces and database transaction IDs. Never expose credentials or job payloads in the incident report.

### Key rotation / revocation

- Keep the old key trusted through the documented in-flight execution window, or drain/requeue claims before revocation.
- A changed key ID is rejected by in-flight `refresh_from`; a worker must fail closed and release/recover rather than silently switching signing identity mid-claim.

## 6. Rollback

- Stop new claims.
- Drain active workers and confirm no transactions remain open.
- Snapshot/export queue rows and lease state before reversing a migration that drops expiry fields.
- Revert worker binaries only after verifying that no old binary can claim or mutate with an unfenced API.
- Do not drop claim-generation columns or replay protections as a routine rollback shortcut.
- Document whether any in-flight claim must be failed, deferred or requeued through an audited operator path.

## 7. Release gate

KF-03 is not production-ready until the host wires the observer and trust bootstrap, CONT-04 database race qualification closes the final-check/revocation gap, pool sizing is proven, external effects use idempotent outbox delivery, and a canary/soak report is approved.
