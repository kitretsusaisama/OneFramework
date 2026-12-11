# EGHIL — TENANCY DEEP PLAN

**Document class:** Deep tenancy plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE - execution `NOT_RUN`
**Scope:** Deep tasks DT-S1..DT-S10 for tenancy.
**Maps:** T-01..T-20 in `TENANCY-ALL-TO-ALL-MASTER-PLAN.md`; `DEEP-R5-AUTH.md`.

---

## 1. Deep task map

| Task | Deep task | Anchors | Gate |
|---|---|---|---|
| DT-S1 | Tenant authority deep | `eghil-tenancy`, `eghil-context::ensure_verified_tenant`, attestation, `tenant_resolver`, `membership` | G4 |
| DT-S2 | Tenant store + record deep | `TenantStore`,`InMemoryTenantStore`,`TenantRecord`, KF10 `tenants` | G4/G5 |
| DT-S3 | Plan/quota + scope deep | `PlanPolicy`,`TenantPolicy`,`TenantQuota`,`TenantScope`, `eghil-scopes`,`ScopeSnapshot` | G4 |
| DT-S4 | Sessions + scopes deep | `eghil-sessions`, CSRF, `PgSessionStore`, `eghil-scopes`,`ScopeGraph` | G4 |
| DT-S5 | Model tenant enforcement deep | `eghil-entities`,`ModelStore`,`prepare_insert`,`tenant_row_ok`,`FieldFilter`,`raw_query`,`force_create`,`conformance::tenant_isolation` | G4/G5 |
| DT-S6 | Storage + cache tenant deep | `TenantStoragePort`,`TenantStorageShard`,`TenantCachePort`,`TenantCacheShard`,`eghil-tenancy::scoped`, encrypted artifact | G4/G5 |
| DT-S7 | Jobs/outbox/scheduler tenant deep | `TenantJobStore`, outbox `tenant_id`, `scoped_name`,`PgScheduleStore`,`PgOutboxStorage`,`eghil.jobs.enqueue` | G5 |
| DT-S8 | Lifecycle + kill-switch + elevation deep | `TenantLifecycleState`,`DurableTenantLifecycleRepository`,`TenantKillSwitchRegistry`, `eghil-elevation`, `TenantElevationAdministrationService` | G4 |
| DT-S9 | PG/MySQL tenant isolation deep | `eghil.tenant_id`,`eghil_session_tenant`,`eghil_current_tenant`, KF10, roles, `TenantGuardedPool`, `MySqlTenantPoolRegistry`, `eghil_platform` | G4/G5 |
| DT-S10 | AuthZ + extension tenancy deep | `eghil-identity::authorization`,`credential_abilities`, `TenantScoped*`, `TenantExtensionGovernor`, `eghil-policies` | G4 |

## 2. Exit criteria

- Tenant authority verified; membership fail closed; not request metadata; revision-pinned.
- `eghil_*` RLS KF10 (PG) / schema binding (MySQL); `eghil_platform` separate; nil reserved; no cross-tenant path; tests green (NOT_RUN).

---

**End of tenancy deep plan.**
