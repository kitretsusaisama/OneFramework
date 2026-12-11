# KELSON KF09 — Increment 03: Distributed Credential Throttling

**Disposition: `NOT_ACCEPTED_BLOCKED`**  
**Scope of this increment:** shared distributed admission/route/credential throttling and trustworthy client identity. This is a source-level implementation increment, not KF09 closure.

## Executive result

The previous KF09 authorization worktree already contained strict token verification, durable revocation, sessions, federation signature verification, durable delegation records, tenant-scoped role/direct capability grants and request-time grant hydration. The previous remaining list included production-safe distributed throttling. This increment adds a shared async rate-limit port and Redis-backed atomic token buckets, then tightens client identity and credential-specific abuse controls.

The result passes the repository's **87/87 KF09 source guards** and **154/154 Python regression tests**. Native Rust compilation, Rust tests, and live Redis/PostgreSQL/MySQL qualification were not run. The KF00 integrity audit remains blocked by the missing `crates/build` workspace package.

## Implemented changes

### 1. Shared async rate-limit contract

`platform/keel-core/src/secret.rs` now defines the asynchronous `RateLimitStore` contract. It separates:

- `Ok(true)`: request admitted;
- `Ok(false)`: policy quota exhausted;
- `Err`: limiter backend or policy operation failed.

Callers must fail closed on `Err`; they must not reinterpret backend failure as quota exhaustion or silently fall back to local memory.

### 2. Redis adapter

New adapter: `crates/adapters/src/coordination/rate_limit.rs`.

- Executes the bucket update as one atomic Redis Lua `EVAL` operation.
- Uses Redis `TIME`, not application clocks.
- Uses a token bucket with capacity and refill rate supplied by the caller.
- Preserves a monotonic effective timestamp when Redis wall clock moves backwards.
- SHA-256 hashes caller-provided bucket identities before key construction.
- Computes key expiry so a depleted bucket is not removed before a full refill window plus a safety margin.
- Enforces a finite Redis `maxmemory` and `maxmemory-policy noeviction` at startup.
- Bounds connection, probe and command timeouts; backend timeout/error is propagated.
- Includes an ignored live multi-connection concurrency test, requiring a dedicated Redis service and `EGHIL_TEST_REDIS_URL`.

**Deployment boundary:** this adapter uses a standalone Redis multiplexed connection. It does not implement Redis Cluster routing. TLS/network ACL, persistence/replication behavior and failover semantics are not qualified in this increment.

### 3. One backend instance across HTTP throttle layers

The host creates one `Arc<dyn RateLimitStore>` and injects the same instance into:

- outer admission middleware;
- named route middleware;
- credential endpoints.

Staging/Prod refuse to boot without `EGHIL_RATE_LIMIT_REDIS_URL` or the configured `REDIS_URL` fallback. Dev/Test can use bounded process-local in-memory buckets. There is no production fallback to local state.

### 4. Defensible client identity

The host inserts the actual accepted TCP socket peer into every request's `ConnectInfo` extension. The rate-limit identity resolver:

- uses the socket peer as the source identity;
- trusts `X-Forwarded-For` only when the immediate TCP peer matches configured trusted proxy ranges;
- traverses a trusted proxy chain from the right, skipping configured trusted hops;
- ignores `X-Rate-Key` entirely;
- does not use arbitrary `Authorization: Bearer` text as the rate-limit identity, because a caller could rotate fake tokens to evade an IP bucket;
- does not trust forwarding headers if the socket peer is unavailable.

The default CORS allow-header list no longer advertises `X-Rate-Key`.

### 5. Three independent credential dimensions

The credential throttle derives three separate SHA-256 bucket keys:

| Dimension | Capacity | Refill | Purpose |
|---|---:|---:|---|
| Normalized account/credential identity | 10 | 10 per 300 sec | Stops source-IP rotation from bypassing account-level abuse controls |
| Accepted source peer | 60 | 1 per sec | Stops spraying many account names from bypassing source-level controls |
| Source + account pair | 5 | 5 per 60 sec | Limits repeated attempts from one source against one identity |

The raw email, token, principal identifier and IP are not stored as Redis keys. All credential endpoints use the same helper. Account-wide throttling is a soft token-bucket quota, not an account-lockout state machine.

### 6. Error and privacy semantics

- A real exhausted quota returns `429` where endpoint semantics allow it.
- A rate-limit backend error returns `503`; it is not mislabeled as a user quota violation.
- Password-reset and verification request flows preserve enumeration-safe response behavior when an actual quota is exhausted.
- Backend failure remains visible as a service failure rather than silently passing through or downgrading to a local bucket.

## Verification performed

| Check | Result |
|---|---:|
| `scripts/kf09_identity_guard.py` | **87/87 passed** |
| `python -m pytest scripts/tests -q` | **154 passed** |
| `scripts/kf00_repo_audit.py` | **Blocked: 4 blockers, 3 warnings** |
| Rust formatting/check/test/Clippy | Not run: `cargo`, `rustc`, `rustfmt` unavailable |
| Live Redis concurrency/restart/failover | Not run: Redis server/client unavailable |
| Live PostgreSQL/MySQL qualification | Not run: database services/clients unavailable |

### KF00 blockers

1. `crates/build/Cargo.toml` is a declared workspace member but is missing.
2. Root workspace local dependency `build` points to missing `crates/build`.
3. `examples/multi-tenant-saas` has the same missing local dependency.
4. `Cargo.lock` contains `build@0.1.0` with no matching manifest.

Warnings: no Git metadata in this archive; Cargo and rustc are unavailable. No commit-bound evidence or native qualification can be claimed.

## Remaining KF09 work

This increment does **not** close the other outstanding KF09 work:

1. Secure first-operator bootstrap using an offline one-time provisioning mechanism or signed external bootstrap authority, with replay-safe consumption and audit. No public unauthenticated admin route should be added.
2. Tenant authorization management API/UI with verified human/host context, CSRF and step-up controls, pagination and audit access.
3. Tenant-controlled invitations/enrollment with subject binding, expiry and atomic single-use consumption.
4. Authenticated delegation root/child/revocation lifecycle and a supervised tool dispatcher using KF05 resource-scoped fencing, idempotency and durable intent/outcome.
5. Atomic or monotonic-epoch protected password reset, PAT/JWT/session revocation and credential issuance; reset-vs-login race proofs.
6. Redis live concurrency, restart, memory pressure/OOM, noeviction, failover and multi-instance tests; Redis TLS, network ACL, persistence/replication and restore operations.
7. Full OIDC login lifecycle (discovery, authorization code + PKCE, state/nonce, remote JWKS rotation/cache, persistent identity mapping, linking and logout), or an explicit supported-scope decision.
8. JWT duplicate JSON member rejection, revocation retention/purge proof, verified-email policy, and cross-adapter tests.
9. Live PostgreSQL/MySQL RLS, locking, race, migration and failover qualification.
10. Restore the exact `crates/build` source or approve a reviewed retirement/migration ADR; then run the Rust 1.92.0 native matrix.

## Acceptance decision

**KF09 remains `NOT_ACCEPTED_BLOCKED`.** Source guards and Python regressions verify static contracts only. Acceptance still requires native Rust build/test evidence, live shared Redis and database tests, secure first-operator provisioning, verified administration/delegation lifecycle, atomic credential revocation semantics and operational failure evidence.
