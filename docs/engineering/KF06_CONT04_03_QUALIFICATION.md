# KF06 CONT-04-03 — Qualification Record

## Result

**SOURCE CONFORMANCE ONLY — NOT PRODUCTION ACCEPTED**

| Evidence | Result |
|---|---:|
| CONT-04-03 source conformance guard | 39/39 passed |
| Repository Python regression suite | 85/85 passed |
| KF04 outbox source guard | 66/66 passed |
| KF06 CONT-01 source guard | 33/33 passed |
| KF06 CONT-02 source guard | 54/54 passed |
| KF06 CONT-03 source guard | 55/55 passed |
| KF06 CONT-04-01 source guard | 43/43 passed |
| KF06 CONT-04-02 source guard | 27/27 passed |
| Combined source guards | 317/317 passed |

The source guard result is stored in `conformance/evidence/kf06-cont04-03-source.json`. The machine-readable runtime qualification is stored in `conformance/evidence/kf06-cont04-03-qualification.json`.

## Authored Rust tests

The following Rust unit tests were added to `crates/adapters/src/workflow_job_bridge/wakeup_handoff.rs`:

- `strict_event_parser_rejects_unknown_fields_and_oversized_payloads`
- `repump_job_preserves_database_due_time_without_reapplying_delay`

They are **authored but not executed**. They must not be reported as passing until run by Cargo in a complete workspace with the required features.

## Runtime qualification not performed

| Gate | Result | Reason |
|---|---|---|
| Rust workspace build | `NOT_RUN_TOOLCHAIN_UNAVAILABLE` | `cargo`, `rustc` and `rustfmt` are not installed |
| rustfmt / Clippy / Tokio tests | `NOT_RUN_TOOLCHAIN_UNAVAILABLE` | Rust toolchain unavailable |
| PostgreSQL transactions and RLS | `NOT_RUN_ENDPOINT_UNAVAILABLE` | No PostgreSQL endpoint/client configured |
| MySQL transactions and tenant predicates | `NOT_RUN_ENDPOINT_UNAVAILABLE` | No MySQL endpoint/client configured |
| Migration upgrade/rollback | `NOT_RUN_ENDPOINT_UNAVAILABLE` | No live database to execute paired migrations |
| Outbox acknowledgement loss/process crash | `NOT_RUN` | Requires live database and worker process harness |
| Multi-re-pumper and multi-worker races | `NOT_RUN` | Requires live database and multiple worker processes |
| Concrete application handler registration | `HOST_EXTENSION_POINT_ONLY` | The worker publishes registries through lifecycle services; application-specific immutable handler bindings must be supplied by the host's modules |

The workspace also declares `crates/build` in the root `Cargo.toml`, but that package directory is absent from this supplied source tree. This is an additional native-build blocker and must be repaired in the repository before runtime acceptance.

## Acceptance conditions

CONT-04-03 may be promoted from source candidate only after:

1. Restore or remove the missing workspace member through an approved repository change.
2. Run rustfmt, all relevant feature builds, Clippy and Rust/Tokio tests.
3. Apply PostgreSQL and MySQL migration pairs to clean databases and execute rollback/upgrade tests.
4. Validate inbox uniqueness, payload-digest conflict handling, transactional handoff and RLS/privilege boundaries using real database roles.
5. Kill workers at each handoff/ack boundary and prove the outbox retry plus pending-wakeup re-pump recover without duplicate workflow effects.
6. Run concurrent re-pumpers and workflow workers; validate queue claims, lease fencing, stale-owner rejection and idempotent replay.
7. Register exact immutable workflow handler bindings from application modules and verify readiness against all active manifests, not merely a non-empty registry.
8. Retain benchmark, query-plan, metrics, alert and operational evidence before release sign-off.
