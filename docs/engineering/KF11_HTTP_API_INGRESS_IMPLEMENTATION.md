# KF11 — HTTP/API Ingress and Boundary Implementation

**Disposition:** `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`  
**Updated:** 2026-11-23  
**Baseline:** `EGHIL-KF10-10-TRUSTED-EXECUTION-INGRESS-CANDIDATE.zip`  
**Evidence scope:** source inspection, Python/source-contract tests and static checks only

## 1. Executive assessment

KF11 now has a substantially stronger implementation candidate than the initial ingress slice. In addition to bounded HTTP admission, validation quotas, query/path ambiguity rejection, multipart accounting, API-version metadata and OpenAPI contracts, this increment adds transaction-bound idempotency receipts to both SQL execution backends and connects versioned HTTP mutations to the model runtime's database compare-and-swap path.

The important idempotency invariant implemented in source is: a durable reservation is acquired before handler execution; the SQL execution transaction locks and validates the exact fenced claim; domain mutations, audit/delta records and outbox rows are written; then the replay receipt is changed to `completed` in that same transaction immediately before commit. A failed transactional attempt rolls back the receipt with the business work, and a separate token-fenced cleanup removes only a still-reserved claim owned by that attempt. This closes the former check-then-store gap for effects actually contained in the SQL transaction. External effects must still be performed through the transactional outbox or an independently idempotent provider.

The sample versioned appointment mutation now has an end-to-end source path: GET emits a model/id/revision-bound ETag; the mutation ingress validates a single strong `If-Match` and carries the original revision through the idempotency fingerprint; the engine can replay a completed same-key request before handler CAS; and a fresh execution pins the caller's expected revision into the model store's atomic `WHERE id AND version` update. CAS loss maps to HTTP 412. OpenAPI and CORS describe the same contract.

**KF11 remains not accepted.** The archive has not been compiled or exercised against live PostgreSQL/MySQL or an HTTP server in this environment. In addition, route model binding currently resolves before the engine idempotency gate, so a retry whose resource is no longer resolvable (for example, a hard-deleted resource) can return 404 before reaching the completed replay. The appointment example uses a retained/soft-state row and does not prove this broader case. Other mutation handlers and legacy response DTOs still need a complete route-by-route audit. KF10 remains `NOT_ACCEPTED` and is a required predecessor.

## 2. Implementation map

| Surface | Files / area | Candidate behavior |
|---|---|---|
| Ingress admission | `platform/eghil-http/src/ingress.rs`, `middleware.rs` | Bounded target/path/query/header/body metadata; duplicate security-sensitive header rejection; strict framing/content-type checks; API-version/deprecation metadata; deterministic admission ordering |
| Network peer | `examples/eghil-host-demo/src/lib.rs` | Accepted socket peer is attached as `ConnectInfo` before router execution for trusted-proxy-aware rate limiting |
| Validation | `platform/eghil-validation/src/validator.rs` | Iterative budgets for depth, nodes, collection width, string bytes, schema fields and field-path expansion before rule execution |
| Pagination | `platform/eghil-http/src/pagination.rs` | Duplicate selector rejection, offset overflow protection, bounded cursor tokens and safe anchor identifiers |
| Multipart | `platform/eghil-http/src/upload.rs`, configuration and graph routes | Per-part and aggregate decoded-byte accounting; host request-wide body cap remains authoritative |
| Idempotency contract | `platform/eghil-engine/src/idempotency.rs`, `engine.rs`, `unit.rs` | SHA-256 request fingerprint; server-minted fenced claim; reservation/replay/conflict/in-progress state; token-fenced abandon on failed backend execution |
| PostgreSQL execution | `crates/adapters/src/database/postgres/{store.rs,tx.rs}` | Claim lock before handler; exact token/hash/status validation; receipt completion in same domain/audit/outbox transaction before COMMIT |
| MySQL execution | `crates/adapters/src/database/mysql/{store.rs,tx.rs}` | Equivalent claim/receipt transaction behavior; tenant claims use authenticated tenant pool registry and tenant-local idempotency relation |
| Idempotency schema | `database/migrations-pairs/20261123000001_kf11_transactional_idempotency.*`, migration mirrors, `database/tenant-migrations-mysql/0003_kf11_idempotency.sql` | Tenant/operation/key natural primary key, claim token, lease and completed result columns; MySQL tenant manifest/checksum and relation inventory updated |
| Model CAS | `platform/eghil-entities/src/runtime.rs` | `update_if_version` pins the caller's revision in the store update predicate; it does not silently replace it with a newer pre-read version |
| Versioned HTTP resource | `platform/eghil-http/src/cache.rs`, `platform/eghil-registry/src/lib.rs`, `examples/eghil-host-demo/src/graph_routes.rs` | Model/id-bound revision ETags; strict single strong version tag parser; version-column identifiers validated; host injects server-owned precondition metadata |
| Demonstrated route | `platform/eghil-repo-appointments/src/lib.rs`, `examples/app-appointments/src/lib.rs`, `examples/app-appointments/module.toml` | Appointment GET allowlists response fields and emits revision ETag; DELETE requires If-Match and uses `update_if_version`; authored stale-write and same-key replay tests |
| Contract surface | `automation/eghil-codegen/src/openapi.rs`, `platform/eghil-http/src/middleware.rs`, configuration | OpenAPI documents If-Match/ETag, 304/412/428 and version-tag grammar; CORS permits conditional request headers and exposes ETag |
| Regression guard | `scripts/kf11_ingress_guard.py`, `scripts/tests/test_kf11_ingress_guard.py` | 26 static source-contract checks; these are not native Rust or live integration evidence |

## 3. Important invariants and boundaries

### 3.1 Transaction-bound idempotency

The request fingerprint is SHA-256 over canonical JSON. Volatile host-resolved `_bindings` are excluded so a retry is not fingerprinted against mutable database lookup results; server-validated `_preconditions` are retained so a retry with a different original `If-Match` revision is not treated as the same request.

The reservation transaction and business transaction are separate by design. A reservation is committed first with a lease and random claim token. The SQL execution transaction then locks the reservation row with `FOR UPDATE` and verifies tenant scope, operation, payload hash, `reserved` state and exact token before invoking the handler. Domain state, audit/delta writes, outbox rows and the replay result are committed together. This means a crash before the execution transaction can be recovered after lease expiry; a crash during that transaction rolls back business writes and receipt completion; and a lost response after commit can be served from the completed receipt.

The engine attempts to abandon only the exact still-reserved token on failed execution. The delete is guarded by tenant scope, operation, key, payload hash, token and `status='reserved'`; it cannot erase a completed receipt after an ambiguous commit acknowledgement.

**Scope limitation:** this makes SQL-transactional effects replay-safe only when they are part of the backend's transaction. Email, webhooks, external payments, remote APIs or other irreversible side effects must be represented by a transactional outbox and processed idempotently by the downstream adapter. There is no general exactly-once guarantee for arbitrary external effects.

### 3.2 Versioned conditional mutations

Versioned ETags have the opaque form `"kr1.<revision>.<digest>"`; the digest binds the model, resource ID and revision. The ingress parser accepts exactly one strong tag and recovers the signed revision without comparing it with current database state. That ordering matters: an identical retry after successful mutation must reach the engine replay gate before handler CAS, rather than being rejected because the resource's current revision has advanced.

For a fresh execution, the appointment handler passes the original revision to `ModelRuntime::update_if_version`; the adapter's atomic update predicate is the final authority. If another mutation wins, the CAS miss maps to 412. A new idempotency key carrying an old revision therefore cannot overwrite a newer row.

**Coverage limitation:** only the demonstrated appointment mutation is currently proven through the complete route-to-handler-to-model-store source path. Every other versioned mutation route must be audited to ensure it consumes the reserved `_preconditions` metadata and uses the same atomic revision predicate. The registry validates `version_column` as a bounded identifier and limits `require_if_match` to mutation methods with a versioned binding.

### 3.3 Replay-before-binding gap

The HTTP graph dispatcher still resolves declared model bindings before calling the engine. This is necessary for existing handler contracts and current route-level authorization/context, but it means a binding miss (notably a hard-deleted resource) can return 404 before the engine has a chance to find a completed idempotency receipt. The supplied appointment cancellation is a state transition that keeps the row resolvable, so its same-key retry test does not close this general case. Before production acceptance, the architecture needs either a safe pre-binding replay lookup that is bound to the authenticated tenant/operation/request fingerprint, or a deferred binding mechanism executed only after the engine replay decision.

## 4. Ingress defaults and request limits

| Input | Default / enforced rule |
|---|---:|
| Request target | 8 KiB |
| Path | 4 KiB |
| Query | 4 KiB |
| Header field count | 100 values |
| Aggregate header name/value bytes | 32 KiB |
| Request body | `min(IngressLimits.max_body_bytes, Admission.body_limit)`; host default is 1 MiB |
| Idempotency-Key | 1–128 visible ASCII bytes |
| JSON validation | Depth 32; 10,000 nodes; 1,000 object/array members; 64 KiB strings; 256 schema fields; bounded field-path complexity |
| Multipart utility | 8 parts; 64 KiB per field; 8 MiB per file; 64 MiB aggregate decoded payload utility budget |

The 64 MiB multipart utility budget is **not** a public 64 MiB HTTP upload allowance. The graph path still buffers only within the host's 1 MiB request body limit before parsing multipart. Tenant upload/download/multipart remains deliberately fail-closed with 501 until the verified tenant storage handle and durable quota/cleanup path are integrated.

## 5. Admission and identity ordering

The current source composition orders the main layers as:

`request-id → trace → ingress/API version → timeout → body limits → CORS → maintenance → rate-limit → panic boundary → host router`

The host accept loop records the real socket peer before router execution. The graph execution path rechecks the authenticated principal, host tenant and membership before buffering/parsing the request body. This is source evidence for the described route; it is not a substitute for mounted HTTP/1.1 and HTTP/2 proxy tests, nor a complete authorization-order audit across all routes and adapters.

## 6. Verification evidence

| Check | Result | What it proves |
|---|---:|---|
| Python regression suite | **84/84 passed** | Python test/guard behavior only |
| KF11 static source guard | **26/26 passed** | Source-contract markers for ingress, transactional idempotency, CAS bridge, ETag/OpenAPI/CORS and failure cleanup |
| KF10 tenant guard | **80/80 passed** | Static tenant-source assertions only; does not accept KF10 |
| KF10.10 focused guard | **18/18 passed** | Static trusted-ingress/context-attestation checks |
| MySQL tenant relation inventory | **64 total; 12 shipped; 52 require review** | Generated/source inventory count; not live MySQL schema proof |
| Python `compileall` | **PASS** | Python syntax only |
| Tenant migration checksum | **PASS** | `0003_kf11_idempotency.sql` matches the manifest SHA-256 |
| Rust compile/tests/rustfmt/Clippy | **NOT RUN** | `cargo`, `rustc` and `rustfmt` are unavailable; workspace also has a missing `crates/build` member/dependency |
| Live PostgreSQL/MySQL migration and concurrency | **NOT RUN** | SQL syntax, RLS/tenant-schema behavior, multi-replica races and crash recovery remain unproven |
| Live HTTP/proxy and parser fuzzing | **NOT RUN** | HTTP/1.1/HTTP/2 framing, request-smuggling, connection deadlines and parser fuzz behavior remain unproven |

The 84 Python tests and 26/26 static guard checks do not establish Rust compilation, database correctness or HTTP wire behavior. Rust regression tests have been authored but have not been executed in this environment.

## 7. Remaining acceptance blockers

1. Restore a buildable workspace: resolve the missing `crates/build` workspace member/path dependency, then run pinned Rust formatting, metadata/check, unit/integration tests, Clippy and doc tests.
2. Run PostgreSQL and MySQL clean-install/upgrade/rollback tests and two-or-more-process idempotency races with crash injection at reservation, handler, receipt update, COMMIT and lost-ack boundaries. Verify MySQL tenant-local tables and PostgreSQL tenant/platform role boundaries under real DB users.
3. Close the binding-before-replay problem for hard-deleted or otherwise unresolvable resources, while retaining tenant/authorization isolation and avoiding replay response disclosure.
4. Apply the revision precondition contract to every versioned mutation route and verify each handler uses atomic CAS. Add route-level 428/412/304 tests against the mounted host.
5. Complete a route-by-route response DTO audit: explicit public allowlists, secret/internal-field exclusion, collection bounds and OpenAPI/schema snapshots. The appointment show handler is one example, not proof of global DTO migration.
6. Run HTTP/1.1 and HTTP/2 proxy tests and fuzz/property suites for target/path/query/header/media-type/framing/entity-tag/JSON/validation/pagination/multipart parsers.
7. Close KF10's tenant authority prerequisites. The current MySQL relation inventory still has 52 relations requiring review; tenant upload/download remains unavailable; lifecycle/elevation persistence and full tenant adapter coverage are not accepted.

**Final disposition: substantial source implementation candidate; not production-qualified and not accepted.**
