# KF-03 CONT-04 — Database and concurrency qualification

**Status:** qualification plan and source harness started; no live database evidence recorded. This is not a database integration suite.

## 1. Required environments

Record exact versions and settings for:

- PostgreSQL server, SQLx version, isolation level, connection-pool size, lock timeout, statement timeout and RLS role configuration.
- MySQL server (pin a minimum version that enforces the migration's CHECK constraints), SQLx version, transaction isolation, connection-pool size, lock wait timeout and UTC configuration.
- Worker count, per-worker concurrency, heartbeat interval/jitter, requested lease duration, clock-skew budget and control-plane pool capacity.

Use disposable databases with the same schema and roles as the candidate production topology. Never run the race suite against a shared developer or production database.

## 2. Required race matrix

The present source-only test suite does not run any of these database races. The matrix below is an implementation/acceptance requirement, not a passed test report.

For each database implementation, run two or more independent processes/connections. Capture SQL logs with secrets and payloads redacted.

| Race | Interleaving | Required result |
|---|---|---|
| renew vs reclaim | Pause renewal after lock acquisition; attempt reclaim from another worker | Exactly one current generation; expired generation cannot renew |
| renew vs complete | Race fenced renewal with completion | One serial order; completion clears expiry; later renewal fails |
| renew vs defer | Race renewal with fenced defer | One serial order; no old worker may renew after defer/reclaim |
| renew vs kill/cancel | Revoke during renewal and immediately before commit | Documented cancellation order; stale worker cannot commit under approved atomicity model |
| same-worker ABA | Defer and reclaim to the same worker ID | Generation increases; old generation is rejected |
| tenant mismatch | Use correct ID/generation/owner under a different tenant | No disclosure and no mutation |
| hard deadline | Renew at/after hard deadline | Renewal fails; deadline is never extended |
| DB failover | Disconnect/fail over during renewal commit | Caller receives unknown/failure status; no false renewal success; re-read before retry |
| row-lock wait | Block the claim row beyond lease expiry | Renewal fails after lock wait; no revival |
| pool starvation | Saturate business pool while pre-commit fences execute | No deadlock; bounded timeout and observable failure |
| final-check gap | Revoke immediately after the last fence check but before business COMMIT | Must fail under same-transaction lock/token solution; otherwise release remains blocked |

The `final-check gap` row is a release blocker until proven closed. A test that only revokes before the final check is necessary but insufficient.

## 3. Migration and query-plan qualification

1. Apply migrations to a clean schema.
2. Upgrade a fixture containing pending/running/expired/legacy jobs with missing lease fields.
3. Verify state constraints and backfill semantics.
4. Verify PostgreSQL partial/composite index predicates and MySQL composite index plans with `EXPLAIN` at realistic queue cardinalities.
5. Verify tenant-scoped renewal, RLS roles and the platform-only queue role.
6. Verify rollback only after workers are drained. PostgreSQL rollback drops independently renewed expiry values; preserve/export queue state before rollback if operational recovery requires it.
7. Confirm MySQL CHECK constraint enforcement on the minimum supported server release. “MySQL 8” is not a sufficiently precise support declaration.

## 4. State-machine and property qualification

Generate operation sequences over:

`enqueue → claim → renew → expire → reclaim → complete | fail | defer | kill`

Invariants:

- no two generations are simultaneously accepted;
- generation strictly increases on each successful new claim/reclaim and never decreases;
- renewal preserves retry attempt and generation;
- renewal requires live lease and live hard deadline;
- completion/failure/defer/kill require exact generation and owner;
- all terminal/defer/requeue/reclaim paths clear the old expiry;
- a tenant mismatch is indistinguishable from a missing claim;
- generation overflow fails closed;
- replayed execution does not bypass the live fence.

The existing in-memory unit tests and authored engine parity tests provide source coverage, not distributed linearizability evidence.

## 5. Qualification command

From the repository root:

```bash
scripts/kf03_qualification.sh source
```

This runs Python guards and source regression tests only. It makes no Rust or database claim.

After restoring the missing `crates/build` package and installing the supported toolchain:

```bash
scripts/kf03_qualification.sh native
```

Native mode runs formatting, targeted Rust tests and Clippy. PostgreSQL/MySQL race tests must be wired into the canonical CI environment and their outputs retained separately; this script does not fake or infer those results.

## 6. Evidence required to close CONT-04

- Server/version/driver/pool configuration manifest.
- Clean-install and upgrade migration logs.
- PostgreSQL and MySQL race matrix with two-process evidence.
- Query plans and representative load/latency results.
- Property/state-machine seed and failure reproduction logs.
- Proof of final-check/revocation atomicity or an approved constrained revocation model.
- No unresolved correctness failures, skipped critical races or hidden ignored tests.
