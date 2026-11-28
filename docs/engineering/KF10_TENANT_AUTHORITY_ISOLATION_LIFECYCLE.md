# KF10 — Tenant authority, isolation and lifecycle

**Disposition: IMPLEMENTATION CANDIDATE / NOT ACCEPTED.**

Source baseline: `KELSON-KF09-DISTRIBUTED-THROTTLE-INCREMENT-03-WORKTREE.zip`  
Phase contract: `KF07_KF20_IMPLEMENTATION_MASTER_PLAN.md`, KF10 section  
Migration: `20261122000005_kf10_tenant_authority_isolation`

This report distinguishes source changes from production evidence. It does not assert that KF10 is complete or production-qualified.

## Phase contract

| Package | Required property | Current disposition |
|---|---|---|
| KF10.01 | Platform → tenant → branch/project → resource authority hierarchy | Partially implemented in tenant-qualified ownership and scope graphs. Hierarchy is not yet a single persisted authority model across every resource family. |
| KF10.02 | Immutable authenticated tenant context passed explicitly through ports | Strengthened: host-verified tenant accessors, tenant-bound scope snapshots, cross-tenant ownership rejection. Some legacy ports still accept raw `TenantId`/pool values. |
| KF10.03 | Tenant-aware keys and references across database, cache, jobs, events, storage, search and audit | Existing ports carry tenant scope in several paths; complete surface-by-surface negative-test coverage remains open. |
| KF10.04 | PostgreSQL transaction-local scope, FORCE RLS, restricted roles, owner isolation | Session-user principal mapping, restrictive identity policies, FORCE RLS, reduced default grants and dedicated tenant-principal provisioning added. Live SQL qualification is outstanding. |
| KF10.05 | MySQL principal/schema isolation and connection lifecycle | Dedicated schema/principal registry, exact-host and `SHOW GRANTS` checks, drain-before-DDL orchestration, and a closed tenant-only execution-core migration shipment added. Every repository/store constructor and worker path is not yet forced through the registry; live MySQL qualification is outstanding. |
| KF10.06 | Audited, idempotent provisioning, activation, suspension, quarantine, export, migration, deletion and restore | Durable create/transition/quota-allocation/release and dual-control quarantine-release repositories exist for PostgreSQL and MySQL. The host composes and publishes the durable service façade. Export/migration/deletion/restore orchestration and external side-effect reconciliation remain open. |
| KF10.07 | Purpose-limited, time-bounded cross-tenant support delegation | Durable PostgreSQL/MySQL grant, lookup, authorization-preflight and revocation repositories plus a dual-verified-platform-principal administration façade are composed by the host with separate Platform-plane authorization. Approval-engine integration, root issuance/delegation attenuation and per-effect enforcement remain open. |

## Changes in this candidate

### Authority and context

- Ownership declarations now validate canonical scope paths, reject duplicate resource ownership within a tenant, and resolve ownership with an explicit tenant argument.
- Scope graph lookup and membership evaluation are tenant-qualified. A single effective scope cannot combine grants belonging to multiple tenants. Scope paths reject empty segments, traversal, separators outside the materialized-path grammar and overlong values.
- `ScopeSnapshot` now carries an optional tenant binding. Non-empty tenant snapshots must be explicitly bound to the execution tenant; a mismatched tenant binding is rejected during context construction. Empty legacy/test snapshots remain supported but do not establish scope authority.
- `ExecutionContext::ensure_verified_tenant()` requires a verified host context, tenant plane and a non-system tenant. `ensure_verified_tenant_is()` checks an expected tenant.
- Tenant metadata updates cannot rewrite tenant identity, slug, lifecycle status, plan, region, creation time or capabilities through the generic upsert path. Quarantined tenants are not executable.

### PostgreSQL

- Added `kelson_tenant_db_principals`, mapping a database login role to one tenant. `kelson_session_tenant()` resolves the authenticated `session_user`; the mutable `kelson.tenant_id` setting is only a transaction consistency hint.
- Added restrictive identity policies for tables with `tenant_id`, plus tenant-bound policies for the root `tenants` registry and membership-owned identity records.
- Enabled and forced RLS for affected tables and added an RLS-state snapshot so rollback restores the previous FORCE/ENABLE flags rather than blindly disabling FORCE RLS.
- Changed `kelson_tenant` to a `NOLOGIN` group. New table/sequence default privileges are platform-only; tenant access must be explicitly granted after its RLS contract is installed.
- Added `with_verified_tenant` / database-principal checks in the guarded PostgreSQL path and a `session_user` assertion in the transaction path.
- Added `database/provisioning/postgres_tenant_principal.psql`. The operator must run it as a protected bootstrap workflow after the tenant exists and the migration is applied.

### MySQL

- Added `MySqlTenantPoolRegistry`: deterministic schema/principal names, registration-time grant inspection, and per-checkout verification of `DATABASE()` plus `CURRENT_USER()`.
- Tenant-plane `MySqlBackend` work now requires the registry and a verified execution context. `MySqlBackend::new()` is intentionally platform-only; tenant requests fail closed instead of falling back to a shared pool. Use `MySqlBackend::with_tenant_pools()` for tenant execution.
- The effective grant parser rejects global privileges other than `USAGE`, role grants, cross-schema grants, grant option and privileges outside the narrow CRUD/execute/show-view set.
- Checkout identity retains the matched `CURRENT_USER()` host component and rejects `%`/`_` wildcard hosts; the provisioning input is restricted to a concrete DNS/IP literal. This prevents an account with the correct username but a broad host matcher from passing the binding check.
- Added `database/provisioning/mysql_tenant_schema.sql`, which provisions a deterministic schema, a runtime account with schema-local DML-only grants, and a separate schema-scoped migrator account; both require TLS and an exact non-wildcard account host. The central `tenant_db_bindings` row stores the exact account host and tenant-scoped `SecretProvider` identifiers, never plaintext passwords. The serving host injects a SecretProvider (mounted-file only in Staging/Production) and composes explicit platform-authorized drain, migrate and enroll operations. Authenticated HTTP/worker ingress and the controlled first-operator bootstrap are not wired, so these APIs are not externally executable yet.
- Added `database/tenant-migrations-mysql/manifest.toml` and a dedicated `kelson-tenant-data-plane-v2` shipment. The runner validates the complete manifest and per-file SHA-256 checksums before DDL, rejects unlisted files/symlinks/legacy workspace migration ledgers and server/account-level SQL operations, validates the exact relation allowlist (and rejects views, triggers, routines and events), serializes on a schema-specific `GET_LOCK`, and records started/completed/failed attempts. It never calls the workspace/control-plane migration runner. The coordinator copies and compares the local tenant FK anchor against authoritative control-plane metadata, checks the resulting shipment digest, and commits binding-ready state plus a revision-fenced, actor-attributed immutable receipt. Failed/ambiguous MySQL DDL is not automatically replayed because DDL may auto-commit.
- The current tenant shipment contains only `tenants`, `delta_streams`, `delta_stones`, `audit_records` and `platform_outbox`. It is an execution-core slice, not a complete per-tenant application schema: model/domain stores, idempotency, jobs/workflows, notification, cache, event, storage, search and replica surfaces are not all shipped or routed. The runtime pool registry is populated only by the explicit ready-binding enrollment operation; boot does not auto-enroll tenants. Existing schemas containing the former workspace migration ledger are refused for operator-led reconciliation.
- The MySQL adapter still has no native RLS. Any data path not routed through a dedicated schema/principal and tenant-scoped adapter remains a release blocker.

### Lifecycle and support elevation

- Expanded the lifecycle state machine with `Quarantined`, `Exporting`, `Deleting`, `Deleted` and `Restoring`; deleted tenants must enter a restore workflow before becoming active. Terminated tenants remain terminal.
- Added fail-closed quota checks for storage, users, concurrent jobs and requests-per-minute, with checked arithmetic and an in-memory fixed one-minute request window.
- Added full serialized `state_data` to both database dialects. Database CHECK constraints require the state discriminator and the one-key serde enum payload to match, preventing direct-SQL state/payload divergence. New tenant creation rejects pre-seeded resource usage; state transitions validate suspension/quarantine reasons by Unicode character count (matching SQL `CHAR_LENGTH`/`length` semantics), migration regions and export targets, then stamp all state timestamps from trusted time.
- Added `DurableTenantLifecycleRepository` and PostgreSQL/MySQL implementations. Creation, transitions and resource allocation lock the tenant aggregate, check expected revisions, use DB-clock timestamps, append SHA-256 hash-linked events and store request-hash-bound idempotency receipts in the same transaction.
- Durable quota allocation now applies checked arithmetic to storage, user, concurrent-job and request-rate counters. Failed in-memory allocations mutate neither usage nor quota-window state; durable allocations persist the usage change, revision, event and receipt atomically.
- Durable quota release is also transactional and idempotent for storage, user and concurrent-job allocation cleanup; it rejects underflow and cannot refund request-rate window usage.
- Added `TenantLifecycleAdministrationService<R>`: requires a verified Platform-plane context, derives the actor from the attested principal, authorizes the explicit target tenant in ABAC attributes, and exposes create/read/transition/allocate/release through a durable repository only.
- Added dual-control quarantine release: two different verified platform principals have separate request/approve capabilities; both identities are persisted and included in the event digest, and both PostgreSQL/MySQL CHECK constraints reject a missing or same-principal approver. Release moves `Quarantined` to `Suspended`, never directly to `Active`. The dedicated digest material is used only for approved events; the legacy event-hash serialization remains unchanged for prior and ordinary single-actor events.
- Added durable quarantine-release commands to both SQL repositories. The transaction locks the tenant row, verifies the quarantined source state and expected revision, uses the database clock, updates the complete state payload, appends the requester/approver-attributed event and writes a payload-bound idempotency receipt atomically.
- Added `TenantElevationAdministrationService<R>`: requires independently verified Platform-plane operator and approver contexts, checks separate request/approval capabilities and identity matching, and invokes durable grant/revoke/lookup/preflight ports. Preflight is explicitly not a substitute for effect-boundary fencing.
- Added append-only triggers for lifecycle events and idempotency receipts in both dialects. Added matching PostgreSQL/MySQL guards that make elevation grant fields immutable and revocation tombstones irreversible.
- Added `DurableElevationRepository` and PostgreSQL/MySQL implementations. Grant/revoke operations use tenant/lease row locks, DB-clock timestamps, actor attribution, independent approver constraints, unique operation keys, payload hashes, and append-only event rows. Resource authorization is evaluated against database time, with the remaining effect-boundary race called out explicitly below.
- Duplicate tenant creation is rejected. Invalid regions, zero quotas, unknown resources and counter overflow are rejected.
- **Important limitation:** the host now composes the durable façade bundle, but that is not proof of authenticated HTTP/worker ingress or operational workflows. The legacy in-memory services remain for tests/reference use and are not used by the new façades. Approval-engine integration, delegated lease attenuation, per-effect KF05 fencing, external side-effect reconciliation and DB crash/replay qualification remain open.

## Database rollout guardrails

1. Take and verify backups, record schema checksums, and test restore before applying this security migration.
2. Apply the database role bootstrap changes. `kelson_tenant` becomes `NOLOGIN`; existing shared-login sessions must be drained. Existing tenant traffic must not continue through the old shared role.
3. Apply migration `20261122000005_kf10_tenant_authority_isolation` through the ordered migration-pair runner.
4. Provision one database login per tenant using a secret manager. Do not put tenant passwords in source control, shell history or CI logs.
5. Build tenant DSNs for exact principals/schemas and register them in the host's tenant-pool registry. The legacy MySQL backend constructor is platform-only.
6. Do not route tenant traffic until database-backed tests prove cross-tenant denial, connection reuse isolation, transaction rollback, role restrictions and the intended per-tenant migration state.
7. On rollback, first drain traffic and route away from per-tenant principals. Apply the down migration only after an operator verifies the external role/bootstrap rollback plan. The role bootstrap file is not automatically reverted by the migration pair.

The PostgreSQL down migration restores recorded RLS enabled/FORCE flags and leaves pre-existing legacy policy definitions intact. Production rollback still requires a tested operational procedure for draining per-tenant roles and restoring role/default-privilege configuration.

## Threat coverage and evidence

| Threat / boundary | Source-level mitigation in this candidate | Required evidence still missing |
|---|---|---|
| Tenant ID changed in body/header | Host-verified tenant context used by new routing APIs | HTTP ingress tests that mutate every tenant claim/header/body source |
| Scope path traversal / same path in another tenant | Canonical grammar, tenant-qualified lookup and set membership | Fuzz/property tests and live authorization integration |
| Ownership lookup with foreign tenant | Tenant ID is part of lookup and compatibility comparison | Full repository call-site audit and integration tests |
| Forged PostgreSQL GUC | `session_user` → tenant map in a restrictive RLS policy | Live non-owner direct-SQL and BYPASSRLS probes |
| Owner / platform role bypass | Runtime role is NOLOGIN group; default tenant grants reduced; FORCE RLS | Live role membership, object ownership, SECURITY DEFINER and migration tests |
| PostgreSQL connection reuse | Verified tenant binding, principal-to-tenant map, session reset path | Multi-tenant pool reuse, cancellation and rollback stress tests |
| MySQL shared pool reuse | Tenant `MySqlBackend` path requires dedicated pool registry; checkout validates matched account host | Prove every store, worker and read-replica uses it; reject direct legacy constructors in production wiring |
| Wildcard MySQL host account | `CURRENT_USER()` host component is checked and wildcard `%`/`_` matches are rejected | Verify on live MySQL with exact-host and wildcard-host accounts |
| Cache / job / event / object / search cross-tenant reads | Existing scoped contracts and tenant identifiers | Complete resource inventory plus positive/negative tests per provider and direct adapter path |
| Lifecycle crash/retry | PostgreSQL/MySQL source repositories commit aggregate state, hash-linked event and request receipt atomically; quarantine release records requester and approver | Native Rust tests, concurrent live DB replay/conflict, crash/restart, rollback and event-chain verification |
| Support elevation misuse | PostgreSQL/MySQL source repositories persist grant/revocation and operation receipts; resource authorization uses DB time | Production approval/delegation wiring, effect-boundary KF05 fence, live DB grant/revoke/expiry/replay and pool tests |
| Tenant deletion and restore | State transitions only | Export object manifests, retention/erasure propagation, key lifecycle, restore reconciliation and deletion races |

## Remaining acceptance blockers

- [x] Add PostgreSQL and MySQL durable lifecycle repository implementations. Their state/event/idempotency transaction and DB-clock design is present in source; native/live qualification is not complete.
- [x] Add durable lifecycle repository APIs and verified-platform administration façade for create/read/transition/quota allocation/release.
- [ ] Wire durable lifecycle façade into production tenant provisioning, suspend/quarantine, export, migration, delete, restore and resume handlers. Add DB-clock lease/deadline semantics and cancellation/reconciliation behavior.
- [x] Add PostgreSQL and MySQL durable elevation repository implementations with actor/approver attribution, purpose text, capability, scope, read/write mode, expiry, revoke tombstone and unique operation receipt.
- [x] Add verified platform operator/approver administration façade with separate capabilities and durable repository only.
- [ ] Wire elevation into the approval engine and production hosts, implement approved delegation attenuation, and revalidate per-resource authorization inside the protected effect plus KF05 fence. Ensure no in-memory fallback is used in production.
- [ ] Route every MySQL tenant-facing store, read model, queue worker, cache, event consumer, search adapter and replica connection through an authenticated tenant-specific pool or a separately proven tenant-aware design. The backend path is not a complete app-wide routing proof.
- [ ] Inventory every PostgreSQL table and sequence reachable by tenant runtime. Tables lacking a tenant key are intentionally denied by the new grant posture unless explicitly reviewed and granted; this can expose functional dependencies that need tenant identity or platform mediation.
- [ ] Add explicit tenant ID to any remaining cache keys, event/job identity, object-storage prefix, search index/ACL, audit record and idempotency key where the current contract does not prove isolation.
- [ ] Add environment-gated direct-SQL integration tests for PostgreSQL A/B tenant roles, platform roles, non-owner roles, session pooling, direct `SET` attempts, owner boundaries and rollback.
- [ ] Add MySQL integration tests for exact account host, schema isolation, grant escalation, pooled connection reuse, tenant backend routing, replica/admin paths and schema lifecycle.
- [ ] Add cache/queue/storage/search/tool cross-tenant test corpus and suspend/delete races with running jobs, workflows and provider callbacks.
- [ ] Run the complete workspace with the repository-pinned Rust 1.92.0 toolchain, formatting, Clippy, all tests, migration-pair validator and live PostgreSQL/MySQL matrices.
- [ ] Resolve pre-existing workspace blocker: `crates/build` is referenced by the workspace but absent from this archive. The archive also has no Git metadata, so commit ancestry cannot be proven.

## Verification performed in this execution

- KF10 static source guard: **80/80 checks passed** in the current source archive. Repository Python regression suite: **172/172 tests passed** (`python -m pytest -q scripts/tests`). These are Python/static-source checks, not Rust execution.
- Migration-pair source files and deployed migration mirrors: **byte-identical** for PostgreSQL and MySQL up migrations; down migrations are present in both dialects. The tenant-only MySQL manifest and checked Cargo/dependency TOML files parse successfully. KF10 also provisions a constrained reserved system-tenant anchor, without creating any operator credentials or grants.
- Rust compilation, rustfmt, Clippy and Rust tests: **NOT RUN** — `cargo`, `rustc` and `rustfmt` are not installed in this environment. Two Rust unit tests were added for checked-in shipment validation and rejection of a system-tenant application schema, but they remain unexecuted. The new host and adapter code therefore remain an uncompiled source candidate.
- PostgreSQL/MySQL migration execution, tenant-shipment DDL, RLS role probes and live integration tests: **NOT RUN** — `mysql`, `psql` and database services are unavailable.
- Git commit/ancestry validation: **NOT AVAILABLE** — the uploaded archive contains no `.git` metadata.

**Repository preflight:** KF-00 reports 4 blockers and 3 warnings. Three findings stem from the missing `crates/build` workspace package and its dependent path/lockfile references; the fourth is the resulting orphan `build@0.1.0` lockfile entry. Warnings record absent Git metadata and unavailable Cargo/rustc. KF-01 reports 2 blockers and 181 review warnings: the missing `crates/build` source plus the `xtask:build` dependency target; warnings include unassigned package owners/canonicality decisions and pending exception/finding dispositions. No unreviewed internal or external dependency edges were reported. These are repository/governance blockers, not KF10 runtime evidence.

**Acceptance decision:** KF10 remains `NOT_ACCEPTED`. The isolated MySQL data-plane v2 shipment closes the unsafe workspace-migration fan-out design and adds appointments, consent and orders/invoicing relations, but it is not a full tenant application schema and has not been executed on a live MySQL server. The source candidate does not meet the phase exit criteria. Static source checks are not a substitute for native compilation or live adversarial database/provider tests.


## KF10.08 — MySQL tenant business-domain schema expansion

The tenant-only shipment advances to `kelson-tenant-data-plane-v2`. Version 2
adds six tenant-owned application relations: `appointments`,
`appointments_daily`, `consents`, `orders`, `order_lines` and `invoices`. Each
contains a tenant anchor FK. The order child relations use a composite
`(tenant_id, order_id)` FK to the tenant-qualified order primary key.
Appointments retain the generated-column uniqueness arbiter for one active
booking per tenant/patient/slot.

Platform identity relations are deliberately not copied into tenant schemas.
Appointment and consent `principal_id` values remain opaque references and
require governed cross-database membership/erasure checks; this is a known
consistency boundary, not an asserted FK guarantee.

A migration-derived inventory records 64 unique MySQL workspace relations:
11 are in the tenant shipment and 53 remain outside it pending explicit
ownership, dependency, lifecycle and query-routing review. This inventory is
static migration-source evidence, not a live `information_schema` or effective
privilege audit. The source candidate remains `NOT_ACCEPTED`.
