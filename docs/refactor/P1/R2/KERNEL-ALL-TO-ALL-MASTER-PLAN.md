# EGHIL — KERNEL LAYER ALL-TO-ALL MASTER PLAN

**Document class:** Exhaustive layer plan (file -> item -> test -> consumer -> gate)
**Date:** 2026-12-02
**Status:** PLAN COMPLETE — execution `NOT_RUN`
**Scope:** `crates/kernel` (56 source files, 9 test files, 6 external deps, 13 dependent crates)
**Phase:** R2 (V8-02 / W2 / EPIC K5 / RF04 + RF09)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Anchors:** [`CODE-ANCHORS-AND-CORRECTIONS.md`](../CODE-ANCHORS-AND-CORRECTIONS.md)
**Register:** [`CAPABILITY-WORK-PACKAGES.md`](../CAPABILITY-WORK-PACKAGES.md)

---

## 0. Mandate and "all-to-all" definition

This plan covers **every one of the 56 kernel source files, every public item family, every dependency, every test, every dependent crate, and every governance rule that binds the layer**. "All-to-all" means:

- **file -> disposition** (keep L0 / harden / feature-gate / move L1 / delete),
- **item -> invariant** (what can be forged, aliased, overflowed, leaked or panicked),
- **API -> consumer** (13 dependent crates, 115 external test files),
- **change -> test -> evidence -> gate** (no task without proof).

Kernel remains the L0 trust base. The target is a **pure, policy-free, IO-free, deterministic, unforgeable primitive layer** that other layers may depend on but that depends on nothing internal (`deps-policy.toml:7-11`, `platform = []`).

---

## 1. Verified truth snapshot (2026-12-02)

| Fact | Value | Source |
|---|---|---|
| Source files | 56 | `crates\kernel\src` |
| Test files | 9 (≈40 tests) | `crates\kernel\tests` |
| Crate attributes | **none** (`#![forbid]` absent) | `src\lib.rs` |
| Workspace lint | `unsafe_code = "forbid"`; kernel inherits via `[lints] workspace = true` | `Cargo.toml:155-162`; `crates\kernel\Cargo.toml:30-31` |
| Unsafe sites | 0; kernel not in `conformance\unsafe-inventory.toml` | `xtask\src\unsafe_inventory.rs` |
| External deps | serde, serde_json, thiserror, time, uuid, sha2 | `crates\kernel\Cargo.toml:19-25` |
| Internal deps | **0** | `deps-policy.toml:7-11` |
| Dependent crates | 13 (12 members + 1 example) | Cargo manifests |
| External test files using `kernel::` | 115 | workspace |
| Largest API consumers | AppError 1237, TenantId 763, PrincipalId 298, Deadline 170, ErrorCategory 139, ContentDigest 131, AppState 124, Phase 113, LifecycleState 96, ExtensionCapability 130, DataClassification 93 |
| Dead feature | `alloc` declared, never referenced | `Cargo.toml:15-17` |
| Async | prohibited (ADR 0051) | `deps-policy.toml:33` |
| Clock rule | monotonic deadline must not alias wall clock | `docs\architecture\foundation\v1\CLOCK_DEADLINE_BUDGET.md:4,8` |
| Error contract | `AppError` serializes only `PublicError` projection | `TYPE_OWNERSHIP.md:23`; `kf02_contract_guard.py:71-98` |

### 1.1 Correction to DCODE-01

Earlier wording said "no compile-time enforcement". **Precise truth:** there is no crate attribute, but the workspace lint root does forbid unsafe and kernel inherits it. The remaining gap is (a) crate-local explicitness and (b) the absence of `#![forbid]` as defence-in-depth if the workspace lint is ever weakened. Plan keeps the task but reframes it: add the attribute, keep `unsafe-inventory` at 0, and add a CI assertion on the lint root.

---

## 2. Target layer model

```
L0 kernel (this plan)        pure primitives, no internal deps, no IO, no async
  identity, error, clock contract, cancellation, deadline,
  lifecycle state/transition, limits values, digest, version, domain primitives

L1 foundation (eghil-core,     resource governance, verified principal, data contracts,
eghil-contracts, eghil-registry, extension governance, infra contracts, delegation grants,
eghil-identity)                system clock implementation, error mapping

L2 platform/runtime           hosts, adapters, policies, durable execution
```

**Moves vs keeps (decision):**

| Module | Decision | Rationale |
|---|---|---|
| `identity` | KEEP L0 | Canonical ID ownership (RF04, `TYPE_OWNERSHIP.md:10-21`) |
| `error` | KEEP L0 | Public error projection is a trust-base contract |
| `clock` | KEEP trait + instant; MOVE `SystemClock` | IO must leave L0 |
| `cancellation`, `deadline` | KEEP L0 | Execution primitives |
| `lifecycle::state`, `lifecycle::transition` | KEEP L0 | Canonical `AppState` machine |
| `lifecycle::ownership`, `resource_envelope` | MOVE L1 | Resource governance, not primitives |
| `limits` | KEEP values; document enforcement | `ResourceKind`/budget are value types |
| `digest`, `version` | KEEP L0 | Content identity and revisions |
| `domain` | KEEP L0 primitives | RF04 lists domain primitives |
| `data` | MOVE L1 (`eghil-contracts`) | Data contracts/classification are not TCB |
| `extension` | MOVE L1 (`eghil-registry`) | Governance/manifest policy |
| `infra` | MOVE L1 (`eghil-core`) | Infrastructure contracts |
| `agent/delegation` | MOVE L1 (`eghil-identity`) | Grants are authority, not primitives |

---

## 3. File-by-file disposition (all 56)

Legend: **K** keep/harden, **F** feature-gate, **M** move L1, **D** delete/retire, **S** split.

| # | File | LOC | Disp. | Action | Task |
|---|---|---|---|---|---|
| 1 | `src\lib.rs` | 64 | K | Add crate attributes, tighten re-exports; document stability tiers | K2-02 |
| 2 | `src\deadline.rs` | 116 | K | Deprecate panicking ctor; property tests; private instant | K2-10 |
| 3 | `src\agent\mod.rs` | 5 | M | Re-export shim removed after move | K2-30 |
| 4 | `src\agent\delegation.rs` | 280 | M | Move to `eghil-identity`; seal fields; inject `now`; drop wall clock | K2-30 |
| 5 | `src\cancellation\mod.rs` | 5 | K | — | K2-12 |
| 6 | `src\cancellation\token.rs` | 158 | K | Re-entrancy + panic-isolation tests; callback ordering | K2-12 |
| 7 | `src\clock\mod.rs` | 5 | K | — | K2-09 |
| 8 | `src\clock\monotonic.rs` | 41 | S | Keep `MonotonicInstant`/`Clock`; move `SystemClock` + `now()` to L1 | K2-09 |
| 9 | `src\data\mod.rs` | 18 | M | Re-export shim removed after move | K2-28 |
| 10 | `src\data\classification.rs` | 105 | M | Move to `eghil-contracts`; keep decision semantics | K2-28 |
| 11 | `src\data\contract.rs` | 76 | M | Move; validate SLA ranges | K2-28 |
| 12 | `src\data\error.rs` | 71 | M | Move; map to `AppError` at boundary | K2-28 |
| 13 | `src\data\identity.rs` | 248 | M | Move 10 newtypes; keep `AppError` usage | K2-28 |
| 14 | `src\data\query.rs` | 46 | M | Move; no `Eq` on float | K2-28 |
| 15 | `src\data\schema.rs` | 93 | M | Move; classification ceiling checks | K2-28 |
| 16 | `src\digest\mod.rs` | 7 | K | — | K2-13 |
| 17 | `src\digest\canonical.rs` | 28 | K | Golden vectors; domain separation | K2-13 |
| 18 | `src\digest\content.rs` | 46 | K | Constant-time equality? document; hex test vectors | K2-13 |
| 19 | `src\domain\mod.rs` | 17 | K | — | K2-14 |
| 20 | `src\domain\aggregate.rs` | 148 | K | EventBuffer state machine tests | K2-14 |
| 21 | `src\domain\entity.rs` | 22 | K | — | K2-14 |
| 22 | `src\domain\event.rs` | 158 | K | Remove wall-clock default `event_id`; inject | K2-14 |
| 23 | `src\domain\specification.rs` | 69 | K | — | K2-14 |
| 24 | `src\domain\value_object.rs` | 9 | K | — | K2-14 |
| 25 | `src\error\mod.rs` | 8 | K | Stable re-export list | K2-11 |
| 26 | `src\error\classification.rs` | 36 | K | Totality test (all codes mapped) | K2-11 |
| 27 | `src\error\code.rs` | 20 | K | Append-only registry; guard script | K2-11 |
| 28 | `src\error\context.rs` | 301 | F | `serde_json` behind `error-details`; concealment tests | K2-11 |
| 29 | `src\extension\mod.rs` | 17 | M | Re-export shim removed after move | K2-29 |
| 30 | `src\extension\capability.rs` | 87 | M | Move to `eghil-registry`; scope semantics | K2-29 |
| 31 | `src\extension\error.rs` | 92 | M | Move; map to `AppError` | K2-29 |
| 32 | `src\extension\identity.rs` | 172 | M | Move; digest format validation | K2-29 |
| 33 | `src\extension\manifest.rs` | 108 | M | Move; ABI policy out of kernel | K2-29 |
| 34 | `src\identity\mod.rs` | 15 | K | — | K2-07 |
| 35 | `src\identity\generation_id.rs` | 66 | K | Remove `Default`; v7 behind feature; digest derivation tests | K2-07 |
| 36 | `src\identity\operation_id.rs` | 84 | K | Remove `from_static` panic; parse fuzz | K2-07 |
| 37 | `src\identity\organization_id.rs` | 252 | K | `root()` explicit; Default policy per type | K2-07 |
| 38 | `src\identity\principal.rs` | 197 | K | Remove `Default`; sentinel tests | K2-07 |
| 39 | `src\identity\region_id.rs` | 90 | K | Remove `from_static`; parse fuzz | K2-07 |
| 40 | `src\identity\tenant_id.rs` | 66 | K | Remove `Default`; system tenant tests | K2-07 |
| 41 | `src\infra\mod.rs` | 18 | M | Re-export shim removed after move | K2-31 |
| 42 | `src\infra\capability.rs` | 64 | M | Move to `eghil-core` | K2-31 |
| 43 | `src\infra\error.rs` | 48 | M | Move; map to `AppError` | K2-31 |
| 44 | `src\infra\identity.rs` | 171 | M | Move; replace v4 with v7/injected | K2-31 |
| 45 | `src\infra\placement.rs` | 67 | M | Move; validate constraints | K2-31 |
| 46 | `src\lifecycle\mod.rs` | 15 | K | — | K2-08 |
| 47 | `src\lifecycle\ownership.rs` | 317 | M | Move to `eghil-core`; enforce dependency invariant in release | K2-27 |
| 48 | `src\lifecycle\resource_envelope.rs` | 99 | M | Move | K2-27 |
| 49 | `src\lifecycle\state.rs` | 126 | K | Canonical `AppState`; remove duplicate layer consumers | K2-08 |
| 50 | `src\lifecycle\transition.rs` | 114 | K | Totality + property tests | K2-08 |
| 51 | `src\limits\mod.rs` | 7 | K | — | K2-15 |
| 52 | `src\limits\budget.rs` | 47 | K | Overflow-safe limits; error code test | K2-15 |
| 53 | `src\limits\resource.rs` | 14 | K | — | K2-15 |
| 54 | `src\version\mod.rs` | 8 | K | — | K2-16 |
| 55 | `src\version\revision.rs` | 44 | K | Checked `next`; overflow policy | K2-16 |
| 56 | `src\version\semantic.rs` | 31 | K | Fix 0.x compatibility; norm tests | K2-16 |

---

## 4. Item-level invariant register

| Family | Anchor | Risk today | Target invariant |
|---|---|---|---|
| `PrincipalId` | `identity\principal.rs:10`, `Default:52`, `anonymous:43` | `Default` => nil principal; `(pub Uuid)` forgeable | No `Default`; private field; explicit `anonymous()` sentinel with `is_anonymous`; construction only via validated ctor |
| `TenantId` | `identity\tenant_id.rs:10,56` | nil tenant via `Default`; cross-tenant risk | No `Default`; nil rejected at boundaries |
| `GenerationId` | `identity\generation_id.rs:11,56` | nil generation | No `Default`; explicit `from_digest` |
| `OrganizationId` etc. | `organization_id.rs:15-205` | `Default` nil; `root()` nil | Keep `root()`; document nil; remove blanket `Default` where authority-bearing |
| `OperationId` | `operation_id.rs:15,36` | `from_static` panics; unbounded string | Validated `parse`; deprecate panicking ctor |
| `RegionId` | `region_id.rs:15,36` | `from_static` panics | Validated parse; no panic in prod paths |
| `MonotonicInstant` | `clock\monotonic.rs:8` | `pub Instant` forgeable/aliasing | Private field; `from_std`/`as_std`; docs forbid wall-clock aliasing |
| `SystemClock` | `clock\monotonic.rs:31-40` | IO in L0 | Move to L1 / feature-gate |
| `Deadline` | `deadline.rs:16,23` | `from_timeout` panics on overflow | `try_` canonical; deprecate panicking |
| `CancellationToken` | `cancellation\token.rs:40-149` | callbacks under lock; `catch_unwind` | Re-entrancy safe; strict once semantics; panic isolation test |
| `AppError` | `error\context.rs:29-36` | `details` may leak; manual serde | `PublicError` only on wire; `error-details` feature; concealment tests |
| `PublicError` | `error\context.rs:11` | public fields (intended) | Stable wire contract |
| Error codes | `error\code.rs:3-20` | stringly typed; append-only | Registry guard (already in KF02) |
| `AuthorizationRevision` | `version\revision.rs:36,23` | `next()` overflow panic | `checked_next`; monotonic non-wrap |
| `SemVer` | `version\semantic.rs:22` | 0.x minor compatibility wrong | Exact minor for 0.x; tests |
| `ResourceBudget` | `limits\budget.rs:10,29` | limits map mutable; overflow | Overflow-safe arithmetic; immutability option |
| `ResourceLedger` | `lifecycle\ownership.rs:245-283` | invariant only `debug_assert` | Release-mode enforcement + error |
| `EventBuffer` | `domain\aggregate.rs:59-148` | staged/ack state transitions | Total transition function; tests |
| `DomainEvent` | `domain\event.rs:17` | `event_id` uses `now_v7` | Inject ID/clock; default only for tests |
| `ContentDigest` | `digest\content.rs:8-42` | equality not constant-time (not secret) | Document non-secret; golden vectors |
| `CanonicalSerialize` | `digest\canonical.rs:7-24` | domain separation absent | Prefix domain tag; golden vectors |
| `DelegationGrant` | `agent\delegation.rs:67-83` | **all fields pub + Deserialize = forgeable**, wall clock | Private fields, validated ctor, injected `now`, attenuated capabilities |
| `ExtensionManifestSpec` | `extension\manifest.rs:13-27` | all fields pub; ABI hardcoded | Validated builder; ABI policy in registry |
| `PackageDigest` | `extension\identity.rs:84` | `len >= 32` accepts junk | Exact hex/base64url format |
| `SystemClock` + v7/v4 | `clock:35`, `infra\identity.rs:108` | entropy/time inside L0 | Injected IDs; v7 feature |

---

## 5. Dependency and feature plan

| Dep | Current use | Decision |
|---|---|---|
| `serde` | Derives across ID/data/extension/infra | Keep (required), `derive` feature |
| `serde_json` | `error\context.rs` details only | **Feature `error-details`** (default on for compat, target off for L0) |
| `thiserror` | `AppError`, domain errors | Keep |
| `time` | `Clock`/delegation expiry | Keep for wire types; no `now_utc` calls in L0 after K2-09/K2-30 |
| `uuid` | IDs, v4/v7 | Keep; `v7` behind `uuid-v7` feature; remove v4 random from infra on move |
| `sha2` | `ContentDigest` | Keep |

**Feature design (target):**

```toml
[features]
default = ["std", "uuid-v7", "error-details"]   # transitional
std = []
alloc = []                                      # implement or delete (K2-03)
uuid-v7 = []
error-details = ["dep:serde_json"]
```

Rules: no feature may pull an internal crate; `cargo check -p kernel --no-default-features` must succeed (std-only baseline); document the matrix in `crates\kernel\README.md`.

**Closure acceptance:** `cargo tree -e normal -p kernel` exactly matches the six externals; `deps-policy.toml` unchanged except documented feature note; `xtask dep-rules` clean.

---

## 6. Purity extraction (IO out of L0)

| IO site | Location | Action |
|---|---|---|
| `Instant::now` | `clock\monotonic.rs:11` | Move to `SystemClock::now_monotonic`; `MonotonicInstant::from_std` |
| `OffsetDateTime::now_utc` | `clock\monotonic.rs:35` | Move with `SystemClock` to L1 |
| `Uuid::now_v7` | `identity\*\`, `domain\event.rs:80` | Feature-gate; production paths accept injected UUID |
| `Uuid::new_v4` | `infra\identity.rs:109` | Replace with v7/injected on move |
| `OffsetDateTime::now_utc` | `agent\delegation.rs:133,243,255` | Remove; all methods take `now` |
| `serde_json` | `error\context.rs` | Feature-gate |
| `catch_unwind` | `cancellation\token.rs:142` | Keep (panic isolation), document unwind requirement |

Acceptance: `grep -R "now_utc\|Instant::now\|now_v7\|new_v4" crates/kernel/src` returns only items behind `system-clock`/`uuid-v7` features or absent after moves.

---

## 7. Consumer migration plan (13 dependents)

| Consumer | Manifest | Kernel surface used | Migration impact |
|---|---|---|---|
| `runtime` | `crates\runtime\Cargo.toml:22` | identity, deadline, clock, AppError, lifecycle | High (30 matches in serving) |
| `platform-services` | `:19` | identity, tenancy, error, delegation | High (40 in tenancy) |
| `control` | `:19` | identity, lifecycle, revision | Medium (28) |
| `application` | `:19` | AppState, lifecycle, error | Medium |
| `adapters` | `:63` | data, identity, error | Medium (data move) |
| `release` | `:19` | error, digest | Low |
| `build` | `:13` | error, digest | Low |
| `testkit` | `:22` | clock, deadline | Low |
| `eghil-core` | `platform\eghil-core\Cargo.toml:18` | re-exports identity/error | High (central re-export) |
| `eghil-repo-orders` | `:15` | AggregateRoot, DomainEvent, error | Low |
| `eghil` facade | `framework\eghil\Cargo.toml:38` | re-exports | Low |
| `eghil-runtime-control` | `:49` (optional) | identity, error | Medium |
| `multi-tenant-saas` | example | identity | Low |

**Sequencing (no big-bang):**

1. **Freeze** kernel public API (`cargo public-api` baseline).
2. **Add** new hardened APIs (`try_from_timeout`, `checked_next`, injected-now delegation, validated IDs) without removing old.
3. **Migrate** consumers in dependency order: kernel -> eghil-core -> runtime -> application -> control -> platform-services -> adapters -> release -> facade -> examples.
4. **Deprecate** old APIs with `#[deprecated(since, note)]`; compile with `-D warnings` to force migration.
5. **Remove** deprecated APIs and moved modules only after all 13 consumers + 115 test files compile.
6. **Codemod** lists: `rg "kernel::data"`, `kernel::extension`, `kernel::infra`, `kernel::agent`, then rewrite imports to `eghil_contracts::data`, `eghil_registry::extension`, `eghil_core::infra`, `eghil_identity::delegation`.

**Compatibility rule:** keep `AppError` name/serde contract frozen (1237 uses); never rename the six kernel externals; module moves are import-only, no behavioural change.

---

## 8. Test plan

| Layer | Tests | Tooling |
|---|---|---|
| Unit | Every module; add missing for clock, cancellation, deadline overflow, revision overflow, semver 0.x, package digest, ledger release invariant | `cargo test -p kernel` |
| Property | Deadline remaining/expired monotonicity; revision monotonic; budget bounds; ID parse round-trip; canonical digest determinism | `proptest` (dev-dep) |
| Compile-fail | Forged `VerifiedPrincipal`/`DelegationGrant`; `Default` removal; `serde_json::from_str` on authority types | `trybuild` (dev-dep) |
| Golden vectors | `ContentDigest` of fixed bytes; canonical serialization with domain tag | fixtures under `crates\kernel\tests\golden\` |
| Fuzz | `OperationId::parse`, `RegionId::parse`, extension digest parsing | `cargo-fuzz` target (not in normal CI) |
| API compat | Public API diff vs frozen baseline; semver | `cargo public-api`, `cargo semver-checks` |
| Dependency | Closure equals allowlist; no internal deps; no async | `cargo tree`, `xtask dep-rules` |
| Unsafe | Zero sites; inventory no drift; lint root present | `xtask unsafe-inventory` |
| Determinism | No wall clock in L0; double-run trace hash | `rg` guard + test |
| Miri (optional) | UB-free kernel tests | nightly `miri` |

Existing coverage: 9 files / ~40 tests (lifecycle 20, primitives 10, delegation 7, domain 6, others). Target: **every public item family has at least one direct test** and every invariant has a must-fail case.

---

## 9. Fitness function mapping (F1-F8)

| F | Requirement | Kernel evidence |
|---|---|---|
| F1 | Dependency policy | `xtask dep-rules`; allowlist diff |
| F2 | Closure | `cargo tree` exact match |
| F3 | Public API registry | `cargo public-api` baseline + diff |
| F4 | Semver | `cargo semver-checks` |
| F5 | Unforgeable authority | compile-fail suite (IDs, delegation, principal) |
| F6 | Lifecycle totality | transition table + property tests |
| F7 | Determinism | no wall clock; injected entropy; double-run |
| F8 | Unsafe | zero sites; inventory; lint root |

---

## 10. Task register (K2-01 .. K2-42)

### Wave K0 — Truth and freeze (entry)

| ID | Task | Files | Acceptance | Evidence |
|---|---|---|---|---|
| K2-01 | Freeze public API baseline | whole crate | `cargo public-api` snapshot committed | API baseline file |
| K2-02 | Add crate attributes + docs.rs matrix | `lib.rs` | `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]` (scoped), stability tiers documented | diff + rustdoc |
| K2-03 | Resolve dead `alloc` feature | `Cargo.toml` | implemented or removed; no dead feature | manifest review |
| K2-04 | Closure proof | `Cargo.toml` | `cargo tree` equals 6 externals, 0 internal | tree report |
| K2-05 | Consumer inventory | 13 manifests | every consumer + test mapped | inventory table |

### Wave K1 — Invariant hardening (no API break)

| ID | Task | Files | Acceptance |
|---|---|---|---|
| K2-06 | Error contract tests | `error\context.rs`, code registry | concealment + append-only |
| K2-07 | Identity validation | `identity\*` | parse fuzz; nil/sentinel tests |
| K2-08 | Lifecycle totality | `lifecycle\state.rs`, `transition.rs` | all pairs covered |
| K2-09 | Clock split | `clock\monotonic.rs` | `SystemClock` moved/featured; no IO |
| K2-10 | Deadline overflow | `deadline.rs` | `try_` canonical; no panic |
| K2-11 | Error details feature | `error\context.rs` | feature matrix check |
| K2-12 | Cancellation re-entrancy | `cancellation\token.rs` | re-entrant + panic callbacks |
| K2-13 | Digest golden vectors | `digest\*` | fixed vectors + domain tag |
| K2-14 | Domain determinism | `domain\event.rs`, `aggregate.rs` | injected id/clock |
| K2-15 | Limits overflow | `limits\budget.rs` | checked arithmetic |
| K2-16 | Revision/semver | `version\*` | checked next; 0.x rule |

### Wave K2 — Breaking hardening + migration

| ID | Task | Files | Acceptance |
|---|---|---|---|
| K2-17 | Remove authority `Default` | `identity\principal/tenant/generation` | compile-fail proves removal; consumers migrated |
| K2-18 | Seal `DelegationGrant` | `agent\delegation.rs` | private fields; validated ctor |
| K2-19 | Inject `now` in delegation | `agent\delegation.rs` | no wall clock |
| K2-20 | Private `MonotonicInstant` | `clock\monotonic.rs` | ctor only |
| K2-21 | Ledger release invariant | `lifecycle\ownership.rs` | release-mode enforcement |
| K2-22 | EventBuffer state machine | `domain\aggregate.rs` | total transitions |
| K2-23 | Package digest format | `extension\identity.rs` | exact encoding |
| K2-24 | Manifest validation | `extension\manifest.rs` | policy moved/validated |
| K2-25 | SemVer 0.x fix | `version\semantic.rs` | compatibility matrix |
| K2-26 | Consumer migration batch 1 | eghil-core, runtime | compile + tests |

### Wave K3 — Module extraction

| ID | Task | Files | Acceptance |
|---|---|---|---|
| K2-27 | Move lifecycle ownership/envelope | `lifecycle\ownership.rs`, `resource_envelope.rs` | imports migrated |
| K2-28 | Move data contracts | `data\*` | `eghil-contracts` owns; consumers migrated |
| K2-29 | Move extension governance | `extension\*` | `eghil-registry` owns |
| K2-30 | Move delegation | `agent\*` | `eghil-identity` owns |
| K2-31 | Move infra contracts | `infra\*` | `eghil-core` owns |
| K2-32 | Remove kernel shims | moved modules | kernel has no moved module |
| K2-33 | Consumer migration batch 2 | platform-services, adapters, control | compile + tests |
| K2-34 | Consumer migration batch 3 | release, build, facade, examples | compile + tests |

### Wave K4 — Evidence and CI

| ID | Task | Acceptance | Evidence |
|---|---|---|---|
| K2-35 | Property suite | all invariants covered | test report |
| K2-36 | Compile-fail suite | forged types rejected | trybuild output |
| K2-37 | Golden/fuzz suites | digest + parsers | fixtures/fuzz run |
| K2-38 | API/semver gate | diff approved | public-api + semver report |
| K2-39 | Unsafe/lint gate | 0 sites; lint root asserted | inventory JSON |
| K2-40 | Dep/closure gate | exact allowlist | tree + dep-rules |
| K2-41 | Determinism gate | no IO/clock in L0 | grep/guard report |
| K2-42 | Exit evidence pack | all above bound to commit | evidence bundle |

---

## 11. Execution waves and exit gate

```
K0 truth/freeze  -> K1 invariants (non-breaking) -> K2 breaking + migration
   -> K3 extraction -> K4 evidence -> R2 exit (W2, G1, G4)
```

**Exit criteria (all must be signed on the same commit):**

1. 56-file disposition implemented (kept/hardened/moved), zero moved code left in kernel.
2. Kernel closure = 6 externals, 0 internal, 0 async; `alloc` resolved.
3. No wall-clock/entropy IO in L0; feature matrix checks.
4. Unforgeability compile-fail suite green; authority `Default` removed.
5. Delegation grant sealed; no wall clock.
6. Property + golden + fuzz + lifecycle totality evidence.
7. All 13 consumers and 115 test files compile; API/semver diff approved.
8. `xtask dep-rules`, `unsafe-inventory`, `kf02` source guards green.
9. Evidence bundle bound to commit with signer.

---

## 12. Risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| `AppError` 1237 call sites | rename breaks workspace | freeze name/serde; internals only |
| `TenantId` 763 uses + `Default` removal | wide compile break | codemod + deprecation window + per-crate gates |
| Moving data/extension/infra/agent | import churn, cycle risk | strict upward moves; target crates already depend on kernel (no cycle) |
| `Serde` contract drift | external consumers | baseline + semver-checks |
| Delegation sealing | agent tests | migrate tests with injected clock |
| Kernel is already clean | over-refactor risk | keep L0 modules stable; move only non-TCB |
| Phase R3 dependency | lifecycle work overlaps R3 | coordinate `AppState` canonicalization with DCODE-10 |

---

## 13. Definition of done (kernel layer)

Kernel is done when it is **small, pure, deterministic and unforgeable**: six vetted externals, zero internal deps, zero IO, zero unsafe, one canonical lifecycle, validated authority types, and every invariant proven by a test that can fail. Anything that is policy, orchestration, IO or governance lives in L1 or above.

---

**End of kernel layer all-to-all master plan.**
