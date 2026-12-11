# KF10.10 — Trusted Execution Ingress

**Disposition: implementation candidate; KF10 remains NOT_ACCEPTED.**

This increment removes the graph dispatcher’s deprecated raw command-dispatch path and establishes a host-owned attestation boundary for HTTP, CLI and shell dispatch. It also makes the dispatcher revalidate identity itself instead of treating upstream route checks as a security guarantee.

The evidence in this report is source inspection and Python regression tests. It is not Rust compilation, SQL execution, cryptographic runtime qualification or multi-replica proof.

## 1. Security boundary

The current request path is:

1. HTTP authentication resolves the credential/session to a principal and optional tenant.
2. Tenant resolution compares the credential-bound tenant with the host/subdomain tenant when both exist. A mismatch is denied.
3. The route re-reads principal status and, for tenant-plane execution, the exact active membership before request-body buffering.
4. The route builds a fresh `ExecutionContext` using the registered handler's plane and execution profile.
5. `DispatchBus` independently repeats the live principal/membership check. This is the final host signing boundary and applies even when an internal caller bypasses the route helper.
6. `ContextIssuer` signs only a fresh builder-origin context. Guest snapshots and already-attested contexts cannot be promoted or re-signed.
7. The boot-pinned `ContextVerifier` validates issuer/key, audience, snapshot digest, signature, time bounds and replay nonce.
8. `CommandBus::dispatch_handler_verified` invokes the selected handler with the verifier-issued context.

The `DispatchBus` pins the signer, `PrincipalStore` and `MembershipStore` at application composition. Callers cannot choose a signing key or trust root.

### Plane invariants

- **Tenant plane:** a tenant must be present and the principal must have an active membership in that exact tenant.
- **Platform plane:** tenant context must be absent. Platform authorization is still evaluated by the Engine's authorization adapter; the ingress does not manufacture platform capabilities.
- **Edge plane:** a context may be tenantless or tenant-bound. If it carries a tenant, that principal must have active membership. Endpoint-specific edge/session/credential authority remains the route middleware's responsibility.
- All planes require an existing active principal at the final dispatcher boundary.

The checks are repeated immediately before signing. They are not yet atomically fenced with each database mutation. KF05 effect-boundary fencing is still required to eliminate the race where a membership is revoked after the final check but before a protected side effect commits.

## 2. Attestation signer and verifier

`examples/eghil-host-demo/src/context_security.rs` bootstraps a fixed host issuer and audience for this reference host. The private Ed25519 PKCS#8 DER is loaded from the file SecretProvider in Staging/Production. Development/Test can use an explicit environment override or a deterministic test-only key; that fallback is never selected for Staging/Production.

The issuer's public key is used to construct the process trust root. The trust root is not independently distributed in this increment, and there is no overlapping-key rotation window. That remains a production key-management gap.

### Staging/Production secret files

Set `EGHIL_SECRETS_DIR` to a private mounted directory containing:

| File | Content | Requirement |
|---|---|---|
| `context-attestation-ed25519.pkcs8.hex` | Hex-encoded Ed25519 PKCS#8 DER signing key | Required |
| `context-replay-database-url` | PostgreSQL connection URL for replay storage | Required |

The host validates both paths before opening secret material. Files must be regular, non-symlink files contained under the canonical secret root, between 1 and 4096 bytes, and must not grant group/other permissions or owner execute (expected mode `0600` or stricter, such as `0400`). The secret directory must not be group/world writable. The signing key's temporary decoded DER buffer is overwritten after import; `eghil_core::Secret` also wipes its own backing allocation on drop.

The replay URL must use `postgres://` or `postgresql://` and contain exactly one lowercase `sslmode=verify-full` query parameter. `require`, `prefer`, duplicate `sslmode` values, uppercase parameter aliases and URLs without TLS verification are refused.

The replay URL must authenticate directly as `eghil_platform`. The startup probe requires both `session_user` and `current_user` to equal `eghil_platform`, and requires `pg_is_in_recovery() = false`. A URL that connects as another role and performs `SET ROLE eghil_platform`, or that points to a read-only standby, is refused.

The replay adapter uses a separate PostgreSQL pool from the host's ordinary application pool. Its table is platform-only, FORCE RLS is enabled, and the role must not be superuser or have `BYPASSRLS`. Do not reuse tenant credentials or the general application pool for this table. A host-owned supervisor starts the cleanup worker; the worker waits 30 seconds before its first tick and then prunes expired rows in batches of 10,000, capped at 100,000 rows per pass. Missed ticks are skipped. Worker panic/exit is observed by a `JoinSet` supervisor and restarted with exponential backoff capped at 30 seconds. Aborting the supervisor drops its `JoinSet` and aborts the child; the host aborts and joins the supervisor during shutdown. Database errors are logged and retried on the next tick without making nonce verification depend on cleanup.

### Startup replay qualification

`PgContextReplayGuard::startup_check` performs a rolled-back transaction that:

- verifies `session_user` and `current_user` are the exact platform role;
- verifies the database is a writable primary;
- inserts a synthetic expired nonce;
- executes the same `INSERT .. ON CONFLICT DO UPDATE .. WHERE expires_at <= now()` path used to reserve a replay nonce;
- requires a returned update result;
- deletes the probe row to validate the cleanup permission used by the reaper; and
- rolls the transaction back so no probe row remains.

This tests the pool role and the replay table's insert/update/delete/RLS path. It does not prove cross-region failover behavior, synchronous replication configuration, or the absence of split-brain writes; those require deployment-level qualification.

Development/Test uses `InMemoryContextReplayGuard` and emits an explicit warning that multi-replica execution is not qualified. This is acceptable for local harnesses only.

## 3. Runtime wiring

- `HostContextSecurity::bootstrap` is a boot dependency in `run()`.
- `KernelProvider` injects the configured `ContextVerifier` into the production `Engine`.
- `DispatchBus` receives the same boot-pinned `ContextIssuer` and the live principal/membership stores.
- The harness uses `development_only()` and an in-memory replay guard. It does not change production configuration.
- The legacy raw `CommandBus::dispatch_handler` call has been removed from the host wrapper. The wrapper calls `verify_context` and then `dispatch_handler_verified`.

The graph HTTP route rechecks membership before reading the request body and rejects a credential/host tenant mismatch. The `eghil call` and shell paths use the shared live-identity helper, while the `DispatchBus` check ensures those helpers are not the sole security boundary.

## 4. Worker status

Worker execution remains deliberately disabled. The worker binary still fails closed because a production `WorkerAuthenticator` and `JobClaimBroker` bootstrap are not configured. Enabling a worker loop without binding the authenticated worker identity, tenant job claim, lease generation, command context and effect-fence token would create a second trusted-ingress path that bypasses the HTTP guarantees.

A separate increment must compose the worker secret, authenticated broker, tenant-bound claim context, heartbeat/renewal, cancellation, retry/dead-letter handling and KF05 effect fencing. This increment does not claim worker ingress is complete.

## 5. Files changed

- `examples/eghil-host-demo/src/context_security.rs` — host signer/verifier bootstrap and protected production secret loading.
- `examples/eghil-host-demo/src/lib.rs` — production/harness composition and secret provider wiring.
- `examples/eghil-host-demo/src/host.rs` — Engine verifier injection.
- `examples/eghil-host-demo/src/routes.rs` — signer/identity pinning, final membership recheck and verified dispatch.
- `examples/eghil-host-demo/src/graph_routes.rs` — pre-body tenant mismatch and live membership check.
- `examples/eghil-host-demo/src/call.rs` — direct-dispatch regression coverage and shared identity check.
- `examples/eghil-host-demo/src/shell.rs` — shared identity check.
- `crates/adapters/src/database/postgres/context_replay.rs` — platform-role, primary and insert/update/delete startup probe plus bounded pruning query.
- `scripts/kf10_increment_10_guard.py` and `scripts/tests/test_kf10_increment_10_guard.py` — source-contract guard and tests, including supervisor ownership/restart/backoff and shutdown assertions.

## 6. Verification performed

| Check | Result | Meaning |
|---|---:|---|
| KF10.10 trusted-ingress source guard | 18/18 | Source contracts inspected, including supervised bounded nonce cleanup |
| KF10 legacy tenant guard | 80/80 | Existing KF10 contracts remain green |
| Python regression suite | 169/169 | Passed on the packaged source revision |
| TOML parsing | 6/6 | Workspace, host, adapter, policy and migration manifests parsed |
| Python compileall | PASS | Script syntax compilation passed |
| TOML parsing | 6/6 | Workspace, host, adapter and policy/migration manifests parsed |
| KF-00 repository audit | Blocked: 4 | Missing `crates/build` remains |
| KF-01 architecture audit | Blocked: 2; 181 warnings | Missing `crates/build`; ownership/canonicality review remains open |
| Rust compile/test/fmt/Clippy | NOT RUN | Cargo/rustc/rustfmt unavailable |
| PostgreSQL runtime / RLS / TLS | NOT RUN | No `psql` or live DB available |
| MySQL runtime | NOT RUN | No MySQL client/live DB available |
| Multi-replica replay race | NOT RUN | Requires a real shared primary and parallel hosts |

## 7. Remaining acceptance blockers

1. Worker ingress: production `WorkerAuthenticator` and `JobClaimBroker` are not composed; worker remains disabled.
2. Key lifecycle: no overlap rotation, key revocation rollout or independently distributed trust-root file yet.
3. Effect fencing: membership/principal rechecks are not transactionally coupled with every protected side effect. KF05 fencing is required.
4. Edge-plane endpoint authority: session/credential revocation and edge-specific authority remain owned by route middleware and broader KF09 controls.
5. Resource coverage: tenant upload/download and graph multipart remain 501; additional model, cache, outbox, event, idempotency, search, audit, analytics and read-replica consumers still require tenant-bound integration.
6. Operational PostgreSQL: Staging/Production need the migrated primary replay table, dedicated `eghil_platform` credential, protected secrets and verified TLS.
7. Native qualification: Cargo/Rust, psql and mysql clients were unavailable. No live database test or Rust test result is claimed.
8. Workspace architecture: missing `crates/build` and KF00/KF01 blockers remain; architecture review warnings are not cleared by this increment.

**Acceptance decision:** KF10.10 is a source implementation candidate only. KF10 remains NOT_ACCEPTED. KF11 must not start on the assumption that HTTP/worker trusted ingress is production-complete.
