# KF06 — End-to-End Closure Plan and Release Gates

**Assessment source:** uploaded `keel-platform-kf06-cont05-04-02-02-01.zip`
**Assessment date:** 2026-11-22
**Disposition:** `NOT_ACCEPTED_BLOCKED`
**Evidence mode:** static source audit + Python regression run only. No Rust, SQL service, multi-process or performance execution is claimed.

## 1. Executive decision

KF06 is a durable workflow runtime and saga-orchestration workstream. Its objective is not met merely by defining Rust ports or adding SQL source adapters. The release must prove durable state, step attempts, checkpoints, approvals, timers, signals, compensation, operator recovery, fencing, workflow events and KF04 outbox intent across process restarts and competing workers.

The current archive contains substantial source candidates for CONT-01 through CONT-05, but it is **not releaseable**. The actual blockers are:

1. The root workspace references the missing `crates/build` package in its member list, workspace dependency table, `xtask` and `examples/multi-tenant-saas`. The repository's KF00 integrity report explicitly says not to create a placeholder or reconstruct this package from comments. The exact source revision must be restored, or a reviewed retirement/migration must replace every consumer and generate a new lockfile with Cargo.
2. The root Rust toolchain cannot be qualified in this environment; `cargo`, `rustc` and `rustfmt` are unavailable.
3. `WorkflowRecoveryOperationCommitStore` is declared in `crates/platform-services`, but neither SQL adapter implements it. Therefore operation-specific recovery cannot yet atomically persist the domain mutation, workflow event, KF04 outbox intent, audit entry and execution terminalization.
4. `keel-host-worker` composes the workflow dispatcher and job bridge, but the timer worker, deadline sweeper, approval-expiry sweeper, event-wait/signal processing, recovery expiry/executor and compensation runner are not all wired into supervised host loops with readiness, heartbeat, bounded polling, shutdown and telemetry.
5. Reusable cross-adapter conformance fixtures and live PostgreSQL/MySQL clean-install, upgrade, rollback, locking and race suites remain open.
6. CONT-06 security, resilience, performance and operations work is open, and KF06-FINAL has no release-owner approval.

The repository Python regression suite passed **101/101** after adding this closure auditor and its three tests. This is a source/tooling check only; it does not close any Rust or runtime gate.

## 2. Non-negotiable release invariants

The final implementation and evidence must prove all of the following:

- A workflow instance pins exact immutable definition version, schema version and content digest.
- Step identity and order are stable; retries use stable effect IDs and per-attempt identities.
- Durable writes include tenant/platform scope in every primary/foreign key and query predicate; PostgreSQL RLS is tested, and MySQL's explicit-scope limitation is addressed by the actual deployment principal model.
- Execution ownership uses database time, exact owner/token/generation and lease expiry. Resource writes validate the resource-scoped KF05 fence in the same SQL transaction as the protected mutation.
- Step intent exists before external side effects. An ambiguous provider result is `Indeterminate`, never a blind retry.
- Step outcome, checkpoint, workflow state/version, append-only event and KF04 outbox intent commit atomically.
- Compensation is a durable forward action, not rollback; reverse dependency ordering and uncertainty are persisted.
- Approval and operator recovery require host-authenticated principals, pinned policy version, dual control where configured and immutable audit evidence.
- Timers, deadlines and event signals are database-clock, idempotent and race-safe across workers.
- Recovery execution is separately claimed/fenced. Its execution fence is not substituted for the canonical KF05 fence of a shared business resource.
- Limits, retention, backpressure, retry bounds and payload privacy are enforced in code and storage.
- Source guards, Python tests or generated docs are never represented as native/runtime proof.

## 3. Dependency-ordered execution waves

### Wave 0 — Restore repository buildability

**Owner:** framework/repository release owner.
**Blocker:** missing canonical build package.

1. Obtain the exact `crates/build` source matching the archive's `Cargo.lock` and repository revision. Do not copy an unrelated crate or create a stub.
2. If the exact source cannot be recovered, create a reviewed ADR to retire/replace the package. That ADR must cover `xtask/src/delta.rs`, `xtask/src/zero_build_trace.rs`, the example application, workspace dependencies/membership, dependency policy, rename map, lockfile, tests and all KDEF/zero-build evidence references.
3. Run the KF00 static audit and `cargo metadata --locked --format-version 1` on a clean checkout.

**Exit evidence:** exact source provenance or approved retirement ADR; no missing workspace members/path dependencies/orphan local lock entries; successful locked Cargo metadata.

### Wave 1 — Native Rust qualification baseline

After Wave 0:

```bash
cargo +1.92.0 metadata --locked --format-version 1
cargo +1.92.0 fmt --all -- --check
cargo +1.92.0 check --workspace --all-targets --all-features --locked
cargo +1.92.0 test --workspace --all-features --locked
cargo +1.92.0 clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo +1.92.0 test --workspace --doc --all-features --locked
```

Run supported native targets and declared WASM guest targets separately. Retain command, source revision, toolchain, OS/target, exit code and full logs. Fix compile errors before adding dependent features. No Rust code increment becomes accepted based on static source guards alone.

### Wave 2 — CONT-02/03 durable persistence qualification

1. Add a reusable persistence-port conformance harness. Run the same behavioral fixtures against PostgreSQL and MySQL, not separate ad hoc tests.
2. Pin supported database versions and SQL modes/time zones. Run migration clean-install, previous-version upgrade, rollback, reapply and mixed-version deployment tests for KF06 migrations 6–12.
3. Verify query plans and indexes at representative cardinality; review transaction duration, row-lock order, deadlock retry classification and lock timeout behavior.
4. Prove optimistic transition conflicts, idempotent create/intent, exact lease expiry, append-only event sequence, timer claim turnover, signal/timeout races, approval quorum, compensation ordering and tenant/platform isolation.
5. Run PostgreSQL with the actual non-owner `kelson_tenant` and `kelson_platform` roles. Verify RLS with missing, forged and cross-tenant settings. MySQL must use the real principal/schema strategy; typed predicates alone are not equivalent to RLS when tenants are adversarial.

**Exit evidence:** live test logs for both engines; migration reports; role/privilege matrix; query-plan snapshots; isolation and race results.

### Wave 3 — Complete CONT-04 runtime/host composition

1. Preserve KF03 as the sole durable job-claim authority and KF04 as the sole outbox/inbox relay; do not add a parallel queue or publisher.
2. Wire dispatcher and inbox/job handoff into the real host lifecycle with startup order, handler binding readiness, graceful drain and bounded queue polling.
3. Wire timer worker, workflow deadline sweeper, approval-expiry sweeper, event-wait signal handling and event-wait timeout processing into supervised loops.
4. Wire compensation runner and recovery expiry/executor only after their SQL stores and authorization providers are complete.
5. Every loop needs bounded batch/concurrency, cancellation ownership, database-relative deadlines, heartbeat-loss behavior, retry classification, health/readiness and low-cardinality metrics.
6. Add host tests for shutdown during each loop, worker restart, missing handler binding, auth provider failure and database unavailability.

**Exit evidence:** real host boot tests, readiness tests, SIGTERM/drain tests, restart recovery and queue saturation evidence.

### Wave 4 — Finish CONT-05 saga/approval/timer/recovery semantics

Priority order:

1. **CONT-05-04-02-02-02:** implement PostgreSQL and MySQL `WorkflowRecoveryOperationCommitStore`. Lock instance → governance action → current execution → execution KF05 authority → operation-specific resource KF05 authority → target domain row/history. Recheck approval quorum/expiry, policy version, expected state/version/run generation, exact execution owner/token/fence/expiry and the distinct resource fence. Commit the domain change, workflow event, KF04 outbox intent, hash-chained recovery audit and execution/attempt terminal state in one transaction.
2. Make commit retries idempotent under lost acknowledgements. The same execution/action must return the same receipt; changed payload, event identity or proof under the same identity is a conflict.
3. Implement each typed recovery operation with exact source preconditions: quarantine resolution, deterministic projection replay, provider-idempotent replay and immutable-definition migration. Provider timeout/lost acknowledgement remains indeterminate unless non-acceptance is proven.
4. Supply host-backed worker identity, policy authorization and provider-idempotency adapters. A service trait or injected test fake is not a production identity provider.
5. Integrate a separate stable KF05 resource fence for every shared business resource mutation; never reuse a per-instance workflow lease generation for shared resources.
6. Close timer poison/dead-letter policy and event-wait retention/late-signal cleanup. Ensure all timers/signals are supervised and bounded.
7. Run process-kill, lease expiry, duplicate commit, provider lost-ack, stale execution/resource fence and tenant/platform races on both databases.

**Exit evidence:** cross-adapter live transaction suites, provider lost-ack simulations, immutable audit verification and host execution logs.

### Wave 5 — CONT-06 security and resilience

- Tenant/platform adversarial matrix for list/get/mutate/events/approvals/signals/timers/compensations/recovery/evidence and payload blobs.
- Authorization matrix for worker, requester, approver, operator, platform administrator and break-glass principals; include revocation and policy rollover.
- Multi-process races for claim/renew/complete/compensate/replay/timeout/signal and competing resource fences.
- Process-kill and restart at each commit boundary; network partition; Redis failover; DB primary failover; broker accept/lost-ack; clock skew; pool saturation; deadlock and serialization conflict.
- Backup/restore and point-in-time recovery drills. A restored database must not roll fencing epochs backward or resume stale authority.
- Secret/PII payload review, retention/purge verification, immutable evidence provenance and audit-chain verification.

**Exit evidence:** reproducible chaos scenario IDs, environment versions, seeded topology, failure injection, observed outcome, expected outcome and artifact hashes.

### Wave 6 — Performance and operational qualification

1. Benchmark create, claim, dispatch, step start/complete, checkpoint, event append, outbox handoff, timer claim, event signal, compensation and recovery at realistic cardinality.
2. Report p50/p95/p99 and throughput with hardware, database version, connection pool, dataset size, concurrency and warm/cold cache state.
3. Define SLOs only after measured baseline. Measure queue age, workflow age, step latency, timer lag, event-wait age, approval age, compensation lag, recovery lag, lease loss and indeterminate count.
4. Add low-cardinality metrics/traces, dashboards and actionable alerts; test alert delivery and runbooks.
5. Perform soak, saturation, rolling deploy, mixed-version, rollback and restore drills.

**Exit evidence:** raw benchmark output, summarized percentile tables, approved SLO document, dashboards/alert definitions and exercised runbooks.

### Wave 7 — KF06-FINAL release approval

Release only after every previous wave has passing retained evidence. Require:

- native Rust and WASM feature matrix pass;
- PostgreSQL/MySQL clean install, upgrade, rollback and live conformance pass;
- multi-worker crash/failover/uncertain-side-effect and compensation recovery pass;
- identity, authorization, tenant isolation, audit and payload privacy security review pass;
- measured performance/SLO, backup/restore, canary and rollback evidence pass;
- signed immutable evidence bundle, named owner, operational readiness and release-owner approval.

## 4. Current archive: source-derived status matrix

| Workstream | Source status in archive | Remaining acceptance |
|---|---|---|
| CONT-01 | Reference engine hardened as a process-local source candidate | Native tests; never label the in-memory engine durable |
| CONT-02 | Canonical contracts and immutable definition registry | Reusable cross-adapter fixtures; native test execution |
| CONT-03 | PostgreSQL/MySQL persistence adapters authored | Live engines, migrations, RLS/principal tests, plans, lock order and rollback |
| CONT-04-01/02/03 | Dispatcher, job bridge and inbox handoff source candidates | Native/live DB/chaos and complete host-supervised background services |
| CONT-05-01/02 | Durable compensation store and bounded runner source candidates | Host identity/provider/resource-fence integration and live uncertainty tests |
| CONT-05-03 | Approval, timer/deadline and event-wait source candidates | Host loops, policy provider, live race tests, poison handling and resource fences |
| CONT-05-04-01/02-01 | Governance ledger and fenced execution claim source candidates | Host identity, native/live DB, multi-worker qualification |
| CONT-05-04-02-02-01 | Handler contracts, scoped source readers and preflight | Both atomic SQL commit-store implementations, actual operation mutations, durable audit/outbox/terminalization and retry idempotency |
| CONT-06 | Open | Security matrix, chaos, benchmarks, telemetry, SLO, backup/restore, canary and sign-off |
| KF06-FINAL | Blocked | All prior gates and signed release acceptance |

## 5. Local audit and evidence commands

Run the static closure auditor before attempting Cargo:

```bash
python3 scripts/kf06_closure_audit.py --report conformance/kf06/closure-audit.json
python3 -m pytest -q scripts/tests
```

The auditor exits non-zero while repository blockers exist. Its report is explicitly `STATIC_SOURCE_AUDIT_ONLY`; it does not certify runtime behavior. After Wave 0, run the native commands in Wave 1 and the live DB/chaos/performance suites added by the corresponding increments.

## 6. Status vocabulary

- `SOURCE_CANDIDATE`: implementation source exists; native execution may still be unverified.
- `NATIVE_PASS`: pinned toolchain compile, format, tests, doc tests and Clippy pass for the exact revision.
- `LIVE_DB_PASS`: both pinned DB engines pass migrations, conformance and race tests for the exact revision.
- `RUNTIME_QUALIFIED`: host composition, multi-process failure and operational gates pass.
- `PRODUCTION_ACCEPTED`: all preceding gates pass and release owner signs the immutable evidence bundle.

No earlier state implies a later one. KF06 remains `NOT_ACCEPTED_BLOCKED` until `PRODUCTION_ACCEPTED` is evidenced.
