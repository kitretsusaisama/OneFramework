# KF05 CONT-02 through CONT-06 — Completion and Qualification Record

**Source status:** implemented candidate assembled  
**Qualification status:** source-conformance passed; native/runtime qualification not run  
**Release status:** `NOT_ACCEPTED_BLOCKED`

## Scope completed in the source candidate

- CONT-02: canonical tenant/platform coordination scope, typed fencing generation, durable PostgreSQL/MySQL epoch-plus-lease authority, exact-generation renewal/release, expiry rejection, and resource-side same-transaction validation. Added an upgrade migration that expires counter-only legacy rows.
- CONT-03: Redis asynchronous multiplexed adapter, Lua-atomic admission/local generation, Redis Cluster hash-slot-safe key construction, compare-token lifecycle, and explicit capability limits for missing managed pool/reconnect and durable resource fencing.
- CONT-04: exact acquisition handles for unique jobs and scheduler locks, compare-token cache release, fail-closed cluster-mode check in the worker example, and fractional TTL ceiling. Job lease heartbeat and separately authorized break-glass release remain open.
- CONT-05: fenced leader-coordinator composition, lease-token identity, freshness-aware observations, and cancellation/panic-safe process-local singleflight with follower timeout.
- CONT-06: source-conformance guard, ignored live DB/Redis integration tests, security/operations runbook, and explicit release-gate reporting.

## Additional correctness corrections

1. The database authority row now stores both `last_epoch` and `lease_expires_at`. Allocation is denied while the current durable lease is live. Renew/release require the exact still-live generation.
2. A resource transaction locks and checks the authority epoch and expiry together, then holds the authority row until commit. A transaction that acquired this authorization before expiry may complete while holding the row; successor allocation waits. Keep these transactions strictly bounded and do not perform network calls inside them.
3. Expiry is checked even before a successor token is allocated. This closes the counter-only gap where an old token could otherwise remain accepted after its TTL but before another worker obtained a newer epoch.
4. The Redis admission handle is revalidated after the database round trip, and the durable DB lease is renewed again after that round trip. Ambiguous outcomes fail closed; the database TTL is the final safety boundary.
5. MySQL and PostgreSQL migration `20261121000005_kf05_fencing_lease_expiry` expire legacy counter-only rows at cutover. Workers must reacquire after the migration.

## Evidence generated in this environment

| Evidence | Result | What it proves |
|---|---:|---|
| CONT-01 source guard | 20/20 | Required CONT-01 source markers/invariants are present |
| CONT-02..06 source guard | 50/50 | Required CONT-02..06 source markers/invariants are present |
| Repository Python regression suite | 76 passed | Existing Python regression scripts/tests pass |
| Rust compile / rustfmt / Clippy | Not run | Toolchain unavailable |
| PostgreSQL live integration | Not run | Endpoint/client unavailable |
| MySQL live integration | Not run | Endpoint/client unavailable |
| Redis live integration/failover | Not run | Server/endpoint unavailable |

Source guards do not prove Rust compilation, SQL execution, multi-process behavior, failover safety, or production performance.

## Hard blockers and remaining work

- `cargo`, `rustc` and `rustfmt` are absent in the execution environment.
- The workspace declares `crates/build` and a workspace dependency for it, but `crates/build/Cargo.toml` is absent from the uploaded repository. Root workspace metadata/build cannot be qualified until that missing crate is restored or the workspace is corrected.
- No PostgreSQL, MySQL or Redis server/endpoint was available. SQL migrations, row-lock semantics, RLS, concurrency races and failover behavior remain unverified at runtime.
- Redis has no bounded managed pool or verified reconnect lifecycle in this increment. Its local generation is not the durable resource fence.
- Unique-job renewal/heartbeat for handlers that outlive their TTL is not integrated. The example worker currently refuses to run handlers because its authenticated `JobClaimBroker` bootstrap is not provisioned; this prevents a real end-to-end heartbeat qualification.
- MySQL does not provide the PostgreSQL-style RLS boundary used here. A shared MySQL credential is not a hard hostile-tenant isolation boundary.
- Coordination ports still use string errors rather than a complete typed error taxonomy.
- Multi-process leader integration, chaos/failover tests, contention/latency benchmarks, measured SLOs and deployed metrics/alerts remain open.

## Native qualification commands

First restore `crates/build/Cargo.toml` and the crate sources (or correct the workspace/dependency graph), then run from the repository root:

```bash
cargo metadata --no-deps
cargo fmt --all -- --check
cargo test -p adapters --features postgres,mysql
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

After applying migrations to dedicated test databases:

```bash
DATABASE_URL=... cargo test -p adapters --features postgres --test kf05_fencing_authority_tests -- --ignored --nocapture
MYSQL_URL=... cargo test -p adapters --features mysql --test kf05_fencing_authority_tests -- --ignored --nocapture
REDIS_URL=... cargo test -p adapters --features redis --test kf05_redis_lock_tests -- --ignored --nocapture
```

The Rust commands are qualification instructions, not commands executed for this report.

## Release decision

KF05 CONT-02 through CONT-06 have a coherent source implementation candidate and source-level evidence. KF05 is **not production accepted** until native build, real DB/Redis integration, multi-process concurrency/failover, security isolation, performance and operations gates have passing retained evidence and release-owner approval.
