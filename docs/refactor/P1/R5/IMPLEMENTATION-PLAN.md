# KELSON — PHASE R5 IMPLEMENTATION PLAN — IDENTITY, AUTHORIZATION, TENANCY

**Document class:** Phase implementation plan (planned)
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** PLANNED — execution pending (Phase R0 completed, final W0 exit-gate sign-off pending)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Scope and mandate

Phase R5 executes **V8-05 / Wave W5 / EPIC K5** of the MNC-grade refactor: unforgeable authority types, authorization engine (existing `PolicyEngine` of record; Cedar only via ADR-backed adapter), tenant data plane.

---

## 1. Source anchors

- V9 Production Engineering Spec — §2 unforgeable principals/GRANTS/TenantScope; §3 activation CAS; §5 Cedar; §6 tenant data plane; §16 fitness
- Tab 1 — L44-97, L292-463, L1052-1163
- V8-05 phase mapping
- RF traceability: RF15 (identity/tenant/policy); RF14 adjacency (persistence).

---

## 2. Sub-phase task breakdown (S5.1-S5.3)

| Sub-phase | Task | Description | Acceptance criterion | Exit artefact |
|---|---|---|---|---|
| S5.1 | Unforgeable authority types | **Verified 2026-12-02: `VerifiedPrincipal` is in `crates\runtime\src\serving\mod.rs:45-49` with pub fields and pub `new` (forgeable by struct literal); no `keel-identity` mint exists.** Seal it: move/alias to `keel-identity` with private fields and crate-private `mint`; add `VerifiedPrincipalRef`; update the 3 literal-construction test/example sites; `Grant<A,R>` mint private; introduce `TenantTx` facade over `TenantGuardedPool`/`PgUnit`; no `Deserialize`/`Default`/public ctor; compile-fail incl. `serde_json::from_str`; F5; task-locals banned via clippy | Forged principal rejected at compile and runtime | Authority type register |
| S5.2 | Authorization engine | **Verified 2026-12-02: no Cedar, no Biscuit.** Authorizer of record is the existing hand-rolled engine: `PolicyEngine::decide` (`platform\keel-policies\src\lib.rs:116,233`), `PolicyAuthz::authorize` (`:366,371`), `PlatformPolicyAuthz` (`:422,427`), snapshot staleness `MAX_SNAPSHOT_AGE_SECS` (`:113`). Harden it (golden decision matrix, deny-on-evaluation-error, revision/cache staleness, scope containment); Cedar/Biscuit are optional ADR-backed adapters via the existing trait, not an assumed dependency | Golden suite + denial semantics hold against the real `decide` path | Authorizer qualification record |
| S5.3 | Tenant data plane | **Verified 2026-12-02: names are `kelson_*`, not `keel_*`.** Roles `kelson_owner`/`kelson_platform`/`kelson_trust_verifier`/`kelson_key_agent`/`kelson_tenant`/`kelson_report` (`database\roles.sql:24-82`); tenant GUC `current_setting('kelson.tenant_id')` (`foundation.sql:181`); DB-login binding `kelson_session_tenant()` (`20261122000005_kf10_tenant_authority_isolation.sql:50`). Enforce via `TenantGuardedPool` (`adapters\...\postgres\mod.rs:424,461,488`; binding check 507-520, `set_config` 530, re-check 539, `DISCARD ALL` 554) and `PgUnit` (`tx.rs:57,110,168`); MySQL via `pool_for_execution` (`mysql\tenant_pool.rs:301`); RLS files `database\rls\01/02/03`; catalog proof zero rows (F9); leak tests §6.8 | Cross-tenant substitution denied across DB/cache/storage/events/jobs/search/exports/audit; §5.6 and §6.8 pass on real PostgreSQL as runtime roles | Tenant data plane qualification |

---

## 3. Module-wise work package mapping

- WP-PLAT-01..03; WP-ADT-01..06.

---

## 4. Features delivered

- Identity / authorization / tenancy capability packs.

---

## 5. Enterprise double-checks

- **W5 exit**; **G4** security; security owner; R3 risk class for authority-bearing changes.

---

## 6. Exit gate and evidence

- **Exit gate:** W5 exit; G4.
- **Evidence prerequisites:** compile-fail suites, golden suites, real-PostgreSQL isolation suites (§6.8), threat model update, second security reviewer.

---

## 7. Risks and open prerequisites

- Authority-bearing moves are R3-class; require model check/simulation, real-PostgreSQL isolation suite, threat-model update, second reviewer, extra canary wave.

---

## 8. Platform security execution (binding)

- **Detail:** [`PLATFORM-ALL-TO-ALL-MASTER-PLAN.md`](../PLATFORM-ALL-TO-ALL-MASTER-PLAN.md) — P2-28..P2-35.
- **Tasks:** identity durable revision (P2-28), policy revision reader required (P2-29), DB TenantStore (P2-30), token tenant+revision (P2-31), session recheck (P2-32), audit writer (P2-33), integrity head-signing (P2-34), scopes durable (P2-35).
- **Exit additions:** stale revision = deny; no in-memory tenancy/grants in staging/prod profiles.

---

## 11. Tenancy all-to-all (binding)

- **Detail:** [`TENANCY-ALL-TO-ALL-MASTER-PLAN.md`](../TENANCY-ALL-TO-ALL-MASTER-PLAN.md); deep [`DEEP-TENANCY.md`](../DEEP-TENANCY.md).
- **Tasks:** T-01..T-20; deep DT-S1..DT-S10. **Exit additions:** verified tenant authority; membership fail closed; `kelson_*` KF10/PG + MySQL; `kelson_platform`; one lifecycle; no cross-tenant.

---

**End of Phase R5 implementation plan.**
