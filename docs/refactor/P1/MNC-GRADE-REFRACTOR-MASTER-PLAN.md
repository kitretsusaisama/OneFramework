# EGHIL — MNC-GRADE REFACTOR MASTER PLAN (Harness)

**Document class:** Engineering execution harness / master plan (proposed target, not an acceptance record)
**Date:** 2026-12-02
**Plan version:** 1.0 (V9 engineering specification + V8 architecture + V6 master plan consolidation)
**Status:** PHASE R0 COMPLETED (execution portion) - baseline truth executed and reported in [`R0/BASELINE-TRUTH-REPORT.md`](R0/BASELINE-TRUTH-REPORT.md); final W0 exit-gate sign-off pending in the step ledger; refactor execution pending. No source changes are authorized by this document alone; every phase requires its exit gate evidence.
**Owner-of-record:** Architecture board + accountable owner groups (Kernel maintainer, Framework capability owner, Application team, Security owner, Data owner, Release owner, SRE/operator, Governance)

---

## 0. Why this harness exists

The four controlling artifacts reviewed in full this session:

| # | Artifact | Exact consulted range | Total lines | Role in precedence |
|---|---|---|---|---|
| 1 | `RFC Index.md` | L0-98 (whole file) | 98 | RFC-0000 index/process — requirement decomposition, ID scheme, verification methods, evidence, change process |
| 2 | `EGHIL-ONE-FRAMEWORK-CONSOLIDATED-MASTER-PLAN-V6 (1).md` | L0-6169 (whole file) | 6169 | V6 controlling architecture/execution plan — V4 Kernel/Framework/Application, W0-W16, G0-G12, EPIC K1-K6, final verdict |
| 3 | `Tab 1.md` | L2612 (whole file) | 2612 | V9 Production Engineering Specification — V9 increments, G1-G14 gaps, authority types, activation CAS, simulation, durable execution, overload, WASM, supply chain, crypto, performance, SLO, cells, fitness, readiness |
| 4 | `EGHIL-ONE-FRAMEWORK-PRODUCTION-ARCHITECTURE-SPEC-V8 (1).md` | whole file | 3143 | V8 architecture/repository layout — L0/L1/L2, M0-M6 migration, contracts, no-rebuild, security, CI/CD, qualification matrix, decision requests |

Companion controlling sources referenced by the above (read for context, not re-litigated here):
- V6 master plan companions: V2 enterprise product spec, V3 no-rebuild addendum, V4 Kernel/Framework/Application plan, V5 Laravel/Next.js developer product plan.
- V8 addendum sections inside the V8 spec: §21 audit reality, §22 views, §23 authority, §24 kernel, §25 contracts, §26-28 runtime/data, §29-31 security/no-rebuild/WASM, §32-34 observability/verification, §35-37 DX/performance/gates, §38-40 qualification matrix/decisions.

**Controlling precedence (must never be waived):**
1. Ratified ADR > RFC > V9 > V6 retained material. Where RFC and V9 disagree, V9 is fixed in the same change.
2. V6 controlling decisions are the only controlling top-level layer model (Kernel L0 → Framework/Platform L1 → Application L2).
3. Modular monolith is the default topology; cells are a multi-tenant production profile, not the default.
4. No claim (feature, capability, no-rebuild, performance, compliance, readiness) may be expressed without evidence at the appropriate class.

---

## 1. Normative extraction rules (the "never miss one word" contract)

Before any refactor task is written down, the harness enforces these extraction rules so that no normative sentence from the four artifacts is silently dropped:

1. **Keyword discipline (BCP 14, as written):** `MUST`, `MUST NOT`, `SHOULD`, `SHOULD NOT`, `MAY` are normative only when written in capitals. Lowercase or synonym usage is non-normative prose.
2. **Depth discipline:** Layer → sub-layer → component → element. RFC covers a layer or group of sub-layers; numbered section = sub-layer; subsection = component; table row = element.
3. **Requirement ID discipline:** IDs use the form `AREA-TOPIC-NNN` (e.g. `EXE-DSP-010`, `EXE-ADM-013`, `V9-A3`) and are never reused or renumbered. Withdrawn requirements keep their ID and are marked withdrawn.
4. **Verification method vocabulary (`Verified by`):** `UT` unit, `PT` property, `CF` compile-fail, `MC` model check, `SIM` deterministic simulation, `PG` real PostgreSQL, `ADV` adversarial, `LOAD` load/soak, `DRILL` operational drill, `REVIEW` human review, `FIT-Fnn` fitness function (V9 §16).
5. **Evidence rule:** a requirement ID is a valid `claim` in an evidence record (V9 §17.1). A requirement with no evidence is **untested, not satisfied**.
6. **Status vocabulary (never collapse):** `SOURCE_PRESENT`, `STATIC_PASS`, `UNIT_PASS`, `CONTRACT_PASS`, `INTEGRATION_PASS`, `ADVERSARIAL_PASS`, `RECOVERY_PASS`, `CHAOS_PASS`, `PERFORMANCE_PASS`, `OPERATIONAL_PASS`, `PRODUCTION_QUALIFIED`, `NOT_RUN`, `BLOCKED`, `FAILED`, `RISK_ACCEPTED_WITH_EXPIRY` (V6/V9). V9 adds `INDEPENDENTLY_REVIEWED`. A weighted score must never average away a critical identity, data-isolation, integrity or recovery failure.
7. **Risk classes:** R0 wording-only, R1 additive, R2 behaviour/hot-path/user-visible, R3 security/tenancy/data/protocol/crypto/release. Changed-path rules must match declared class; mismatch fails the PR. R3 requires model check/simulation, real-PostgreSQL isolation suite, threat-model update, second reviewer from owning security/data group, extra canary wave.
8. **Change process:** PR edits RFC + names affected requirement IDs when a MUST changes; risk class R3/R2/R0; owner + cross-RFC reviewer approve (R3 also security owner); status moves Draft → Proposed → Accepted → Implemented → Qualified; waivers live in a waiver file with owner, reason, scope, expiry.

---

## 2. Module inventory → refactor work packages → phase mapping

Every module named in V8/V9/V6 must be classified before any move. Deletion/migration allowed only after consumer enumeration, behavior mapping, API/feature preservation or migration, test/evidence migration, owner approval, rollback proof and orphan-reference check (V6 §23.4 / V8 §17.3).

| Module family | Canonical source location(s) | V8/V9 disposition | Refactor work package(s) | Owning phase |
|---|---|---|---|---|
| Kernel primitives | `crates/kernel/src/{id,error,time,cancellation,lifecycle,resource,digest,version,context,capability}` + legacy `agent,data,domain,extension,infra,identity,limits,clock,deadline,lifecycle` | Narrow TCB; split primitive vs policy/orchestration; move policy-orchestration upward; principal→`eghil-identity` | WP-KERNEL-01..05 | R2 |
| Runtime | `crates/runtime/src/{engine,request,routing,serving,generation,wasm,job,query,component}` | One host lifecycle, typed composition, execution envelope, module contracts, adapter contracts | WP-RUNTIME-01..08 | R3, R7 |
| Platform services | `crates/platform-services/src/**` + `platform/eghil-*/` | Capability ownership map; no dumping ground | WP-PLAT-01..12 | R3, R5, R6 |
| Public facade | `framework/eghil/` | Curated facade; no private crate re-export leakage; API registry | WP-FACADE-01..03 | R4 |
| Authorities | `crates/{build,release,control}/` | Separate build/sign/control/serving authorities | WP-AUTH-01..03 | R7, R8 |
| Adapters | `crates/adapters/src/{database,cache,messaging,storage,identity}` | Provider conformance; PG vs MySQL independent | WP-ADT-01..06 | R5, R6 |
| CLI/tooling | `tooling/{eghil-cli,eghil-templates,eghil-testkit,eghil-console,eghil-module-marker}` + `automation/{eghil-analyzer,eghil-codegen}` | One command model; generated apps independent | WP-DX-01..07 | R0, R4, R8 |
| Database/specs/conformance/evidence/obs/distribution/trust/install/config/resources/fuzz/bench — remaining module families | respective top-level dirs | Governance registries; no duplicate authorities | WP-GOV-01..10 | R0, R8, R8 |

---

## 3. Phase harness — R0 … R8 (dependency-ordered, each with sub-phases / tasks / acceptance criteria / features / enterprise double-checks / exit evidence)

### Phase R0 — Baseline truth and harness construction (V8-00 / W0 / EPIC K1)

**Sub-phases / tasks**
- S0.1 Source fingerprint: `git rev-parse HEAD`, `git status --porcelain=v2`, archive digest, dirty-tree state.
- S0.2 Toolchain: `rustc -Vv`, `cargo -V`, target list, linker identity; `cargo metadata --locked --format-version 1`.
- S0.3 Package graph: 79 members / 20 exclusions; feature graph; public API registry vs source.
- S0.4 KF/RF traceability: KF00–KF23, RF01–RF18 map to source/tests/owner/evidence.
- S0.5 Baseline commands & evidence: fmt/check/tests/DB availability; record as source-bound evidence.

**Acceptance criteria**
- Reproducible baseline report produced from canonical Git checkout; no archive-only substitution.
- Every unrun command recorded as `NOT_RUN` with environment reason and owner.
- No invented pass states; static guard results labelled `STATIC_PASS` only with source fingerprint.

**Features:** none new (baseline only).
**Enterprise double-checks:** W0 exit — reproducible baseline, no inferred pass, no destructive modification.
**Exit evidence:** baseline fingerprint + KF/RF ledger + risk register.

### Phase R1 — Governance and architecture ratification package (V8-01 / W1 / EPIC K2)

**Sub-phases / tasks**
- S1.1 Assign accountable owner + backup reviewer per package (0 of 79 currently approved).
- S1.2 Reconcile nine umbrella packages with all workspace members/exclusions.
- S1.3 Resolve public/private facade policy (`framework/eghil` sole normal app dependency).
- S1.4 Approve/resolve 16 transitional dependency exceptions (each: owner, approving ADR, expiry milestone, threat impact, removal test).
- S1.5 Resolve 7 historical findings; ratify constitution v2 via authorized maintainers.

**Acceptance criteria**
- Explicit signed owner decisions; governance records match repository.
- No AI/system-generated approval substitutes for maintainer authority.

**Enterprise double-checks:** G1 architecture — ratified ADRs, ownership, dependency policy, graph checks; unapproved critical boundary/cycle fails.

### Phase R2 — Kernel minimization and TCB qualification (V8-02 / W2 / EPIC K5)

**Sub-phases / tasks**
- S2.1 File-by-file kernel disposition: `identity/*_id`→L0 subject to type/API review; `identity/principal.rs`→split principal-ref (L0) vs verified principal (L1); `error/*`→L0 core + L1 mapping; `clock/deadline/cancellation`→L0 contracts; `lifecycle/state|transition`→L0 only if generic/policy-free; `lifecycle/ownership|resource_envelope`→split; `limits/*`→L0 values/enforcement L1; `digest/*`→L0 identity types or L1 integrity; `version/*`→L0 primitives/enforcement L1; `domain/*`→L1 toolkit or L2; `data/*`→L1 contracts; `extension/*`→L1 governance; `infra/*`→L1 contracts; `agent/*`→L1 capability.
- S2.2 Kernel dependency closure allowlist (F2): diff `cargo tree -e normal -p kernel` vs allowlist; F1 deps-policy over `cargo metadata --locked`; F8 unsafe inventory (`#![forbid(unsafe_code)]` default).
- S2.3 Kernel public API/compat: F3 rustdoc JSON registry diff; F4 semver; property/fuzz/compile-fail/API-compat suites.

**Acceptance criteria**
- Kernel has no Framework/Application/vendor I/O deps; TCB gates pass; per-file kernel map approved; no forbidden edge.

**Features:** kernel primitive set stabilization (IDs, errors, time/deadline, context, capability refs, budgets).
**Enterprise double-checks:** W2 exit; G1; security owner review for authority-bearing moves.

### Phase R3 — Framework contract consolidation and single boot/runtime path (V8-03 / W3 / EPIC K3)

**Sub-phases / tasks**
- S3.1 One composition root (public facade → application host + composition root → capability APIs → owned ports → provider adapters).
- S3.2 Typed host lifecycle state machine `Created → Configured → Validated → Prepared → Starting → Ready → Draining → Stopping → Stopped` (+`Failed/Degraded/RecoveryRequired/Quarantined`) with consuming transitions.
- S3.3 `OpCtx` operation envelope (op, deadline, cancel, generation pin, fence, trace; trace = correlation only).
- S3.4 Serving handle: publication is **not** `ArcSwap`; verified mechanism is `EpochRegistry` (`AtomicU64` + `RwLock<Arc<ActivationSet>>`) + `ServingPlane`; choose arc-swap migration or formalize the epoch-RwLock; pins/drain with loom proof; no partial generation mix.

**Acceptance criteria**
- One boot path, one lifecycle, one execution envelope; no duplicate registries/lifecycles.

**Features:** composition/host/execution contracts; capability module contracts (§V4.2.4 full checklist).
**Enterprise double-checks:** W3 exit; G2/G3.

### Phase R4 — Facade and external golden-path DX (V8-04 / W4 / EPIC K3+K4)

**Sub-phases / tasks**
- S4.1 Curated `eghil` prelude/facade; supported feature groups (`minimal`, `web`, `data-postgres`, `data-mysql`, `enterprise`, `wasm`, `agents`); feature-combination isolation.
- S4.2 External consumer fixture: clean dir, only `eghil` + documented third-party deps, no private crate/path deps; F15 build outside workspace; F16 docs compile.
- S4.3 CLI foundation: `eghil new/dev/check/test/doctor/...` stable contracts, exit codes, JSON, diagnostics.

**Acceptance criteria**
- Clean external app builds/runs/serves/dumps via facade only; CLI clean-machine install pass.

**Features:** public facade profiles; DX commands.
**Enterprise double-checks:** G2 developer product; G3 core behavior.

### Phase R5 — Identity, authorization, tenancy (V8-05 / W5 / EPIC K5)

**Sub-phases / tasks**
- S5.1 Unforgeable authority types (V9 §2, RF15 closure): `VerifiedPrincipal` mint only via `eghil-identity`; `Grant<A,R>` mint only via `eghil-policies`; `TenantScope/TenantTx`; no `Deserialize`/`Default`/public ctor on authority types; compile-fail suite incl. `serde_json::from_str`; F5; task-locals banned via clippy.
- S5.2 Authorization engine: **no Cedar/Biscuit in the tree**; authorizer of record is `PolicyEngine::decide` (eghil-policies:116-233), hardened (golden decision suite, deny-on-evaluation-error, revision/cache staleness); Cedar/Biscuit only via ADR-backed adapter.
- S5.3 Tenant data plane (V9 §6): roles `eghil_owner`/`eghil_platform`/`eghil_trust_verifier`/`eghil_key_agent`/`eghil_tenant`/`eghil_report` (no BYPASSRLS); fail-closed `current_setting('eghil.tenant_id')` + DB-login binding `eghil_session_tenant()`; `TenantGuardedPool` binding check + GUC re-check; tenant-leading keys; RLS restrictive/permissive policies; catalog proof zero rows (F9); leak tests §6.8; MySQL per-tenant DB.

**Acceptance criteria**
- Forged principal rejected at compile and runtime; cross-tenant substitution denied across DB/cache/storage/events/jobs/search/exports/audit; §5.6 and §6.8 pass on real PostgreSQL as runtime roles.

**Features:** identity/authorization/tenancy capability packs.
**Enterprise double-checks:** W5 exit; G4; security owner; R3 risk class for authority changes.

### Phase R6 — Durable execution (V8-06 / W6 / EPIC K6)

**Sub-phases / tasks**
- S6.1 Durable tables/contracts (§7): outbox (tenant/event/aggregate_seq/PK, partition by range), inbox, aggregate cursor, idempotency ledger, job queue, external_call ledger.
- S6.2 Outbox relay: business write + outbox insert atomic in `TenantTx`; relay partitions by `hash(aggregate_id) % P` with fenced lease; publish then `published_at` update with lease epoch check; crash→republish absorbed by inbox.
- S6.3 Inbox consumer: `ON CONFLICT DO NOTHING` insert; cursor compare (equal→apply, lower→dup, higher→park); broker ack after commit.
- S6.4 Idempotency ledger semantics; job claim/complete fencing (`lease_epoch` check in completing write; 0 rows→rollback); sweeper backoff/dead; external call unknown→reconcile.

**Acceptance criteria**
- §7.7 invariants hold in simulation and on real PostgreSQL: no lost committed outbox row; no duplicate business effect; per-aggregate order; stale lease commits nothing.

**Features:** durable execution capability pack.
**Enterprise double-checks:** W6 exit; G5 data; data owner; real-provider tests (PG/MySQL separate).

### Phase R7 — No-rebuild D0/D1/D2 (V8-07 / W8–W9 / RF16, RF11, RF12 closure)

**Sub-phases / tasks**
- S7.1 Activation ledger + CAS (§3): `control.fence`, `control.generation`, `control.activation`, `control.active_head`, `control.node_ack`; invariants A1–A7; CAS commit; controller procedure; serving-node procedure.
- S7.2 Formal spec + simulation (§4): TLA+/Quint/P; determinism (seed runs twice, trace hash equal else `NON_DETERMINISTIC`); ports for time/entropy; nemesis menu; oracles A1-A7; spec-to-code trace validation; change coupling.
- S7.3 D2 WASM runtime (§9): pooling allocator/InstancePre/COW/import resolution per (artifact digest, grant set); WIT world `eghil:extension@2.0.0`; trust tiers; ABI v1 frozen/v2 experimental; hostile module suite; isolation.
- S7.4 No-rebuild guarantees measured separately: `NR-BUILD`, `NR-RESTART`, `NR-INTERRUPTION`, `NR-FLEET`, `NR-ROLLBACK`.

**Acceptance criteria**
- A1-A7 model-checked/simulated; hostile-module suite passes; `NR-BUILD`/`NR-RESTART` measured separately; rejected candidate leaves active generation unchanged.

**Features:** D0/D1/D2 dynamic update capability (D3 always normal build).
**Enterprise double-checks:** W8/W9 exits; G6 no-rebuild; release owner; canary waves.

### Phase R8 — Release, operations, performance, reference qualification (V8-08 / W10–W16 / EPIC K6 + M6)

**Sub-phases / tasks**
- S8.1 Build L3, reproducible builds, TUF, SBOM (§10): ephemeral runners, provenance, reproducibility controls, cargo-deny/vet/auditable, canonical SBOM, verification policy.
- S8.2 Crypto/keys (§11): key hierarchy, hybrid PQ mTLS (`X25519MLKEM768`), algorithm agility, drills.
- S8.3 Observability/SLO/burn alerts (§12-13): SLO YAML, burn-rate multiwindow, error budget, telemetry pipeline, golden signals, runbooks.
- S8.4 Cells/DR/overload/canary (§14-15, §8): cell contract, placement directory, shuffle sharding, restore drill, rollout waves, auto-rollback.
- S8.5 Performance (§12-22): instruction-count lane, wall-clock micro, macro load; capacity arithmetic; efficiency budgets.
- S8.6 Reference applications & PRR (§14 V6, V9 §25, V8 §38): SaaS/workflow/commerce/healthcare/API/agent journeys; GA per feature+adapter+platform+profile.

**Acceptance criteria**
- First service profile passes computed readiness check (`ready(release, profile) = ∀ claim ∈ required(profile, max risk): latest(claim).status ∈ {PASS, RISK_ACCEPTED_WITH_EXPIRY ∧ not expired} ∧ not STALE`); RC/GA gates G0-G12 per exact candidate.

**Features:** release/ops/performance qualification packs.

---

## 4. Module-wise task breakdown (refactor work packages by module family)

For each module family, the harness prescribes the work package sequence. No work package may start before its prerequisite contract phase completes.

- **Kernel family:** WP-KERNEL-01 (inventory+disposition) → WP-KERNEL-02 (primitive consolidation) → WP-KERNEL-03 (policy split upward) → WP-KERNEL-04 (dep closure/Fitness F1-F8) → WP-KERNEL-05 (public API/TCB gates).
- **Runtime family:** WP-RUNTIME-01 (lifecycle/state) → WP-RUNTIME-02 (execution envelope/OpCtx) → WP-RUNTIME-03 (generation handle/CAS) → WP-RUNTIME-04 (admission pipeline) → WP-RUNTIME-05 (WASM runtime) → WP-RUNTIME-06 (worker/lease/durable) → WP-RUNTIME-07 (observability integration) → WP-RUNTIME-08 (shutdown/drain).
- **Platform-services family:** WP-PLAT-01 (identity) → WP-PLAT-02 (authorization) → WP-PLAT-03 (tenancy) → WP-PLAT-04 (audit/integrity) → WP-PLAT-05 (events/jobs) → WP-PLAT-06 (config/flags) → WP-PLAT-07 (telemetry) → WP-PLAT-08 (governance) → WP-PLAT-09 (AI/agents) → WP-PLAT-10 (notifications/export) → WP-PLAT-11 (cache/storage/search) → WP-PLAT-12 (connector/kit).
- **Adapter family:** WP-ADT-01 (PG tenant_tx/RLS) → WP-ADT-02 (PG durable outbox/inbox/idempotency/jobs) → WP-ADT-03 (MySQL independent design) → WP-ADT-04 (cache/storage/search tenant keys) → WP-ADT-05 (messaging/broker isolation) → WP-ADT-06 (provider conformance suites).
- **Authority family:** WP-AUTH-01 (build) → WP-AUTH-02 (release/signing) → WP-AUTH-03 (control/serving separation).
- **DX family:** WP-DX-01 (CLI command contracts) → WP-DX-02 (generator/blueprints) → WP-DX-03 (devloop/classifier) → WP-DX-04 (testkit) → WP-DX-05 (diagnostics/doctor) → WP-DX-06 (package/distribution) → WP-DX-07 (docs/golden path).
- **Governance/evidence family:** WP-GOV-01 (registries) → WP-GOV-02 (specs) → WP-GOV-03 (conformance suites) → WP-GOV-04 (evidence schema) → WP-GOV-05 (observability/SLO) → WP-GOV-06 (distribution/trust) → WP-GOV-07 (install) → WP-GOV-08 (config) → WP-GOV-09 (resources) → WP-GOV-10 (fuzz/bench).

Each work package lists: owning capability owner, prerequisite phase, tasks, acceptance criteria, features touched, evidence artifacts, exit gate.

---

## 5. Requirement traceability matrix (normative → source → phase/task → acceptance → evidence)

Key normative anchors and their harness mapping (representative of the full matrix; the full matrix lives in the step ledger and per-phase docs):

| Requirement / invariant | Source | Phase / task | Acceptance criterion | Evidence |
|---|---|---|---|---|
| V9 §2 unforgeable `VerifiedPrincipal`/`Grant`/`TenantScope` | Tab 1 L44-97, §2.5 | R5/S5.1 | No external construction; no `Deserialize`/`Default`/pub-ctor; compile-fail + fitness | F5, CF suite |
| V9 §3 activation CAS invariants A1-A7 | Tab 1 L134-248, §3.1 | R7/S7.1 | Single CAS commit; fence predicate; pinning; rollback=new activation; idempotent activation | TLA+, SIM, real PG |
| V9 §4 simulation/determinism | Tab 1 L250-290 | R7/S7.2 | Seed×2 trace hash equal; oracles continuous; failing seeds are artifacts | SIM 500 seeds |
| V9 §5 Cedar authorize/deny-on-error/grant/cache | Tab 1 L292-362 | R5/S5.2 | Golden suite; revocation within bound; delegation attenuation | §5.6, PT/ADV |
| V9 §6 tenant data plane | Tab 1 L364-463 | R5/S5.3 | RLS restrictive+permissive; catalog proof zero rows; §6.8 leak tests | F9, §6.8 |
| V9 §7 durable execution invariants | Tab 1 L465-601 | R6/S6 | §7.7 invariants | SIM + real PG |
| V9 §8 overload control | Tab 1 L602-659 | R8 | Metastability/noisy-neighbour/Priority-inversion suites | §8.3 |
| V9 §9 WASM engine/host-imports | Tab 1 L661-728 | R7/S7.3 | Hostile module suite; isolation | §9.5 |
| V9 §10 supply chain/build L3 | Tab 1 L730-792 | R8/S8.1 | Rejection suite; §10.5 | G8 |
| V9 §11 crypto/PQ | Tab 1 L794-833 | R8/S8.2 | Drills; agility allow-list | G4 |
| V9 §12-13 performance/SLO | Tab 1 L835-945 | R8/S8.3 | Burn alerts; budgets | G7/G9 |
| V9 §14-15 cells/canary/rollback | Tab 1 L947-1050 | R8/S8.4 | Restore drill; auto-rollback | G8/G6 |
| V9 §16 fitness functions F1-F16 | Tab 1 L1052-1100 | R2/R5/R8 | Each rule has must-fail+must-pass fixture; expired waiver fails build | F1-F16 |
| V9 §17 readiness/evidence/risk classes | Tab 1 L1102-1163 | cross-phase | `ready(release,profile)` formula; evidence staleness via closure digest | V.4 |
| V9 §18 V9 increments (V9-0 evidence, V9-1 fitness, V9-2 authority) | Tab 1 L1165-1191 | R0-R7 | Sequence: evidence → fitness → authority | V9-A* |
| V9 §20 no-rebuild | Tab 1 L1253-1313 | R7 | NR-BUILD/RESTART/INTERRUPTION/FLEET/ROLLBACK; class-vs-admission split | V8-07 |
| V9 §21-25 self-heal/perf/perf-threat/distribution/methodology | Tab 1 L1315-1666 | R8/R7/R5 | Guardrails; budgets; §25.6 DoD | V8-08 |

(Full mapping for V6 W0-W16, G0-G12, EPIC K1-K6, V8 phases V8-00..V8-08, V9 G1-G14, M0-M7 is recorded in the step ledger §5 and expanded per-phase in the execution backlog below.)

---

## 6. Execution sequence and dependency gates (controlling order)

**Immediate execution sequence (V6 §23 / V8 §37 / V9 §18):**
1. W0/V8-00 baseline truth refresh → reproducible source fingerprint.
2. W1/V8-01 governance closure (owners/dispositions/ADR/exception/finding).
3. W2/V8-02 kernel TCB + F1-F8.
4. W3/V8-03 single boot/runtime path.
5. W4/V8-04 external golden-path DX.
6. Then W5+ security/tenant/data, W6 durable, W7+ no-rebuild, W8+ release/ops/performance/qualification — never start later phases before earlier gates pass.

**First executable vertical slice (V8 §37.1 / V9 methodology Stage 1-4):** external generated app → `framework/eghil` facade → one composition root/host → one request/operation path → kernel primitives + one adapter port; proof: clean install, `cargo build --locked`, liveness≠readiness, typed command+query, deny reason, graceful drain, digest/provenance, clean-env rerun.

**Hard gates that must not be bypassed:**
- G0 source/evidence integrity; G1 architecture; G2 build; G3 functional; G4 security; G5 data; G6 reliability; G7 performance; G8 supply chain; G9 operations; G10 compatibility; G11 documentation; G12 independent approval.

---

## 7. Enterprise double-checks (per phase, per capability)

For every phase and capability, the harness requires simultaneously:
- **Owner:** named accountable owner + backup reviewer (V9 §19.3, V8 §21.3).
- **Evidence:** current, signed, input-bound record; staleness via `inputs_closure_digest` (V9 §17.1).
- **Gate:** the phase's exit gate must be `PASS`/`RISK_ACCEPTED_WITH_EXPIRY ∧ not expired` for required claims; `NOT_RUN` ≠ pass.
- **Risk:** R0-R3 declared in PR; changed-path rules enforce match; R3 extra controls.
- **Approval:** named approvers for release (G12); architecture board for ADRs; security owner for SEC/DAT/EXT/ATH protocol MUSTs.
- **Operational:** runbooks for top failure modes executed by someone other than author; SLO owner; on-call.

---

## 8. Senior CTO / senior engineer conformance checklist (harness enforcement)

The refactor must satisfy, at all times, these senior-review invariants (each traceable to the four artifacts):

1. Kernel: no framework/application/vendor I/O; no hidden global state; no ambient authority; no panic on expected failure; no unsafe without inventory; dependency-by-dependency justification; TCB minimization not line-count minimization.
2. Facade: curated re-exports, not dependency aggregator; feature profiles isolated (resolver 2 + feature unification tests); prelude conservative; API registry authoritative.
3. Authority: IDs ≠ authority; principal/tenant/grant/capability ≠ authority; default deny; deny-on-error; grants rechecked at effect time; no task-locals for principal/tenant/grant; crossing process boundary uses signed `PrincipalAssertion`; WASM guests never receive authority values.
4. Tenancy: tenant ≠ authorization; RLS defense-in-depth with non-owner roles; `FORCE RLS`; transaction-local context cleared before pool return; tenant-leading keys; crypto-shredding for deletion.
5. Durable execution: at-least-once + idempotent effects; outbox/inbox atomicity; idempotency ledger; lease epoch fencing; external-call reconciliation; never claim exactly-once across arbitrary external systems.
6. No-rebuild: classifier advisory ≠ trust authority; manifest claiming D0 with executable bytes rejected; immutable generations; CAS fencing; NR-BUILD/RESTART/INTERRUPTION/FLEET/ROLLBACK separate; rollback=new generation; in-flight pinning.
7. Evidence: source-bound, toolchain-bound, environment-bound records; `NOT_RUN`/`BLOCKED`/`FAILED`/`RISK_ACCEPTED_WITH_EXPIRY` distinct; staleness derived by CI.
8. Docs/code: target tree is target; no mass moves/deletes before gates; no empty placeholder crates; no duplicate registries; one authority per fact.

---

## 9. MNC-grade completion definition (what "ALL MNC GRADE" requires before this harness may be closed)

A capability may be declared MNC-grade (enterprise-grade) only when, for the exact candidate:
- G0–G12 all have current evidence or explicit approved blockers with expiry;
- every mandatory requirement of the four artifacts has a requirement ID, owner, verification method, evidence record and (for MUSTs) implementation;
- the first external golden path passes from clean environment;
- reference applications pass documented journeys;
- independent reviewer signs qualification dossier for exact digest/source;
- residual risks are explicitly accepted with owner/scope/compensating control/expiry (never hidden).

Until then, the harness remains open and the next step is Phase R0 execution and step-ledger recording.

---

## 10. Step ledger pointer

See companion ledger: `docs/refactor/P1/MNC-GRADE-REFRACTOR-STEP-LEDGER.md` — records each executed/verified step with source-bound evidence, status vocabulary usage, and open blockers.

---

## 11. Phase implementation plans index (all phases R0-R8)

| Phase | Implementation plan | Status |
|---|---|---|
| R0 | [`R0/BASELINE-TRUTH-REPORT.md`](R0/BASELINE-TRUTH-REPORT.md) | COMPLETED (execution portion) |
| R1 | [`R1/IMPLEMENTATION-PLAN.md`](R1/IMPLEMENTATION-PLAN.md) | PLANNED |
| R2 | [`R2/IMPLEMENTATION-PLAN.md`](R2/IMPLEMENTATION-PLAN.md) | PLANNED |
| R3 | [`R3/IMPLEMENTATION-PLAN.md`](R3/IMPLEMENTATION-PLAN.md) | PLANNED |
| R4 | [`R4/IMPLEMENTATION-PLAN.md`](R4/IMPLEMENTATION-PLAN.md) | PLANNED |
| R5 | [`R5/IMPLEMENTATION-PLAN.md`](R5/IMPLEMENTATION-PLAN.md) | PLANNED |
| R6 | [`R6/IMPLEMENTATION-PLAN.md`](R6/IMPLEMENTATION-PLAN.md) | PLANNED |
| R7 | [`R7/IMPLEMENTATION-PLAN.md`](R7/IMPLEMENTATION-PLAN.md) | PLANNED |
| R8 | [`R8/IMPLEMENTATION-PLAN.md`](R8/IMPLEMENTATION-PLAN.md) | PLANNED |

---

## 12. Deep implementation plans index (completion of deep layer)

Deep implementation plans live in `docs/refactor/P1/DEEP/` and complete the phase-plan layer:

| Phase | Deep plan | Deep status |
|---|---|---|
| R0 | — | execution complete |
| R1 | [`DEEP-R1-GOV.md`](DEEP-R1-GOV.md) | COMPLETED (deep layer authored) |
| R2 | [`DEEP-R2-KERNEL.md`](DEEP-R2-KERNEL.md) | COMPLETED (deep layer authored) |
| R3 | [`DEEP-R3-COMPOSITION.md`](DEEP-R3-COMPOSITION.md) | COMPLETED (deep layer authored) |
| R4 | [`DEEP-R4-FACADE.md`](DEEP-R4-FACADE.md) | COMPLETED (deep layer authored) |
| R5 | [`DEEP-R5-AUTH.md`](DEEP-R5-AUTH.md) | COMPLETED (deep layer authored) |
| R6 | [`DEEP-R6-DURABLE.md`](DEEP-R6-DURABLE.md) | COMPLETED (deep layer authored) |
| R7 | [`DEEP-R7-NR.md`](DEEP-R7-NR.md) | COMPLETED (deep layer authored) |
| R8 | [`DEEP-R8-QUAL.md`](DEEP-R8-QUAL.md) | COMPLETED (deep layer authored) |

Deep plans add the function-level implementation layer (file -> function -> contract -> test -> acceptance) on top of phase plans; execution may proceed phase by phase only after the phase deep plan exists and the deep audit shows no MISSING items.

---

## 13. Audit and delta closure index

| Artefact | Purpose | Status |
|---|---|---|
| [`AUDIT-PLANS-VS-SOURCE-AND-ARTIFACTS.md`](AUDIT-PLANS-VS-SOURCE-AND-ARTIFACTS.md) | Plans audited against RFC Index, V6, V9, V8 and the real workspace tree | EXECUTED - 13 deltas recorded |
| [`DELTA-CLOSURE-PLAN.md`](DELTA-CLOSURE-PLAN.md) | Every audit delta converted to phase task + deep task + tests + acceptance + gate | CLOSED-BY-PLAN (13/13) |
| [`DEEP-COVERAGE-MATRIX.md`](DEEP-COVERAGE-MATRIX.md) | Requirement -> phase -> deep -> gate coverage | W7 now owned by R7-S7.0 / D7.0.1 |
| [`DEEP-INDEX.md`](DEEP-INDEX.md) | Deep plan inventory + missing-items register | COMPLETED (deep layer authored) |
| [`CODE-ANCHORS-AND-CORRECTIONS.md`](CODE-ANCHORS-AND-CORRECTIONS.md) | Plans audited against actual source file:line anchors; 18 discrepancies recorded and patched | VERIFIED (read-only; execution NOT_RUN) |
| [`RF-TRACEABILITY-AND-WORK-PACKAGES.md`](RF-TRACEABILITY-AND-WORK-PACKAGES.md) | RF01-RF18 mapped to phases/tasks/gates; RF09/10 explicit and RF13/17/18 closed by new tasks | TRACEABILITY COMPLETE (execution NOT_RUN) |
| [`CAPABILITY-WORK-PACKAGES.md`](CAPABILITY-WORK-PACKAGES.md) | 76 workspace units mapped to layers/phases/status; CAP-01..08 gap tasks | INVENTORY COMPLETE (execution NOT_RUN) |
| [`R2/KERNEL-ALL-TO-ALL-MASTER-PLAN.md`](R2/KERNEL-ALL-TO-ALL-MASTER-PLAN.md) | 56 kernel files, item invariants, 13 consumers, K2-01..K2-42, extraction waves | PLAN COMPLETE (execution NOT_RUN) |
| [`PLATFORM-ALL-TO-ALL-MASTER-PLAN.md`](PLATFORM-ALL-TO-ALL-MASTER-PLAN.md) | 58 platform crates, dependency graph, 8 inversions, status register, P2-01..P2-60 | PLAN COMPLETE (execution NOT_RUN) |
| [`DEEP-PLATFORM-DATA.md`](DEEP-PLATFORM-DATA.md) | DP-DATA-S1..S6 (outbox/jobs/scheduler/storage/search/export/realtime/buffer/pipeline) | PLAN COMPLETE (execution NOT_RUN) |
| [`DEEP-PLATFORM-RUNTIME.md`](DEEP-PLATFORM-RUNTIME.md) | DPR-D3-S1..S8 (composition/host/engine/http/sdk/runtime-control/WASM/ops) | PLAN COMPLETE (execution NOT_RUN) |
| [`CRATES-APPLICATION-ALL-TO-ALL-MASTER-PLAN.md`](CRATES-APPLICATION-ALL-TO-ALL-MASTER-PLAN.md) | 36 application source files, 63 tests, two-lifecycle convergence, AA-01..AA-20 | PLAN COMPLETE (execution NOT_RUN) |
| [`DEEP-CRATES-APPLICATION.md`](DEEP-CRATES-APPLICATION.md) | AA-01-01..AA-09-01 (builder/engine/lifecycle/module/plan/outbox/SDK/host) | PLAN COMPLETE (execution NOT_RUN) |
| [`NO-REBUILD-ALL-TO-ALL-MASTER-PLAN.md`](NO-REBUILD-ALL-TO-ALL-MASTER-PLAN.md) | NR-BUILD..NR-ROLLBACK all-to-all (release/build/serving/registry/activation/integrity/deployment/evidence) | PLAN COMPLETE (execution NOT_RUN) |
| [`DEEP-NO-REBUILD.md`](DEEP-NO-REBUILD.md) | DN7-S1..DN7-S6 (artifact/signing, delta, serving, activation/fleet/rollback, evidence, host/CLI) | PLAN COMPLETE (execution NOT_RUN) |

Rule: a phase gate cannot be claimed while any delta mapped to that phase remains OPEN at execution level; plan-level closure (this index) is not execution evidence.

### Additional all-to-all layers (deep-elaborated)

| Artefact | Purpose | Status |
|---|---|---|
| [`RUNTIME-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`](RUNTIME-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md) | Runtime architecture all-to-all (serving/lifecycle/composition/data-plane/control/WASM; RT-01..RT-20) | PLAN COMPLETE (execution NOT_RUN) |
| [`DEEP-RUNTIME-ARCHITECTURE.md`](DEEP-RUNTIME-ARCHITECTURE.md) | DRT-S1..DRT-S10 | PLAN COMPLETE (execution NOT_RUN) |
| [`TENANCY-ALL-TO-ALL-MASTER-PLAN.md`](TENANCY-ALL-TO-ALL-MASTER-PLAN.md) | Tenancy all-to-all (T-01..T-20) | PLAN COMPLETE (execution NOT_RUN) |
| [`DEEP-TENANCY.md`](DEEP-TENANCY.md) | DT-S1..DT-S10 | PLAN COMPLETE (execution NOT_RUN) |
| [`DATA-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`](DATA-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md) | Data architecture all-to-all (DA-01..DA-22) | PLAN COMPLETE (execution NOT_RUN) |
| [`DEEP-DATA-ARCHITECTURE.md`](DEEP-DATA-ARCHITECTURE.md) | DD-S1..DD-S12 | PLAN COMPLETE (execution NOT_RUN) |
| [`CONTROL-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`](CONTROL-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md) | Control architecture all-to-all (C-01..C-22) | PLAN COMPLETE (execution NOT_RUN) |
| [`DEEP-CONTROL-ARCHITECTURE.md`](DEEP-CONTROL-ARCHITECTURE.md) | DC-S1..DC-S12 | PLAN COMPLETE (execution NOT_RUN) |
| [`GOVERNANCE-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`](GOVERNANCE-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md) | Governance architecture all-to-all (GV-01..GV-22) | PLAN COMPLETE (execution NOT_RUN) |
| [`DEEP-GOVERNANCE-ARCHITECTURE.md`](DEEP-GOVERNANCE-ARCHITECTURE.md) | DG-S1..DG-S12 | PLAN COMPLETE (execution NOT_RUN) |

---

**End of harness document v1.0**
