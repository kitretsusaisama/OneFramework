# EGHIL — VERIFIED CODE ANCHORS AND PLAN CORRECTIONS

**Document class:** Code-verified anchor register + plan correction record
**Date:** 2026-12-02
**Status:** VERIFIED (file:line checked against working tree at HEAD 7bf91e31)
**Base:** `C:\Users\Victo\Downloads\EGHIL_RF08_RF18_Updated_Source\eghil_kf23_work`
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Deep index:** [`DEEP-INDEX.md`](DEEP-INDEX.md)
**Delta closure:** [`DELTA-CLOSURE-PLAN.md`](DELTA-CLOSURE-PLAN.md)

---

## 0. Why this document exists

The phase and deep plans were authored from the controlling artifacts (RFC Index, V6, V9, V8). This document audits those plans against the **actual source tree** and records every place where the plan text does not match the code. It supplies the concrete anchor (file:line, type, function) that each plan task must edit.

No source file was modified. Every anchor below was read from the working tree.

---

## 1. Verified anchors by phase

### R2 — Kernel (`crates/kernel`)

| Anchor | Location | Fact |
|---|---|---|
| Crate root | `crates\kernel\src\lib.rs:10-23` modules, `:26-64` re-exports | 14 modules |
| Crate attributes | none | **No crate attribute**, but `[workspace.lints.rust] unsafe_code = "forbid"` is inherited via `[lints] workspace = true` (`Cargo.toml:155-162`, `crates\kernel\Cargo.toml:30-31`); zero unsafe sites; crate attribute is defence-in-depth |
| Dependencies | `crates\kernel\Cargo.toml:19-25` | serde, serde_json, thiserror, time, uuid, sha2 (all workspace); no tokio/sqlx/axum |
| `alloc` feature | `Cargo.toml:15-17` | declared but never referenced (dead feature) |
| PrincipalId | `src\identity\principal.rs:10` `pub struct PrincipalId(pub Uuid)`, `new` 13, `from_uuid` 17, `from_bytes` 31, `Default` 52 | Deserialize + Default on an authority ID |
| TenantId | `src\identity\tenant_id.rs:10,56` | Deserialize + Default |
| Organization/Project/App/Env IDs | `src\identity\organization_id.rs:15-205` | Deserialize + Default; `root()` nil anchor |
| AuthorizationRevision | `src\version\revision.rs:36` | Deserialize transparent u64; `next()` unchecked |
| AppError | `src\error\context.rs:29-36` | `details: Option<serde_json::Value>`; manual Serialize/Deserialize 221/230 |
| SystemClock | `src\clock\monotonic.rs:31-40` | wall-clock IO (`OffsetDateTime::now_utc`, `Instant::now`) inside kernel |
| Lifecycle | `src\lifecycle\state.rs:7 Phase, 28 LifecycleState, 77 AppState`; `transition.rs:69 validate_app_transition` | two state machines in kernel |
| ResourceBudget | `src\limits\budget.rs:10,29` | `check_usage` policy in kernel |
| ContentDigest | `src\digest\content.rs:8,12` | SHA-256 |
| ManifestValidator | `src\extension\manifest.rs:65,68` | extension policy validation in kernel |
| DelegationGrant | `src\agent\delegation.rs:67-83` all fields pub; `root` 91; `create_child_grant` 119; `validate_at` 222 | Deserialize + public fields + wall clock at 133/243/255 |
| Unsafe inventory | `xtask\src\unsafe_inventory.rs` | tool exists; not wired as a kernel attribute |

### R3 — Composition / lifecycle / operation context

| Anchor | Location | Fact |
|---|---|---|
| Facade builder | `framework\eghil\src\builder.rs:16 Eghil`, `:119 prepare`, `:192 run`, `:208 PreparedEghilApplication`, `:275 serve` | one facade entry |
| Host composition root | `platform\eghil-application-host\src\lib.rs:108 builder`, `:161-185 boot` | boot inserts `"application.plan"` 173, providers 175-177, `lifecycle.boot()` 178 |
| Legacy IoC root | `crates\application\src\app.rs:14 ApplicationBuilder`, `:64 build`, `:144 ApplicationInstance`, `:195 drain` | second composition path |
| Duplicate provider registries | `crates\application\src\provider.rs:13 ServiceProvider`, `:43 ProviderRegistry`, `:66 resolve_order` | not the same registry as `eghil_lifecycle::Provider` |
| Kernel app lifecycle | `crates\kernel\src\lifecycle\state.rs:77 AppState`; `transition.rs:69` | canonical host lifecycle candidate |
| Duplicate app lifecycle | `crates\application\src\lifecycle\state_machine.rs:16 ApplicationState`, `:79 validate_transition`, `:131 ApplicationLifecycle` | second lifecycle |
| Lifecycle engine | `crates\application\src\lifecycle\engine.rs:42 WorkPermit`, `:53 LifecycleEngine`, `:304 start`, `:365 shutdown` | consumes kernel `AppState` |
| **No OpCtx** | no symbol | three context types instead: `serving\context.rs:26 ServingContext`, `request\request_context.rs:11 RequestContext`, `engine\execution_context.rs:10 RuntimeInvocationContext` (alias `engine\mod.rs:12`) |
| **No ArcSwap** | no `arc-swap` dep | `generation\pinning.rs:12-16` `EpochRegistry { current_epoch: AtomicU64, active_set: RwLock<Arc<ActivationSet>> }`; `:81 acquire_lease`, `:115 swap`, `:125 compare_and_swap_epoch` |
| Serving publication | `crates\runtime\src\serving\mod.rs:266 ServingPlane`, `:332 register`, `:377 publish`, `:491 prune_drained`, `:531 handle`; `serving\port.rs:26` sealed `ServingActivation`, `:89 claim_activation_authority` | publication + drain exist |
| Generation registry | `generation\generation_registry.rs:33`, `:62 acquire_lease`, `:87 promote`, `:172 prune_drained_ids`, `:192 retire_specific` | — |
| Generation coordinator | `generation\lifecycle.rs:157 AuthoritativeCommitPoint`, `:169 ProcessLocalGenerationCoordinator`, `:222 stage_candidate`, `:254 commit_activation`, `:379 rollback_to` | — |

### R4 — Facade / DX / CLI

| Anchor | Location | Fact |
|---|---|---|
| Facade re-exports | `framework\eghil\src\lib.rs:29-68` | 32 eghil crates re-exported |
| Third-party pass-through | `lib.rs:76-82` | axum, serde, serde_json, time, tokio, tower, uuid |
| Prelude | `lib.rs:122-135` | — |
| Facade features | `framework\eghil\Cargo.toml:18-21` | only `default = []`, `realtime`, `experimental-ai` — **none of minimal/web/data-postgres/data-mysql/enterprise/wasm/agents exist** |
| CLI #1 | `tooling\eghil-cli\src\main.rs` (236 L) string dispatch `match args.first()` at `:23-211`; `src\lib.rs:29 CLI_OUTPUT_SCHEMA`, `:54 CliDiagnostic`, exit 221/229 | no clap; `--json` documented but not parsed; many handlers return static demo JSON (`lib.rs:478-832`) |
| CLI #2 | `tooling\eghil-console\src\main.rs` (12,426 L), `Cli :31`, `Cmd :39` (~90 variants) | second, overlapping CLI |
| Templates | `tooling\eghil-templates\src\lib.rs:26 TemplateFile`, `:32 STARTER_TEMPLATE`, `:77 PROJECT_TEMPLATE` | — |
| Module marker | `tooling\eghil-module-marker\src\lib.rs:34 MARKER`, `:49 MANIFEST_JSON`, `:109 eghil_manifest`, `:120 eghil_alloc`, `:175 eghil_call` | WASM guest ABI v1 |
| Analyzer | `automation\eghil-analyzer\src\lib.rs:709 analyze_workspace`, `:501 Violation`, `:123 Class` (23 classes), `:31 CratePolicy`; `name_inventory.rs:255 run_name_inventory`; `devloop.rs:108 classify` | rules exist; dependency policy `POLICY_FILE` 50 |
| Codegen | `automation\eghil-codegen\src\lib.rs:28 ModuleSpec`, `:71 module_files`, `:294 write_module`, `:324 add_workspace_member`; `generators.rs:7 GENERATOR_KINDS` (27 kinds), `:78 generate` | deterministic generation not yet proven |
| Testkit | `crates\testkit\src\lib.rs` exports; `fixtures\app_fixture.rs:90 AppTestHarness`; `clock\deterministic_clock.rs:20 DeterministicClock` | — |
| xtask | `xtask\src\main.rs:158-244` dispatch; `db_gates.rs`, `dist.rs`, `sbom.rs`, `provenance.rs`, `unsafe_inventory.rs`, `evidence.rs`, `exceptions.rs` | 40 files |

### R5 — Identity / authorization / tenancy

| Anchor | Location | Fact |
|---|---|---|
| **VerifiedPrincipal** | `crates\runtime\src\serving\mod.rs:45-49` | `pub struct VerifiedPrincipal { pub tenant_id, pub principal_id, pub capabilities: BTreeSet<String> }`; derives `Debug, Clone` only; `new` 52, `with_capability` 60, `has` 65; **public fields => forgeable by struct literal** (tests: `runtime\tests\serving_deadline_cancellation_tests.rs:45`, `live_serving_cutover_tests.rs:33`, `platform\eghil-runtime-control\tests\serving_bridge_live_tests.rs:56`) |
| Principal resolver | `crates\runtime\src\serving\http.rs:28-30` | returns `Option<VerifiedPrincipal>`; verification is by convention |
| Identity store | `platform\eghil-identity\src\lib.rs:55 Principal`, `:118 Credential`, `:149 hash_password`; `authorization.rs:91 EffectiveAuthorization`, `:259 AuthorizationGrantStore`, `:308 InMemoryAuthorizationGrantStore` | DB-backed grants exist |
| **No Cedar / no Biscuit** | absent from Cargo.toml/Cargo.lock | authorization is hand-rolled: `platform\eghil-policies\src\lib.rs:116 PolicyEngine`, `:233 decide`, `:366 PolicyAuthz`, `:371 authorize`, `:422 PlatformPolicyAuthz`, `:427 authorize`; snapshot staleness `:113 MAX_SNAPSHOT_AGE_SECS` |
| Tenancy service | `platform\eghil-tenancy\src\lib.rs:260 TenantService`, `:272 authorize_execution`, `:302 authorize`, `:410 TenantScope` | `TenantScope` is a service container, not a transaction |
| **No TenantTx** | absent | DB paths: `crates\adapters\src\database\postgres\mod.rs:424 TenantGuardedPool`, `:461 with_verified_tenant`, `:488 with_tenant` (DB-login binding check 507-520, `set_config` 530, GUC re-check 539, `DISCARD ALL` 554); `postgres\tx.rs:57 PgUnit`, `:89 PostgresBackend`, `:110 run`, `:168 set_config`, `:188-220` idempotency claim; `postgres\txport.rs:49 PgTxHandle` |
| MySQL | `crates\adapters\src\database\mysql\tenant_pool.rs:301 pool_for_execution` | per-tenant DB, no GUC/RLS |
| DB roles | `database\roles.sql:24 eghil_owner`, `:34 eghil_platform`, `:47 eghil_trust_verifier`, `:58 eghil_key_agent`, `:72 eghil_tenant`, `:82 eghil_report` | **names are `eghil_*`, not `eghil_*`** |
| Tenant function | `database\migrations\20260819000001_foundation.sql:181` `current_setting('eghil.tenant_id', true)::uuid`; session binding `20261122000005_kf10_tenant_authority_isolation.sql:50 eghil_session_tenant()` | **`eghil_current_tenant` concept, not `eghil.current_tenant()`** |
| RLS | `database\rls\01_tenanted_direct.sql`, `02_tenanted_membership.sql`, `03_platform_only.sql`; deny-unset `20261024000002_rls_deny_unset_tenant.sql`; gate `xtask\src\db_gates.rs:29,914` | — |

### R6 — Durable execution

| Anchor | Location | Fact |
|---|---|---|
| Outbox port | `crates\platform-services\src\events\outbox.rs:53 OutboxRecord`, `:133 OutboxStorage`, `:155 claim_batch`, `:224 renew_lease_fenced`, `:238 mark_published_fenced` | fenced lease exists |
| Outbox relay | `platform-services\src\events\worker.rs:51 RelayWorker`, `:95 pump_once` (recover 97, claim 107), `:212 process_record` | — |
| Inbox | `platform-services\src\events\inbox.rs:62 DurableConsumerInbox`, `:78 execute_verified`; SQL `adapters\...\inbox_storage.rs:33 execute_once`, `:161 execute_once_ordered` | dedupe exists |
| Outbox SQL | `adapters\...\postgres\outbox_storage.rs:490 claim_batch`, `:789 renew_lease_fenced`, `:834 mark_published_fenced`, `:959 recover_expired_leases` | — |
| Jobs | `platform\eghil-jobs\src\lib.rs:100 DurableJob` (`claim_generation` 114, `lease_expires_at` 133), `:622 JobStore` (`claim` 626, `complete_claim` 685), `:725 TenantJobStore`; `claim_broker.rs:309 LeaseExecutionFence`, `:440 JobClaimBroker` (`claim_and_attest` 474) | — |
| Job SQL | `adapters\...\postgres\jobstore.rs:132 claim`, `:186 FOR UPDATE SKIP LOCKED`, `:174 claim_generation+1`, `:285 complete_claim` | — |
| Scheduler | `platform\eghil-scheduler\src\durable.rs:92 DurableScheduleStore`, `:94 claim_due`; SQL `scheduler_store.rs:159 claim_due`, fence 245-268 | — |
| Tables | `platform_outbox` `20261121000001:3`; `platform_inbox` `20261121000002:3`; cursors `20261124000001:4`; idempotency `foundation.sql:145` + `20261123000001:3-32`; `jobs_queue` `20260820000002:8` + claim gen `20261120000001:3`; scheduler `20261124000003:2,23` | — |
| **`external_call` ledger** | **absent** | design-only in `02dec2026\Tab 1.md:575`; no migration/type |

### R7 — No-rebuild / CAS / WASM

| Anchor | Location | Fact |
|---|---|---|
| FencingToken | `crates\control\src\fencing\fencing_token.rs:4`, `new` 9, `next` 13, `is_newer_than` 19; `stale_writer_guard.rs:14 StaleWriterGuard`, `:29 validate_and_advance` | fence primitive exists |
| Activation protocol | `crates\control\src\activation\activation_protocol.rs:5 ActivationPhase`, `:27 ActivationProtocol` (`prepare` 30, `commit` 39, `abort` 48) | — |
| Cutover | `control\activation\cutover_coordinator.rs:24 CutoverCoordinator`, `:41 begin_cutover`, `:61 drain_tick`, `:85 finalize`; `CutoverState` :5 | — |
| Durable recovery | `control\activation\durable_recovery.rs:37 DurableActivationJournal`, `:65 stage_candidate`, `:92 commit_activation`, `:150 recover_from_crash`, `:180 active_generation()` | — |
| Fleet generation | `control\fleet\fleet_generation.rs:36 EnvironmentGenerationState`, `:50 FleetGenerationCoordinator`, `:90 propose_candidate`, `:118 promote_active` | — |
| **`active_head`** | **absent** | nearest: `CutoverCoordinator.active_generation` :25, `EnvironmentGenerationState.active_generation` :39, `Environment.active_generation` `application_registry\aggregate.rs:25` |
| WASM | `crates\runtime\src\wasm\*` (`WasmEngine` 8, `WasmSandbox` 43, `ExtensionGovernanceEngine` 110, `HostCallMediator` 11, `HostApi` 7) | — |

### R8 — Build / release / evidence / distribution

| Anchor | Location | Fact |
|---|---|---|
| Release signing | `crates\release\src\manifest\release_manifest.rs:38 ReleaseManifest`, `:131 signing_bytes`, `:171 validate`; `signing\signature_verifier.rs:7 SignatureVerifier`, `:10 verify_signature`; `trust_root.rs:189 TrustRoot`, `:458 ArtifactProvenanceVerifier`, `:604 verify_release_quorum` | — |
| `ring` | `crates\release\Cargo.toml:28` declared; used `trust_root.rs:11`, `signing\signature_verifier.rs:3` | contradicts "unused direct dep" P0 test -> investigate feature gating |
| SBOM/provenance | `release\src\sbom.rs:264 verify_sbom_and_scan`; `provenance\attestation.rs:4`; `provenance\slsa_predicate.rs` | — |
| Build planner | `crates\build\src\planner.rs:12 SemanticChangeClass`, `:21 SemanticChangeClassifier`, `:148 is_zero_rebuild`, `:204 DeltaEngine::plan`; `trace.rs:23 ZeroBuildTraceReport` | — |
| **evidence/** | absent at root | lives in `conformance\evidence\` (101 files); `xtask\src\evidence.rs` exists |
| **distribution/** | absent at root | material in `install\`, `xtask\src\dist.rs`, `specs\release\`, `conformance\deployment\` |
| Benchmarks | `benchmarks\baseline.json` | schema `eghil.bench/v1`, status `SEED_BASELINE`, all p50/p95 zeroed |
| specs | `specs\` 13 files (release schemas); dirs empty | `specs\ADR` **missing** but `tooling\eghil-cli\src\lib.rs:215 cmd_explain` reads it |
| tests/ | `tests\` 5 `.gitkeep` only | compatibility/end-to-end/failure-injection/integration/upgrade are empty scaffolds |
| Conformance | `conformance\` 218 files, 55 dirs, evidence 101 | `acceptance-matrix.csv`, `exceptions.toml`, `threat-control-test-map.csv` |

---

## 2. Discrepancy register (plan text vs. code)

| ID | Plan assumption | Code truth | Correction |
|---|---|---|---|
| DCODE-01 | Kernel relies on convention for unsafe | no crate attribute, **but** workspace lint `unsafe_code = "forbid"` is inherited; zero unsafe sites | Add `#![forbid(unsafe_code)]` in `crates\kernel\src\lib.rs` as defence-in-depth; keep `xtask unsafe-inventory` at 0; add CI assertion that the workspace lint root remains `forbid` |
| DCODE-02 | Kernel has no time/uuid/serde_json deps | serde_json at `error\context.rs:36`; uuid v7 minting in identity/domain/agent; time in `clock\monotonic.rs:35` | Classify each: keep `time`/`uuid` as L0 primitives with injected entropy/clock, or feature-gate; extract `serde_json::Value` details behind a feature (`error-details`) |
| DCODE-03 | Kernel clock is a pure contract | `SystemClock` reads wall clock | Move `SystemClock` to L1 (or `#[cfg(feature = "system-clock")]`); kernel exports `Clock` trait only |
| DCODE-04 | `VerifiedPrincipal` mint lives in `eghil-identity` | type is in `crates\runtime\src\serving\mod.rs:45`, pub fields, pub `new`, no mint guard | R5-S5.1 must target this exact type: move to `eghil-identity`, private fields, crate-private `mint`, add `VerifiedPrincipalRef`; update the 3 test/example literal sites |
| DCODE-05 | Authorization adopts Cedar behind `Authorizer` | no cedar/biscuit; hand-rolled `PolicyEngine::decide` (eghil-policies:116-233) | Plan must state "existing PolicyEngine is the authorizer of record; Cedar is an optional ADR with adapter trait"; tests target `decide`/`authorize` |
| DCODE-06 | Tenant transaction type `TenantTx` exists | none; `TenantGuardedPool` + `PgUnit` + `PgTxHandle`; `TenantScope` is a service container | Rename plan target to the real types; introduce `TenantTx` facade as new work; preserve DB-login binding check (mod.rs:507-520) and GUC re-check (:539) |
| DCODE-07 | Roles `eghil_owner`…, function `eghil.current_tenant()` | `eghil_owner`… (`roles.sql:24-82`); `current_setting('eghil.tenant_id')` (`foundation.sql:181`); `eghil_session_tenant()` | Replace all plan/test names with actual `eghil_*`; test files must query the real function |
| DCODE-08 | One `OpCtx` operation envelope | none; three contexts (`ServingContext`, `RequestContext`, `RuntimeInvocationContext`) | Add explicit consolidation design: canonical `OpCtx` with fields from all three, migration map per call site, deprecation shims |
| DCODE-09 | Serving uses `ArcSwap<Generation>` | `RwLock<Arc<ActivationSet>>` + `AtomicU64` (`EpochRegistry` pinning.rs:12-16) | Choose: (a) add `arc-swap` and migrate with loom proof, or (b) formalize the epoch-RwLock as the mechanism. Plan must not claim ArcSwap exists |
| DCODE-10 | Single lifecycle | 2 kernel state machines + `ApplicationState` + `GenerationState` + `CutoverState` | Add mapping table and deletion/relegation task for `ApplicationState`; canonical host lifecycle = kernel `AppState` |
| DCODE-11 | Facade feature groups `minimal/web/data-postgres/...` | only `default`, `realtime`, `experimental-ai` (`framework\eghil\Cargo.toml:18-21`) | R4-S4.1 is a **creation** task, not curation; add combination-isolation tests after features exist |
| DCODE-12 | One CLI | two CLIs (eghil-cli 236 L dispatch; eghil-console 12,426 L, ~90 variants); eghil-cli returns demo JSON for many commands (`lib.rs:478-832`) | Add consolidation decision task + "no demo JSON in shipped commands" acceptance; shared output schema `eghil.cli.output/v1` |
| DCODE-13 | Control exposes `active_head` | no symbol; four scattered `active_generation` fields | Define canonical `ActiveHead` (or formally adopt `CutoverCoordinator.active_generation`) and map A1-A7 to it |
| DCODE-14 | `external_call` ledger exists | absent from schema and code | R6-S6.1 includes a **new** migration + type + reconcile semantics; do not mark as existing |
| DCODE-15 | Root `evidence/` and `distribution/` | absent; evidence in `conformance\evidence` (101 files); distribution via `xtask dist/sbom/provenance` | DELTA-10/11 wording: evidence registry = index over `conformance\evidence` + `xtask evidence`; distribution = `xtask dist` output tree (new `distribution/` or `artifacts/`) |
| DCODE-16 | `release` retains an unused direct `ring` | ring is used (`trust_root.rs:11`, `signature_verifier.rs:3`) but P0 test fails | Investigate default-feature gating; either feature-gate `ring` in release, route via `eghil-integrity`, or the test expectation is stale. Do not delete blindly |
| DCODE-17 | Integration tests live in `tests/` | `tests/` is 5 empty `.gitkeep` dirs | Add population plan or retire dirs; conformance/crate-local tests are the real coverage |
| DCODE-18 | `specs/ADR` exists for `eghil explain` | `specs/ADR` absent; `cmd_explain` reads it (`lib.rs:215`) | Add ADR directory creation or fix the CLI path; include in spec registry task |

---

## 3. Phase mapping of corrections

| Phase | Corrections that must be applied before exit |
|---|---|
| R1 | DCODE-15/17/18 (evidence/specs/tests inventory) |
| R2 | DCODE-01, 02, 03, 10 (kernel attributes/deps/clock/lifecycle) |
| R3 | DCODE-08, 09, 10 (OpCtx, publication mechanism, lifecycle consolidation) |
| R4 | DCODE-11, 12, 17 (feature groups creation, CLI consolidation, tests dirs) |
| R5 | DCODE-04, 05, 06, 07 (principal sealing, authorizer reality, tenant tx, names) |
| R6 | DCODE-14, 15 (external_call new, evidence index) |
| R7 | DCODE-13 (active head canonicalization) |
| R8 | DCODE-15, 16, 18 (evidence/distribution/ring/specs) |

---

## 4. Anchor verification method

- Exploration performed read-only with `explore` subagents over the working tree.
- Every file:line above was returned by direct source inspection (grep/read), not inferred from the artifacts.
- Counts: 695 `.rs` under `crates/`, 320 under `platform/`, 2 under `framework/`, 76 under `automation`+`tooling`+`xtask`.
- This document does not claim any build/test result. Execution status remains `NOT_RUN` (see ledger).

---

**End of verified code anchors and plan corrections.**
