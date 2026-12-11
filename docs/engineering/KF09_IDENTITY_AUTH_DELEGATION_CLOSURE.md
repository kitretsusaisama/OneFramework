# KF09 — Identity, Authentication, Sessions, Authorization and Delegated Authority

**Audit date:** 2026-11-22  
**Disposition:** `NOT_ACCEPTED_BLOCKED`  
**Assessment class:** source implementation and static regression audit; native and live-infrastructure qualification not executed.

## Executive verdict

KF09 now has materially stronger source-level security controls, but it is not complete end to end. The current source implements a strict inbound HS256 JWT profile with durable token revocation adapters, live principal/membership checks, durable server-session adapters, a bounded Ed25519 compact-JWS federation verifier, tenant-scoped delegation persistence, and a durable tenant-scoped authorization grant model for PostgreSQL/MySQL.

The adversarial pass found and repaired two broader authorization defects:

1. Production self-service registration could create an active membership for an arbitrary caller-supplied tenant UUID. Staging/Prod registration is now denied until a tenant-controlled invitation/enrollment flow exists.
2. A module's global capability catalog was being copied into each authenticated member's access snapshot. That catalog describes available operations; it is not a principal's authorization grant set. Production/Staging now hydrate snapshots from durable direct and role grants; Dev/Test retain their broad catalogue only as fixture behavior.

The consequence is intentional: membership is no longer treated as blanket application privilege. The grant model and mutation service now exist, but the first-operator bootstrap path and supported tenant administration API are still missing, so a clean production deployment cannot provision its first manager through an approved end-user flow.

## 1. Implemented source changes

### 1.1 Authentication and JWT

- Strict HS256 verification, no algorithm negotiation, no `none`, rejection of `crit` and unsupported critical header behavior.
- Minimum 256-bit HMAC keys, bounded key ring, explicit `kid`, active/previous key configuration and key rotation support.
- Strict issuer/audience validation in the host's `app.jwt` path; mandatory `iat`, `exp`, `jti`, bounded token lifetime, `nbf`, subject/issuer/audience bounds and future-`iat` rejection.
- Issuer/JTI token revocation and issuer/subject issued-before revocation contracts.
- PostgreSQL and MySQL durable revocation adapters and corresponding reversible migration pairs plus SQLx migration mirrors.
- Production host refuses process-local JWT revocation storage when JWT interop is enabled.
- Logout reports revocation failures instead of claiming successful logout.
- Password reset revokes PATs, JWT subject tokens and server sessions before password replacement. This remains a sequence of separate persistence operations, not a single atomic credential transaction; see open blockers.
- Present but malformed JWT tenant claims fail closed; they are not silently treated as absent and mapped to a default tenant.
- JWT/PAT resolution re-reads the principal and active membership.

### 1.2 Sessions and identity lifecycle

- Session IDs are 256-bit random opaque identifiers; the store contract distinguishes create from update and prevents save from recreating a deleted session.
- Session adapters expose atomic touch, rotate, mutate, consume and principal-session deletion operations.
- Exact idle/absolute expiry deadlines are treated as expired; future/corrupt timestamps are rejected.
- HTTP session-consuming routes use a live authority middleware that rechecks current principal status and tenant membership before handlers.
- Stale session state is removed, cookie clearing is attempted, and cleanup/storage failure does not silently downgrade to anonymous success.
- Login destroys a pre-authentication session and creates a new authenticated session ID.
- Staging/Prod require a configured stable `EGHIL_SESSION_SECRET` of at least 32 bytes when sessions are enabled. Per-boot random secret fallback is limited to Dev/Test or when sessions are disabled.

### 1.3 Authorization and tenant boundaries

- Durable authorization domain separates tenant roles, role-capability grants, membership-role assignments and direct capability grants. Membership itself never implies a capability.
- Both SQL adapters enforce actor membership, target membership/role state, database-clock expiry, immutable grant identity and one-way actor-attributed revocation. PostgreSQL sets the transaction-local RLS tenant context; MySQL predicates tenant IDs on each operation.
- Authorization mutation and `authorization_audit_events` insertion share one transaction. Audit rows are append-only at the database layer, include actor/action/subject/metadata and a SHA-256 payload digest, and require an active tenant member as actor. This is not a hash chain or privileged-DB tamper-proof archive.
- The snapshot hydrator combines active direct and role-derived grants, OR-of-AND ABAC conditions, scope paths, earliest expiry and the authoritative authorization revision under a repeatable-read view. Login/PAT/JWT/live-session resolution rehydrates; storage failures deny.
- A verified-host administration service checks distinct role-management, capability-grant and role-assignment capabilities. It is registered in the host service registry, but no public management API or clean-install bootstrap flow exists yet.

- Scope hierarchy validation rejects cross-tenant parent/child relationships and tenant-mismatched scope grants.
- Login, PAT and JWT hydration check current active tenant membership.
- Public self-service registration is limited to Dev/Test. Staging/Prod registration returns a denial rather than allowing the supplied tenant UUID to create an active membership edge.

### 1.4 Federation

- Replaced caller-supplied `signature_valid: bool` with a `VerifiedFederatedClaims` type that cannot be constructed through the public claim-mapping path.
- Added bounded compact-JWS verification using configured Ed25519/EdDSA public keys; verifies the signature over the original compact signing input before mapping claims.
- Enforces bounded token size, key count, `kid`, token lifetime, issuer/audience, claim lengths, group mapping rule count and duplicate mapping rejection.
- Added Rust tests for signed-token verification, tampering, disallowed algorithms, expiry, audience mismatch and mapping limits.

This is a deliberately narrow local Ed25519 JWS validation profile. It is **not** full OIDC or SAML federation.

### 1.5 Delegated authority and agent execution

- Added PostgreSQL/MySQL durable delegation grant adapters, tenant-composite parent foreign keys, payload digests, append-only grant payload posture and one-way revocation tombstones.
- PostgreSQL grant operations bind the tenant RLS context; MySQL operations use tenant-qualified predicates and tenant-composite constraints.
- Child issuance validates attenuation, expiry, tenant, parent identity and depth, and locks the ancestor chain to serialize child creation against revocation.
- Resolution revalidates the complete persisted parent chain and rejects revoked/missing/expired ancestors.
- Authorization time is obtained inside trusted service/runtime code; callers cannot backdate the authorization check.
- Host registers the durable delegation authority service and refuses an in-memory fallback in production.
- Agent execution tool steps require `Running`; completion requires `Running` and bounded summaries.
- Raw delegation mutation methods remain crate-private pending a host-verified human issuer/workload identity adapter. The runtime method authorizes/accounts for a tool step but does not itself execute an external tool; the external dispatcher still needs a fenced/idempotent effect contract.

## 2. Additional adversarial findings repaired in this increment

| Finding | Risk | Repair |
|---|---|---|
| Arbitrary public registration tenant UUID | Cross-tenant self-enrollment / tenant takeover | Staging/Prod public registration now denies until an invitation/enrollment authority exists |
| Global capability catalog copied to all users | Membership becomes blanket privilege | Staging/Prod hydration now loads direct/role grants; catalog remains Dev/Test fixture only |
| Durable session store with ephemeral cookie/CSRF secret | Restart or replica switch invalidates live sessions unpredictably | Stable configured 32-byte session secret is mandatory for Staging/Prod when sessions are enabled |
| Outdated authentication route docs said JWT was out of scope | Misleading security/configuration documentation | Updated module contract to match the implemented optional inbound JWT path |
| Process-local credential throttling | Replicas could independently admit guesses; process restart reset the limiter | Added shared Redis token-bucket adapter, one store across HTTP throttle layers, and Staging/Prod boot refusal without the shared backend |
| Caller-controlled forwarding/rate identity | `X-Forwarded-For`, `X-Rate-Key` or arbitrary bearer text could select or rotate limiter buckets | Derive identity from the accepted TCP peer; trust forwarded addresses only from configured immediate proxies; ignore `X-Rate-Key` and bearer text |
| Single combined source/account bucket | Source rotation could evade account abuse limits; account-only limits could be abused to starve unrelated source budgets | Add separate hashed account, source and account/source-pair token buckets |
| Limiter backend outage semantics | Backend failure could be misreported as quota exhaustion or accidentally downgraded | Distinguish `429` quota from `503` backend failure and fail closed without local fallback |

## 3. Remaining blockers — KF09 cannot be accepted

### Critical — authorization model

1. **No secure first-operator bootstrap path or supported tenant administration API.** The durable grant schema/store and verified-host administration service now exist, but a clean production tenant cannot create its first manager grant through an authenticated path. Provide one-time offline provisioning or a signed external bootstrap authority; do not add a public bootstrap bypass. Expose API/UI only after a verified host execution context and CSRF/step-up policy are wired end to end.
2. **No tenant-controlled production enrollment.** Implement invitation or enrollment claims bound to tenant, issuer, subject/email verification, expiry, single-use consumption, replay protection and atomic membership creation. Do not reopen arbitrary UUID self-enrollment.
3. **No verified delegation mutation actor.** Implement host-authenticated root grant issuance, child delegation and revocation APIs. Bind human issuer to a live principal/session plus appropriate tenant admin capability; bind agent delegation to cryptographically authenticated workload identity, not a caller-supplied UUID.
4. **No actual agent tool effect dispatcher.** Connect durable grant resolution and mutation to a supervised tool dispatcher. The side effect must be coupled to idempotency, resource-scoped KF05 fencing, audit and durable step intent/outcome. Close the grant-revocation race at the actual effect boundary; a check before an external network call alone is insufficient.

### High — credential and federation lifecycle

5. **Password reset is not atomic.** PAT revocation, JWT subject cutoff, session deletion and password replacement are separate operations. A concurrent login can race between revocation and password replacement and create a fresh session under the old password. Introduce a credential-version or principal-auth-epoch barrier, lock/transaction boundary and recheck it when issuing sessions/tokens. Test reset-vs-login across multiple processes.
6. **Distributed credential throttling is source-implemented but not operationally qualified.** Admission, named route and credential endpoints now share one injected async `RateLimitStore`; Staging/Prod require Redis, the adapter uses an atomic Lua token bucket with Redis server time, and credential endpoints apply separate hashed identity, source and source/identity-pair dimensions. Socket peer identity is authoritative, and forwarded addresses are trusted only from configured immediate proxies. The live Redis atomicity test is present but ignored unless a dedicated Redis service is supplied. Redis restart, persistence/replication, failover, memory-pressure, TLS/network ACL and multi-instance qualification remain open.
7. **Federation is not integrated with login.** There is no complete OIDC discovery/authorization-code flow, `state`/`nonce` validation, PKCE, remote JWKS refresh/rotation, SAML, persistent external-subject identity mapping, account-linking policy or federated logout/session invalidation. Only the local Ed25519 JWS verification/mapping primitive exists.
8. **JWT issuer profile is symmetric HS256.** For third-party identity providers, configure a separate asymmetric issuer/JWKS profile rather than distributing a shared HMAC secret. Reject duplicate JSON member names and add cross-library parser interoperability tests.
9. **Revocation retention/cleanup is not qualified.** Define bounded retention and safe purge for expired JTI rows; prove that subject cutoffs remain authoritative and purge never weakens a still-live token's status.
10. **Email verification policy is not mandatory.** Confirm the product policy. If email verification is required for access, gate login and token issuance on `email_verified_at` and test the verification/reset races.

### Operational and qualification

11. Restore the exact missing `crates/build` source or approve a reviewed retirement/migration ADR. Do not invent a placeholder.
12. Run locked Rust 1.92.0 metadata, format, check, test, doc-test and Clippy gates. The current environment has no `cargo`, `rustc` or `rustfmt`.
13. Execute PostgreSQL 16 and MySQL live suites with restricted principals, RLS, transaction races, revocation consistency, deadlocks, failover, migration rollback and multi-process concurrency. No live database services are available in this environment.
14. Add reusable identity/session/JWT/delegation cross-adapter conformance fixtures and repeatable environment-gated tests.
15. Validate session cookie/CSRF behavior across rolling deploys, replica changes, secret rotation and restore. The secret requirement is source-enforced but native/live qualification is outstanding.
16. Add security telemetry without leaking credentials: failed auth dimensions, account lockout, token revocation lag, invalid federation signatures, stale sessions, delegation denials, grant-chain depth, policy revision age and enrollment abuse. Establish runbooks and SLOs.
17. The uploaded source archive has no Git metadata; commit ancestry and commit-bound evidence cannot be established.

## 4. Verification evidence

| Check | Result | What it proves |
|---|---:|---|
| `python scripts/kf09_identity_guard.py` | **87/87 passed** | Static source invariants only |
| `PYTHONPATH=. pytest -q scripts/tests` | **154 passed** | Repository Python audit/guard regression suite only |
| KF00 workspace audit | **4 blockers, 3 warnings** | Confirms missing `crates/build`, absent Git metadata and unavailable native toolchain |
| KF06 closure audit | **NOT_ACCEPTED_BLOCKED** | Confirms upstream workflow/runtime blockers remain |
| KF09 increment patch dry-run against the prior KF09 worktree | **PASS** | Incremental patch applies cleanly to the exact prior snapshot and key output files match byte-for-byte |
| Rust unit tests added, including rate-limit bucket-dimension properties and Redis concurrency | **Not run** | `cargo`/`rustc` unavailable; the live Redis test is explicitly ignored absent `EGHIL_TEST_REDIS_URL` |
| PostgreSQL tests | **Not run** | No live PostgreSQL service/client available |
| MySQL tests | **Not run** | No live MySQL service/client available |
| Redis live multi-connection test | **Not run** | No Redis server/client available; test remains ignored by default |
| Multi-process/chaos/performance | **Not run** | No qualified runtime environment/evidence |

### Commands to run in a qualified environment

```bash
python scripts/kf09_identity_guard.py
PYTHONPATH=. pytest -q scripts/tests
cargo +1.92.0 metadata --locked --format-version 1
cargo +1.92.0 fmt --all -- --check
cargo +1.92.0 check --workspace --all-targets --all-features --locked
cargo +1.92.0 test --workspace --all-features --locked
cargo +1.92.0 clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo +1.92.0 test --workspace --doc --all-features --locked
```

Then run the environment-gated PostgreSQL/MySQL conformance, migration, RLS, reset-vs-login, grant/revoke-vs-tool-execution and multi-process race suites.

## 5. Release decision

**KF09 remains `NOT_ACCEPTED_BLOCKED`.** The durable authorization grant model and verified-host mutation service now exist at source level, but a clean production tenant still lacks an approved first-operator bootstrap and supported tenant administration API. A correct release also requires tenant enrollment authority, verified delegation actors, a fenced tool-effect dispatcher, an atomic credential-reset barrier, distributed authentication throttling, a complete federation login path (or a signed scope exclusion), and native/live database evidence. Static guard success is not a production release criterion by itself.
