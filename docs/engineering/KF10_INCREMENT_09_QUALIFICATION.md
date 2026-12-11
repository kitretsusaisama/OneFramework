# KF10.09 — Tenant data-plane adapters and request-context isolation

**Disposition: CANDIDATE / NOT_ACCEPTED**  
**Evidence class: source inspection + Python repository checks only**

## 1. Increment scope

This continuation adds verified-execution-bound adapter capabilities for MySQL tenant model/read-model transactions, the shared tenant-partitioned job queue, cache and object storage. The handles derive tenant identity from `ExecutionContext::ensure_verified_tenant()` and retain the immutable `Arc<ExecutionContext>` for operation-time validation. Cache and storage handles do not accept a tenant ID from the caller; cache keys are passed through `TenantCacheShard`, while object keys are passed through `TenantStorageShard`.

The host service graph publishes typed cache and storage resolvers in addition to the existing MySQL tenant pool and queue resolvers. The adapters dependency-policy allowlist now explicitly contains the cache and storage service-port edges.

## 2. Implemented source controls

| Surface | Source implementation | Boundary | Integration disposition |
|---|---|---|---|
| MySQL tenant model store | `MySqlTenantModelStore` | Verified-context tenant pool, tenant-pinned CRUD, immutable `tenant_id`, no table-wide truncate | Resolver exists; tenant route consumers not migrated |
| MySQL read models | `MySqlTenantReadModelStore` | Tenant-pinned refresh/query/find; no global refresh | Resolver exists; tenant route consumers not migrated |
| MySQL transactions | `MySqlTenantModelTransaction` | Hides low-level transaction and revalidates context for transaction operations | Authenticated request ingress not yet connected |
| Tenant queue | `MySqlTenantJobStore` | Enqueue/worker capability split, worker principal from context, tenant and claim-generation fences | Resolver registered; worker does not consume it |
| Cache | `VerifiedTenantCacheHandle` / `VerifiedTenantCacheResolver` | No caller tenant argument; `t:{tenant}:` namespace; empty invalidation prefix denied | Resolver registered; existing consumers not migrated |
| Object storage | `VerifiedTenantStorageHandle` / `VerifiedTenantStorageResolver` | No caller tenant argument; `tenant/{tenant}/` object namespace; empty recursive-delete prefix denied | Resolver registered; tenant upload/download routes now fail closed until verified ingress is wired |

The cache/storage wrappers enforce tenant namespace selection and verified-context provenance. They do **not** replace service-level authorization for individual resources. The wrappers currently check context before synchronous port calls; KF05 effect fencing is still required to make authorization/lease validation atomic with effects where the backing system supports such a contract.

## 3. Verification evidence

| Check | Result | Interpretation |
|---|---:|---|
| KF10 static source guard | 80/80 passed | Source-contract checks only; includes route fail-closed assertions |
| Python regression suite | 166/166 passed | Python test suite only |
| TOML parse | 5/5 passed | Syntax only; not Cargo metadata resolution |
| KF00 repository audit | BLOCKED, 4 blockers | `crates/build` manifest/source missing and lock/path references remain |
| KF01 architecture audit | BLOCKED, 2 blockers, 181 warnings | New cache/storage edges are allowlisted; remaining blockers both reference missing `crates/build` |
| Rust formatting/compile/unit/Clippy | NOT_RUN | `cargo`, `rustc` and `rustfmt` unavailable |
| PostgreSQL/MySQL live integration | NOT_RUN | `psql` and `mysql` clients/services unavailable |

The KF00 blockers are `KF00-004`, `KF00-011` (two consumers), and `KF00-019`, all caused by the absent `crates/build` package. KF01's remaining blockers are `KF01-DEPENDENCY-TARGET-MISSING xtask:build` and `KF01-MEMBER-SOURCE-MISSING crates/build`. KF01's 181 warnings remain ownership/canonicality/exception review work, not accepted evidence.

## 4. Critical integration gaps found by source tracing

These gaps prevent the adapter capabilities from being treated as an end-to-end tenant boundary:

1. **HTTP execution context is not host-attested at the current route dispatch site.** `examples/eghil-host-demo/src/graph_routes.rs` builds a local `ExecutionContext` and calls the deprecated raw `CommandBus::dispatch` entry point. `CommandBus::dispatch` is documented as disabled/fail-closed; the serving route must be migrated to the host signer/verifier and `dispatch_attested` or `dispatch_verified` before a verified tenant resolver can be used.
2. **Tenant download is deliberately unavailable.** `download_response` now receives the declared security plane and rejects tenant-plane requests with `NOT_IMPLEMENTED` before touching `state.storage`. Platform-plane downloads retain the platform storage path. This removes the previous tenant-to-platform-storage bypass but does not implement tenant download.
3. **Tenant upload intake is deliberately unavailable.** `upload_routes.rs` authenticates identity/tenant presence then returns `NOT_IMPLEMENTED`; it no longer resolves a `DiskRegistry` entry, streams bytes into a physical `StoragePort`, or rolls back through `entry.port.delete`. Graph multipart intake is also rejected for `SecurityPlane::Tenant` before request-body buffering; the legacy `ingest_multipart_mixed` physical-port path remains platform-plane only. This removes the previous principal-prefixed upload bypasses. Upload and download must be restored only after verified ingress supplies `VerifiedTenantStorageHandle` and durable quota accounting is wired.
4. **Model/read-model routes have not adopted the MySQL tenant resolver.** The shared MySQL control-plane model store rejects tenant-scoped access; this prevents a shared-pool fallback but does not complete route integration.
5. **Worker trust bootstrap is absent.** `examples/eghil-host-worker` explicitly disables job execution because authenticated `JobClaimBroker` bootstrap is not configured. The newly registered tenant queue resolver is not consumed by the worker and is not a substitute for worker authentication.
6. **Cache consumers are not migrated.** A context-bound resolver is published, but application modules/handlers still need to obtain it from verified request context. The raw platform cache port must not be exposed to tenant code. Object storage likewise requires all tenant callers to use the context-bound handle.
7. **Other resources remain open.** Event/outbox, idempotency, search, read replicas, audit/analytics, query/vector resources and lifecycle side effects do not yet have complete request-context-bound tenant adapters and adversarial qualification.
8. **MySQL schema coverage remains partial.** Of 64 distinct migration-derived workspace relations, 11 are in the tenant shipment; 53 remain outside the shipment pending ownership/dependency review. The number is a static migration-derived inventory, not a live MySQL catalog count.

## 5. Required next gates

- P0: implement trusted HTTP ingress that signs authenticated, membership-resolved request context; verify once against a pinned trust root and cluster-wide replay guard; dispatch only via `dispatch_verified`/`dispatch_attested`.
- P0: restore tenant download/upload only after host-verified context is available; both routes currently fail closed. Resolve the `VerifiedTenantStorageHandle` from that context and ensure the physical `StoragePort`/`DiskRegistry` cannot be reached from tenant modules. Add durable quota accounting and rollback semantics.
- P0: migrate model/read-model route bindings and handler repositories to `MySqlTenantPoolHandle`; prohibit raw SQL pool or shared `ModelStoreRef` access from tenant request code.
- P0: configure authenticated worker credentials and `JobClaimBroker`; choose explicitly between the platform broker and a tenant-only worker broker, then prove claim and effect fences.
- P0: migrate cache consumers and remove tenant-facing access to physical `CachePort`/`CacheService` unless the key is explicitly platform-global.
- P0: complete idempotency, event/outbox and search tenant bindings; finish the 64-relation ownership classification before adding any relation to tenant schema shipments.
- P1: execute Rust 1.92 formatting, metadata, check, tests, Clippy and doc tests once `crates/build` is restored.
- P1: run live PostgreSQL/MySQL restricted-principal, hostile-tenant, pool-reuse, lease-expiry, migration-interruption and cross-tenant object/cache adversarial suites.

## 6. KF10.09 continuation — fail-closed file-transfer route hardening

The graph download responder now receives the route's `SecurityPlane`; tenant-plane downloads return `ERR_NOT_IMPLEMENTED` before the raw platform `StoragePort` is read. Platform-plane downloads continue to use the platform port. The dedicated upload route now performs identity/tenant admission only and returns `ERR_NOT_IMPLEMENTED`; the previous physical `DiskRegistry` / `entry.port` multipart write and rollback path was removed. A second multipart path in `graph_routes.rs` was also found: tenant-plane multipart is now rejected before request-body buffering and before the legacy `ingest_multipart_mixed` call; the physical-port compatibility path is platform-plane only. The HTTP error mapper now maps `ERR_NOT_IMPLEMENTED` to 501. Rust unit tests were added for tenant download refusal and HTTP 501 mapping but remain unexecuted because Rust is unavailable. The static guard checks that dedicated tenant upload has no physical disk port, tenant graph downloads fail before physical storage reads, and graph multipart fails before body buffering/storage I/O.

This is a security containment measure, not completed file-transfer functionality. Tenant upload/download remain unavailable until trusted request context issuance/verification, resolver injection, durable quota accounting and scoped cleanup are implemented.

## 7. Acceptance decision

KF10 remains **NOT_ACCEPTED**. The increment adds useful fail-closed adapter boundaries and removes the direct tenant upload/download paths to physical storage, but the current HTTP dispatch path, unavailable tenant file transfer, unconfigured worker broker and non-migrated application consumers mean the tenant data plane is not yet wired end to end. Static source guards and Python tests are not proof of Rust compilation, SQL correctness, database isolation or production security.
