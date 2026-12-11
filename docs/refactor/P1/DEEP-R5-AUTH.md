# KELSON — PHASE R5 DEEP IMPLEMENTATION PLAN — IDENTITY, AUTHORIZATION, TENANCY

**Document class:** Deep implementation plan
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** COMPLETED (deep layer authored) — execution pending phase exit
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Source tasks under deep coverage

S5.1 (unforgeable authority types), S5.2 (authorization engine), S5.3 (tenant data plane).

## 1. Deep tasks

### Deep S5.1-01 — Unforgeable authority types (fn-level)
- Targets:
  - `keel-identity` VerifiedPrincipal mint path -> L1; principal-ref L0.
  - `keel-policies` Grant<A,R> mint path -> L1.
  - `TenantScope` / `TenantTx` -> sealing tasks (private state, fail-closed accessors).
- Compile-fail suites:
  - no public `Deserialize`/`Default`/ctor on authority types;
  - `serde_json::from_str` forging attempt -> compile-fail (CF) suite;
  - task-locals banned for principal/tenant/grant via clippy.
- Function-level contract: `VerifiedPrincipal::mint` crate-private; `Grant::mint` crate-private; accessors take `&self` immutable projection.

### Deep S5.2-01 — Authorization engine fn-level
- **Verified: no Cedar, no Biscuit.** Authorizer of record = `PolicyEngine::decide` (keel-policies:116-233); harden deny-on-evaluation-error, revision/cache staleness, scope containment; Cedar/Biscuit only as optional ADR-backed adapters.

### Deep S5.3-01 — Tenant data plane fn-level
- Roles `kelson_owner`/`kelson_platform`/`kelson_trust_verifier`/`kelson_key_agent`/`kelson_tenant`/`kelson_report` (`roles.sql:24-82`, no BYPASSRLS); fail-closed `current_setting('kelson.tenant_id')` (`foundation.sql:181`) + DB-login binding `kelson_session_tenant()` (`20261122000005:50`); `TenantGuardedPool` binding check + GUC re-check; tenant-leading keys; RLS restrictive/permissive; catalog proof zero rows (F9); leak tests §6.8; MySQL per-tenant DB (`tenant_pool.rs:301`).

## 2. Missing items audit (R5)

- **None flagged** at deep layer authoring; S5.1-S5.3 deep coverage complete.

## 3. Exit linkage

- Deep exit -> phase exit (W5, G4).

---

## 4. Verified code anchors (2026-12-02)

Full register: [`CODE-ANCHORS-AND-CORRECTIONS.md`](../CODE-ANCHORS-AND-CORRECTIONS.md).

- `VerifiedPrincipal`: `crates\runtime\src\serving\mod.rs:45-49` — **pub fields**, `Debug, Clone` only; `new` 52, `with_capability` 60, `has` 65; literal sites `runtime\tests\serving_deadline_cancellation_tests.rs:45`, `live_serving_cutover_tests.rs:33`, `platform\keel-runtime-control\tests\serving_bridge_live_tests.rs:56`; resolver `serving\http.rs:28`.
- Authorizer (no Cedar/Biscuit): `platform\keel-policies\src\lib.rs:116 PolicyEngine`, `:233 decide`, `:366/371 PolicyAuthz`, `:422/427 PlatformPolicyAuthz`, `:113 MAX_SNAPSHOT_AGE_SECS`.
- Grants: `platform\keel-identity\src\authorization.rs:91 EffectiveAuthorization`, `:259 AuthorizationGrantStore`, `:308 InMemoryAuthorizationGrantStore`.
- Tenancy: `platform\keel-tenancy\src\lib.rs:260 TenantService`, `:272 authorize_execution`, `:410 TenantScope`.
- DB: `adapters\src\database\postgres\mod.rs:424 TenantGuardedPool`, `:461 with_verified_tenant`, `:488 with_tenant` (binding check 507-520, `set_config` 530, re-check 539, `DISCARD ALL` 554); `tx.rs:57 PgUnit`, `:110 run`, `:168 set_config`, `:188-220` idempotency; `mysql\tenant_pool.rs:301`.
- Schema: `database\roles.sql:24-82` `kelson_*`; `foundation.sql:181 current_setting('kelson.tenant_id')`; `20261122000005_kf10...sql:50 kelson_session_tenant()`; `database\rls\01/02/03`.

---

**End of Phase R5 deep implementation plan.**
