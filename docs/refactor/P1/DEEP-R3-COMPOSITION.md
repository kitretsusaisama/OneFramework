# EGHIL — PHASE R3 DEEP IMPLEMENTATION PLAN — FRAMEWORK CONTRACT CONSOLIDATION AND SINGLE BOOT/RUNTIME PATH

**Document class:** Deep implementation plan
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** COMPLETED (deep layer authored; delta tasks appended)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Source tasks under deep coverage

S3.1 (one composition root), S3.2 (typed host lifecycle), S3.3 (OpCtx), S3.4 (serving handle).

## 1. Deep task authoring status

| Deep task | Status |
|---|---|
| Deep S3.1-01 — composition root fn-level wiring | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S3.2-01 — lifecycle state machine fn-level | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S3.3-01 — OpCtx fn-level | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S3.4-01 — serving handle fn-level | AUTHORED (contracts below; tests/acceptance defined) |

## 2. Deep task contracts (authed, to be formalised)

- S3.1: public facade -> application host + composition root -> capability APIs -> owned ports -> provider adapters; single composition root.
- S3.2: lifecycle enum incl. `Failed/Degraded/RecoveryRequired/Quarantined`; consuming transitions.
- S3.3: OpCtx (op, deadline, cancel, generation pin, fence, trace; trace = correlation only).
- S3.4: **no ArcSwap today** — publication is `EpochRegistry` (`pinning.rs:12-16`: AtomicU64 + RwLock<Arc<ActivationSet>>) + `ServingPlane`; choose arc-swap migration or formalize the epoch-RwLock; pins/drain with loom proof; no partial generation mix.

## 3. Missing items audit (R3)

- **None flagged** at deep layer authoring.

## 4. Exit linkage

- Deep exit -> phase exit (W3, G2, G3).

---

## 4. Deep delta task — configuration contract (DELTA-03)

### Deep S3.5-01 — Configuration contract
- **Targets:** `platform/eghil-configuration` (schema, loader, validator); `config/` samples; `framework/eghil` profile wiring; lifecycle `Configured -> Validated` transition.
- **Function contract:** `Config::load(env, file) -> Result<Config, ConfigError>` with precedence `env > file > default`; `deny_unknown_fields`; `ValidatedConfig` newtype only constructible by validator; `Debug`/dump redacts secret fields.
- **Steps:** (1) define schema with version field; (2) implement precedence + unknown-key rejection; (3) bind validation to lifecycle `Validated`; (4) redaction tests; (5) drift check in CI.
- **Tests:** UT precedence; CF unknown key; PG profile matrix; DRIFT config-vs-schema.
- **Acceptance:** no runtime start without `ValidatedConfig`; secrets absent from all dumps.

---

## 5. Verified code anchors (2026-12-02)

Full register: [`CODE-ANCHORS-AND-CORRECTIONS.md`](../CODE-ANCHORS-AND-CORRECTIONS.md).

- Facade: `framework\eghil\src\lib.rs:29-68` (32 eghil crates), `:76-82` third-party, `:122-135` prelude; `builder.rs:16 Eghil`, `:119 prepare`, `:192 run`, `:208 PreparedEghilApplication`, `:275 serve`.
- Host composition: `platform\eghil-application-host\src\lib.rs:108 builder`, `:161-185 boot` (`"application.plan"` at 173).
- Second IoC path: `crates\application\src\app.rs:14,64,144,195`; `provider.rs:13 ServiceProvider`, `:66 resolve_order` (not `eghil_lifecycle::Provider`).
- Lifecycles: kernel `AppState` `lifecycle\state.rs:77`; duplicate `ApplicationState` `application\lifecycle\state_machine.rs:16`; `GenerationState` `runtime\generation\lifecycle.rs:15`; `CutoverState` `control\activation\cutover_coordinator.rs:5`.
- **No `OpCtx`**: consolidate `serving\context.rs:26 ServingContext`, `request\request_context.rs:11 RequestContext`, `engine\execution_context.rs:10 RuntimeInvocationContext`.
- **No ArcSwap**: `generation\pinning.rs:12-16 EpochRegistry` (AtomicU64 + RwLock<Arc<ActivationSet>>), `:81,115,125`; `serving\mod.rs:266,332,377,491,531`; `serving\port.rs:26,89`.

---

**End of Phase R3 deep implementation plan.**
