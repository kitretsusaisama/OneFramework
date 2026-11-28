# KF04-FINAL — Release acceptance record

**Decision:** NOT ACCEPTED — source implementation candidate only.

**Scope:** CONT-03A, CONT-03B, CONT-04, CONT-05 and CONT-06.

## Implemented in source

- PostgreSQL/MySQL fenced outbox adapters and migrations;
- atomic caller-owned outbox batch append with savepoint rollback;
- DB-clock lease claims, renewals and fenced terminal state transitions;
- expired leases and uncertain publish outcomes parked as Indeterminate;
- persisted routing topic and canonical backend append path;
- scoped canonical append from authenticated tenant context;
- provider-neutral broker publisher contract and bounded heartbeat relay worker;
- PostgreSQL/MySQL durable inbox with tenant-scoped deduplication, payload/schema conflict checks and callback transaction atomicity;
- environment-gated database integration tests and source guard.

## Evidence obtained in this environment

See `conformance/evidence/kf04-cont-all-source.json` and `conformance/evidence/kf04-final-qualification.json`. Python source guard tests and repository Python tests are the only executable validation currently available here. These checks inspect authored source and do not execute Rust or SQL.

## Release blockers

1. Native Rust toolchain is unavailable; compilation, formatting, Clippy and Rust tests were not run.
2. The inspected root Cargo workspace references a missing `crates/build` member; restore it from the authoritative repository source before native workspace checks.
3. No PostgreSQL or MySQL endpoints/credentials were configured; migrations, RLS, SQLx adapters and live integration tests were not executed.
4. No production broker client implements `BrokerTransport`; provider-specific certainty, idempotency, lost-ack and receipt behavior remain unqualified.
5. Multi-process chaos, failover, EXPLAIN/load, performance SLOs, dashboards, alerts and operational rehearsals have not been completed.
6. Retention, poison-message, governed replay and repair procedures need owner-approved policy.
7. Mixed-version cutover/rollback must be rehearsed because the new writer intentionally does not dual-write the legacy outbox.

## Approval rule

Do not change this record to ACCEPTED by editing the status only. Each blocker must be closed with attached machine-readable output and retained environment/version details. A release owner must sign off on all runtime, security, operational and rollout evidence.
