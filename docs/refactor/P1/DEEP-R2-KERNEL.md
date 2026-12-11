# EGHIL — PHASE R2 DEEP IMPLEMENTATION PLAN — KERNEL MINIMIZATION AND TCB QUALIFICATION

**Document class:** Deep implementation plan
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** COMPLETED (deep layer authored) — execution pending phase exit
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Source tasks under deep coverage

S2.1 (file-by-file disposition), S2.2 (closure allowlist), S2.3 (public API/compat).

## 1. Deep tasks

### Deep S2.1-01 — Kernel module disposition: identity
- Target: `crates/kernel/src/identity/`
- Actions:
  - `identity/*_id` types -> L0 subject to type/API review (record review outcome per type).
  - `identity/principal.rs` -> split `principal-ref` (L0) vs `VerifiedPrincipal` (L1): retain principal-ref in kernel L0; move verified principal mint path to `eghil-identity` L1; kernel keeps no verified-principal state.
- Acceptance: disposition register written per function.

### Deep S2.1-02 — Kernel module disposition: errors
- Target: `crates/kernel/src/error/`
- Actions:
  - `error/*` -> L0 core (public error projection) + L1 mapping (mapping/orchestration upward).
  - HTTP/worker/CLI/WASM boundaries consume L0 projection only.

### Deep S2.1-03 — Kernel module disposition: time/cancellation/lifecycle/limits/digest/version/domain/data/extension/infra/agent
- Targets: `crates/kernel/src/{clock,cancellation,lifecycle,limits,digest,version,domain,data,extension,infra,agent}/`
- Actions per module: retain generic, policy-free contracts at L0; move policy/orchestration upward; split ownership/resource_envelope; keep limits values L0 / enforcement L1; digest identity types L0 or integrity L1; version primitives L0 / enforcement L1; domain toolkit L1 or L2; data contracts L1; extension governance L1; infra contracts L1; agent capability L1.

### Deep S2.2-01 — Kernel dependency closure allowlist
- Task: diff `cargo tree -e normal -p kernel` against allowlist.
- Actions: F1 deps-policy over `cargo metadata --locked`; F8 unsafe inventory (`#![forbid(unsafe_code)]` default); function-level dependency justification for any retained edge.

### Deep S2.3-01 — Kernel public API/compat
- Tasks: F3 rustdoc JSON registry diff; F4 semver; property/fuzz/compile-fail/API-compat suites; function-level API registry updates.

## 2. Missing items audit (R2)

- **None flagged** at deep layer authoring; R2 deep coverage complete for S2.1-S2.3.

## 3. Exit linkage

- Deep exit -> phase exit (W2, G1, G4).

---

## 4. Verified code anchors (2026-12-02)

Full register: [`CODE-ANCHORS-AND-CORRECTIONS.md`](../CODE-ANCHORS-AND-CORRECTIONS.md).

- `crates\kernel\src\lib.rs:10-23` modules, `:26-64` re-exports; **no crate attribute** — add `#![forbid(unsafe_code)]` in S2.2 (workspace lint already forbids unsafe; 0 sites).
- `crates\kernel\Cargo.toml:19-25` deps: serde, serde_json, thiserror, time, uuid, sha2 (all workspace); no tokio/sqlx/axum. `alloc` feature (`:15-17`) is dead.
- Identity: `identity\principal.rs:10` `PrincipalId(pub Uuid)` + `from_uuid` 17/`from_bytes` 31/`Default` 52; `tenant_id.rs:10,56`; `organization_id.rs:15-205`; `version\revision.rs:36 AuthorizationRevision`.
- Clock IO: `clock\monotonic.rs:31-40 SystemClock`; wall clock also in `agent\delegation.rs:133,243,255`.
- Policy in kernel: `lifecycle\state.rs:7,28,77` + `transition.rs:69`; `limits\budget.rs:29 check_usage`; `extension\manifest.rs:65,68`; `data\classification.rs:72,83`.
- serde_json coupling: `error\context.rs:29-36` (`details: Option<serde_json::Value>`), manual serde at 221/230.

---

## 5. Exhaustive kernel execution map (2026-12-02)

Full plan: [`R2\KERNEL-ALL-TO-ALL-MASTER-PLAN.md`](KERNEL-ALL-TO-ALL-MASTER-PLAN.md).

- **D2.4.1 — Invariant hardening (K2-06..K2-16):** error concealment, identity validation, lifecycle totality, clock split, deadline overflow, cancellation re-entrancy, digest vectors, domain determinism, limits overflow, revision/semver.
- **D2.5.1 — Breaking hardening (K2-17..K2-26):** remove authority `Default`, seal `DelegationGrant`, inject `now`, private `MonotonicInstant`, release-mode ledger invariant, EventBuffer totality, package-digest format, 0.x semver.
- **D2.6.1 — Module extraction (K2-27..K2-34):** move `lifecycle::ownership`/`resource_envelope` -> `eghil-core`; `data` -> `eghil-contracts`; `extension` -> `eghil-registry`; `agent` -> `eghil-identity`; `infra` -> `eghil-core`; migrate 13 consumers in dependency order.
- **D2.7.1 — Evidence (K2-35..K2-42):** property, compile-fail, golden/fuzz, API/semver, unsafe/lint, closure, determinism, evidence bundle.
- **Correction:** workspace lint already forbids `unsafe`; crate attribute is defence-in-depth. 56 src files, 9 test files, 13 dependents, 115 external test files.

---

**End of Phase R2 deep implementation plan.**
