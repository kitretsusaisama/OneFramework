# KF18 verification results

Verification date: 2026-11-26

## Source-static guard results

| Guard | Result | Interpretation |
|---|---:|---|
| KF18 distributed-serving source guard | 17/17 passed | Static source contract checks only |
| KF11 ingress source guard | 26/26 passed | Static checks only; 7 acceptance blockers still reported |
| KF12 adapter-contract source guard | 42/42 passed | Static source checks only |
| KF13 async-execution source guard | 27/27 passed | Static checks only; DB/native/multi-process qualification not run |
| KF15 release source guard | 32/32 passed | Static checks only; Rust/KMS/HSM/OS runtime qualification not run |

## KF18 source coverage checked

- Node identity, incarnation, state machine and admission lease contracts are present.
- PostgreSQL and MySQL node ledgers use transaction/CAS/event-history source paths.
- PostgreSQL and MySQL admission code checks the KF17 head, node readiness and database-time lease expiry.
- KF17 commit paths count incumbent live leases before changing active generation.
- Serving ingress checks its local lease cutoff while holding the generation publication/admission lock.
- KF18 compares configured request timeout with the actual ServingPlane timeout.
- Deadline reserves include database RPC budget, request timeout, clock skew and safety margin.
- Runtime snapshot digest and readiness digest are computed from exact generation-bound evidence.
- PostgreSQL and MySQL migration mirrors are byte-identical to their paired up migrations.
- Ignored PG/MySQL integration test cases are present.

## Not run / not proven

- Rust compilation, formatting, Clippy, unit tests and doc tests: not run (`cargo`, `rustc`, `rustfmt` unavailable).
- PostgreSQL/MySQL migration application and integration tests: not run (database clients/services unavailable).
- Process-kill, restart, multi-process, network-partition and database-failover tests: not run.
- Load, latency, throughput and SLO testing: not run.
- Production artifact signature verifier, revocation/anti-replay, bounded downloader, deterministic materializer and substantive readiness adapters: not supplied by this increment; these remain trusted host integrations.
- Fleet completeness: no authoritative expected-node registry. Legacy `ServingBridge` processes must be stopped/drained before KF18 lease cutover protections can be relied upon.

## Qualification decision

**Source increment only. Not production-qualified.** The source guard passing does not change the outstanding native, live-database, fleet-rollout and failure-injection gates.
