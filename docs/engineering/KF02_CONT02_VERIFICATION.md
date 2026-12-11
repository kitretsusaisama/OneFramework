# KF-02 CONT-02 — Durable Job Fencing Continuation

**Status:** Source-level continuation implemented; KF-02 acceptance remains blocked.

## Scope completed in this continuation

- PostgreSQL, MySQL and in-memory claim/reclaim paths apply hard-deadline semantics. Deadline-expired work is terminalized instead of being claimed with an already-expired execution budget.
- Durable lease expiry is evaluated using database/store time. MySQL lease checks use `UTC_TIMESTAMP(6)`; caller host-clock cutoffs are not used for durable lease decisions.
- Reclaim increments the independent `claim_generation`; stale workers remain fenced even when retry attempts are refunded or the same worker name is reused.
- Fenced terminal operations require the current generation, owner, live lease and a live persisted job deadline.
- Tenant-scoped claim expiry sweeps remain tenant-scoped.
- Legacy ID-only `complete`, `fail`, `complete_for`, `fail_for` and `defer` methods fail closed. Tenant-scoped completion/failure helpers require the claimed `DurableJob` and delegate to fenced APIs.
- Unfenced administrative `kill` is restricted to unclaimed `pending`/`failed` work. Running work requires `kill_claim` with the live fence.
- The `EGHIL_JOBS_ENGINE_PATH=0` direct-handler bypass was removed from the worker example. Without a trusted issuer, the engine path denies execution rather than bypassing verification.
- Static guard and regression fixtures were extended for the deadline and compatibility mutation invariants.

## Verification performed

| Check | Result | Scope |
|---|---:|---|
| Python regression suite | **58/58 PASS** | `python -m unittest discover -s scripts/tests -v` |
| KF-02 contract audit | **38 PASS / 1 BLOCKER / 6 WARNINGS (45 checks)** | `python scripts/kf02_contract_guard.py` |
| Python syntax | PASS | `py_compile` for updated Python guard/test files |

The single KF-02 blocker is inherited `KF00-BUILD-001`: the workspace references `crates/build`, but that package is absent from the supplied archive. Do not create a stub or remove its consumers without a separate dependency/architecture decision.

## Not verified

- `cargo fmt`, `cargo metadata`, Rust compilation, Rust unit/integration tests, Clippy and feature/target matrices: **not run** (`cargo`, `rustc` and `rustfmt` are unavailable; `crates/build` is absent).
- Live PostgreSQL and MySQL migrations, locking behavior, time semantics and adapter parity: **not run**.
- Cross-replica replay races, signer key provisioning/rotation/revocation and external HTTP/CLI/worker authentication: **not qualified**.

## Remaining production blockers

1. `JobEngineRunner` still exposes a convenience signing path capable of signing a caller-supplied `DurableJob`. Remove that path and isolate the signer behind an authenticated claim broker that reloads and checks the current store claim, tenant membership and scope before signing.
2. A durable heartbeat/lease-extension API is not implemented. Until then, the 900-second lease is fixed and long-running jobs cannot renew ownership safely.
3. Production verifier bootstrap must prove that every replica uses the primary PostgreSQL replay store with the dedicated platform role. Add equivalent shared replay protection if MySQL is a supported production topology.
4. Signing keys must be provisioned and rotated through an operator-controlled secret manager/HSM/KMS path.
5. Complete the HTTP, worker, CLI, telemetry, SQL and WASM error-boundary/canary matrix.
6. Restore the exact missing `crates/build` package (or approve a separately reviewed full consumer migration), then run the full Rust and database qualification matrix.

**Disposition:** the lease generation, deadline/reclaim and legacy mutation source paths have been tightened, but KF-02 remains `BLOCKED`. KF-03 must not consume this phase as accepted.
