# KF06 CONT-05-04-02-02-01 — Qualification record

**Status:** source-conformance candidate
**Release:** `NOT_ACCEPTED_BLOCKED`
**Increment:** operation-specific recovery-handler contracts and source preflight

## Evidence

The source guard checks the exact immutable handler binding keys, migration proof digest checks, manifest digest recomputation, exact scope/instance/record source reads in PostgreSQL and MySQL, quarantine and provider certainty contracts, stable resource-fence subject identities, commit-command binding and the atomic commit port requirements.

Python regression tests include the source guard and a mutation test that removes the MySQL source-store implementation. The guard is source inspection only; it is not a Rust parser, compiler or SQL execution test.

## KF13.01 follow-on source implementation

Both PostgreSQL and MySQL `WorkflowRecoveryOperationCommitStore` adapters are now present. The source path persists the projection and relevant attempt/checkpoint, workflow event, KF04 outbox intent, append-only audit record, terminal execution/attempt rows, fencing releases and an idempotent commit receipt in one SQL transaction. `get_receipt` and authenticated `reconcile_commit_receipt` are also implemented for uncertain commit acknowledgement. Worker host composition exposes governance, execution, source and commit storage ports to application modules.

## Not qualified / remaining implementation gates

- Rust formatting, Rust compilation, unit tests, doc tests and Clippy: `NOT_RUN_TOOLCHAIN_UNAVAILABLE` (`NOT_RUN`) (Cargo, rustc and rustfmt absent).
- live PostgreSQL source-read, lock-order, rollback, unique receipt and atomic commit tests: `NOT_RUN`.
- live MySQL source-read, lock-order, rollback, unique receipt and atomic commit tests: `NOT_RUN`.
- The application still must bind a production recovery authorizer, worker identity/authentication, provider replay gateway, quarantine verifier and immutable operation handlers. The host exposes persistence ports but does not invent these authorities.
- Host-supervised heartbeat/cancellation for active recovery execution is not wired.
- Tenant/platform adversarial integration, multi-process races, process-kill, DB failover, performance benchmarks and SLOs: `NOT_RUN`.

## Acceptance rule

Do not enable operator recovery based on source inspection alone. KF06 remains `NOT_ACCEPTED_BLOCKED` until native Rust and live dual-driver transaction/race/security evidence and release-owner approval are retained.
