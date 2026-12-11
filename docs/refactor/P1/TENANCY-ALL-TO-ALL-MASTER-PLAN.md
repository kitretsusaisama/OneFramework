# KELSON — TENANCY ALL-TO-ALL MASTER PLAN

**Document class:** Tenancy master plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE - execution `NOT_RUN`
**Scope:** Tenancy - `platform/keel-tenancy`; `keel-sessions`; `keel-scopes`; `keel-context`; `keel-identity`; `keel-entities`; `keel-storage`; `keel-jobs`; `keel-scheduler`; `keel-events`; `keel-cache`; kernel tenant types; `crates/platform-services` tenancy; `crates/control` extension tenancy; `crates/adapters` + `database` (RLS/roles/tenant pools); `keel-elevation`; `keel-policies`.
**Phase:** R5 (G4); links R6. See `DEEP-R5-AUTH.md`, `DATA-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`, `GOVERNANCE-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`.
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)

---

## 1. Verified truth snapshot

| Fact | Value |
|---|---|
| Kernel tenant id | `TenantId` UUIDv7 newtype; `system()`=nil reserved; `OrganizationId`; `is_anonymous`; `TenantRevision` monotonic; `SecurityPlane::{Edge,Platform,Tenant}` |
| keel-tenancy | `TenantStatus`; `TenantRecord`; `TenantStore` (ONLY `InMemoryTenantStore`); `TenantHint`; `TenantService::authorize_execution`; `PlanPolicy`; `TenantScope`; `scoped::{TenantScopedCache/Storage/Jobs/Events/Scheduler}` compile-time `&TenantContext` |
| Tenant carrier | `keel_context::ExecutionContext` sealed; `tenant`; `ensure_verified_tenant[_is]` requires verified host attestation; `GuestSnapshot`/`BuilderIssued` not authority; `SnapshotV2`+replay+app binding; platform plane no tenant |
| Request metadata | NOT authority: `tenant_resolver` removal `resolve_from_header`; `selection_hint`/`confirm`; `MembershipAuthority::require_membership` fail closed; no synthesized membership |
| Scopes | `keel-scopes` `ScopeNode/ScopeGrant/ScopeSet/ScopeGraph`; canonical path; one snapshot cannot combine tenants; `ScopeSnapshot` in ctx |
| Identity | `Principal != Actor != Membership != Credential != Session`; `MembershipStore::active_for` MNC-001; `AuthorizationGrantStore` tenant-scoped + revision bump atomic; `EffectiveAuthorization`; `credential_abilities` |
| Models | `keel-entities` `tenant_scoped`; `tenant_id` framework col; `prepare_insert` injects tenant; `ModelStore tenant:Option`; `tenant_row_ok`; `tenant_matches`; `conformance::tenant_isolation`; `FieldFilter` cannot widen tenant; `raw_query` restricted |
| Storage | `TenantStoragePort`; `TenantStorageShard` `tenant/{id}/`; `TenantCacheShard` `t:{tenant}:`; encrypted artifact `tenants/...`; `TenantScoped*` |
| Jobs/outbox/scheduler | `TenantJobStore`; tenant namespacing `t:`; `enqueue_for` stamps; fenced claim complete/fail; outbox `tenant_id`/`tenant_scope_id`; `kelson.jobs.enqueue`; `scoped_name`; `PgScheduleStore` scope P/T |
| platform-services | `TenantContext`; `TenantPolicy`; `TenantKillSwitchRegistry`; `TenantLifecycleState` 11; `DurableTenantLifecycleRepository`; `TenantLifecycleAdministrationService`; `TenantElevationAdministrationService`; `TenantRevision` |
| Elevation | `keel-elevation` `ElevationLease`; dual-control; read_only; no tenant-wide write; `DurableElevationRepository`; `kelson_platform` break-glass separate |
| PostgreSQL (`kelson_*`) | `kelson.tenant_id` tx-local GUC (consistency hint only); `kelson_current_tenant()`; `kelson_session_tenant()`; RLS + FORCE + restrictive `kf10_tenant_access`/`kf10_tenant_identity_guard`; KF10; unset GUC matches nothing (MNC-010); `DISCARD ALL` |
| Roles | `kelson_owner`,`kelson_platform`,`kelson_tenant`(NOLOGIN)+`kelson_t_<uuid32>`,`kelson_report`,`kelson_trust_verifier`,`kelson_key_agent`; NOBYPASSRLS; `kelson_tenant_db_principals`; `kelson-system` reserved nil |
| MySQL | NO RLS; per-tenant schema `kelson_t_<uuid32>` + principal; `MySqlTenantPoolRegistry`; explicit tenant scope; no `kelson_platform`; `tenant_scope_id` nil reserved |
| `TenantGuardedPool` | verify `kelson_session_tenant()==tenant`; set_config local; verify before commit; `with_verified_tenant`; `platform` separate; error->rollback |

## 2. Disposition

| Area | Decision | Tasks |
|---|---|---|
| Tenant authority | verified host attestation; not header/body/queue; membership separate; revision-pinned | T-01..T-04 |
| Tenant store | durable SQL `TenantStore` + KF10 reconcile (no in-memory only) | T-05 |
| Plan/quota | unify `PlanPolicy` vs `TenantPolicy` vs `TenantQuota`; fix `check` +1 | T-06 |
| TenantScope | per-tenant services; evict; offboarding | T-07 |
| Context/scopes | tenant binding rules; scope snapshot | T-08 |
| Sessions | tenant-bound; CSRF tenant-bound; PgSessionStore RLS | T-09 |
| Entities/data | `tenant_id` enforcement; `tenant` not caller-widenable; PG RLS verified | T-10..T-12 |
| Jobs/outbox/scheduler | tenant namespacing + fencing + platform nil distinction | T-13..T-15 |
| Lifecycle/kill-switch | reconcile three `TenantStatus`; quarantine dual-control; kill-switch audit | T-16..T-17 |
| Elevation | dual-control; `kelson_platform` break-glass; fencing | T-18 |
| PG/MySQL | `kelson_*` naming; RLS KF10; tenant pools; `kelson_platform` | T-19 |
| Extension tenancy | `TenantExtensionGovernor` fail-open note; isolation | T-20 |

## 3. Task register (T-01..T-20)

| ID | Task | Acceptance | Gate |
|---|---|---|---|
| T-01 | `ensure_verified_tenant` everywhere | no raw hints as authority | G4 |
| T-02 | `TenantService::authorize_execution` only entry | status + membership | G4 |
| T-03 | Membership authority fail closed | MNC-001 | G4 |
| T-04 | `TenantRevision` pinned + cache keys | `AuthorizationRevision` | G4 |
| T-05 | Durable `TenantStore` + KF10 | replace in-memory | G4/G5 |
| T-06 | Unify quota/plan + fix `check` | correct `StorageBytes` | G4 |
| T-07 | `TenantScope` lifecycle + evict | offboarding | G4 |
| T-08 | Context/scope snapshot rules | cross-tenant rejected | G4 |
| T-09 | Session tenant binding | CSRF tenant-bound; RLS | G4 |
| T-10 | `tenant_id` injection + `tenant_row_ok` | `ModelStore` | G4/G5 |
| T-11 | `tenant` not caller-widenable | `FieldFilter`,`raw_query`,`force_create` | G4/G5 |
| T-12 | `TenantStorageShard`/`TenantCacheShard` | `tenant/`,`t:`; no leak | G4/G5 |
| T-13 | `TenantJobStore` fenced | stamp + claim-gen + owner | G5 |
| T-14 | Outbox tenant + platform nil | `tenant_scope_id`; RLS | G5 |
| T-15 | Scheduler tenant `scoped_name` | P/T scope; fencing | G5 |
| T-16 | Reconcile `TenantStatus`(x3) | one lifecycle | G4 |
| T-17 | Lifecycle + quarantine dual-control | DB clock; op-key; revision | G4 |
| T-18 | Elevation + `kelson_platform` | dual-control; fencing | G4 |
| T-19 | PG/MySQL tenant isolation | `kelson_*`; RLS KF10; pools | G4/G5 |
| T-20 | Extension tenancy isolation | note fail-open; ceilings | G3/G4 |

## 4. Exit criteria

- Tenant authority verified; not request metadata; membership fail closed; revision-pinned.
- One tenant lifecycle; durable store; `kelson_*` RLS KF10 (PG) / schema binding (MySQL); `kelson_platform` separate; nil reserved.
- Every data/jobs/outbox/scheduler/storage/cache/event path tenant-safe; cross-tenant tests green (currently NOT_RUN).

---

**End of tenancy all-to-all master plan.**
