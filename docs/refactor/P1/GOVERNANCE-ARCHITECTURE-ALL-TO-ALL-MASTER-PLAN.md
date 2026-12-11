# EGHIL — GOVERNANCE ARCHITECTURE ALL-TO-ALL MASTER PLAN

**Document class:** Governance-architecture master plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE - execution `NOT_RUN`
**Scope:** Governance architecture - `crates/kernel` policy/authority; `eghil-core`(`eghil_foundation`); `eghil-policies`; `eghil-identity`; `eghil-context`; `eghil-scopes`; `eghil-ownership`; `eghil-contracts`; `eghil-contract`; `eghil-audit`; `eghil-integrity`; `eghil-elevation`; `eghil-feature-flags`; `eghil-validation`; `crates/platform-services` (governance/authorization/compliance/tenancy/approval); `crates/release`; `automation/eghil-analyzer`; constitution v1/v2 + KF01; ADR; KF-* conformance; `specs`; RFC refs.
**Phase:** R1 (G1) + R5 + R8; `DEEP-R1-GOV.md`, `DEEP-R5-AUTH.md`, `TENANCY-ALL-TO-ALL-MASTER-PLAN.md`.
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)

---

## 1. Verified truth snapshot

| Fact | Value |
|---|---|
| Kernel | `kernel`, no async/IO/DB; `PrincipalId.system/anonymous`,`TenantId.system`,`OrganizationId.root`,`GenerationId`; `TenantRevision`/`AuthorizationRevision`/`FeatureRevision`; `SecurityPlane::{Edge,Platform,Tenant}`; `DelegationGrant` attenuating; `kernel::extension`; `ResourceLedger`; `AppError` |
| eghil-core | `eghil_foundation` (rename); revision! `Platform/Tenant/Authorization/Module/Feature/Schema/DeltaSequence`; `STALE_REVISION`; NOT `kernel` |
| `eghil-policies` | pkg `eghil-policies` lib `eghil_policy`; **ALLOW conjunction** `IdentityValid∧MembershipActive∧CapabilityGranted∧ScopeContainsResource∧OwnershipCompatible∧PolicyAllows∧ModuleEnabled∧ResourceStateAllows∧RevisionCurrent`; `decide` ordered; `snapshot_is_current` (revision + 300s age + 30s skew + `valid_until`); `CondOp` Eq/In/Lte/Gte OR-of-AND; `credential_abilities` ceiling; `PolicyAuthz`; `PlatformPolicyAuthz`; `AuthorizationSnapshotHydrator`; `AuthorizationRevisionReader`; `MAX_SNAPSHOT_AGE=300`,`MAX_FUTURE_SKEW=30`; `policy.*` codes; `AUTH_STALE_REVISION` |
| Authority | `eghil-identity` `Principal!=Actor!=Membership!=Credential!=Session`; `MembershipStore::active_for` MNC-001; `AuthorizationGrantStore`; `EffectiveAuthorization`; `credential_abilities`; `SecurityPlane`; `ensure_verified_host`; KF10; `DelegationAuthorityService` (`issue_root`/`delegate`/`revoke` pub(crate)+unused); no header authority |
| Scope/ownership | `eghil-scopes`,`ScopeSnapshot`, canonical path, no `.`/`..`,`|`,≤; `eghil-ownership::OwnershipGraph`,`OwnershipRef`,`OwnershipSnapshot`,`compatible_with`, scope-vs-ownership; `ResourceLedger` `OwnerKind`,`LeakReport`,A-01 |
| Contracts | `eghil-contracts` `Command/Query/DomainEvent/Job`,`Authz*`,`AuthorizationPort`,`IdempotencyGate`, KF17/18/19/20/21/22/23, `PolicyVersion`, `api-registry` (stability,`AdaptationRule`,`GATE_DIMENSIONS`, codemod, generated facade, `cargo-semver-checks`); `eghil-contract` ADR-0020 `SeamResult`,`""`,`ModelStore`,`TokenStore`,`PHI`,`Secret`,`KSN_INTERNAL`; `PolicyVersion` |
| Audit | `eghil-audit` model `RetentionPolicy`,`VerificationReport`,`DivergenceReason`; `eghil-integrity` sha256 chain `audit_hash`,`canonical_*`,`chain_id_for`,`verify_chain`,`hmac`,`SignatureEnvelope`,`TrustRoot`,`GENESIS_HASH`,`eghil_platform`, NOT wasm32; `AuditChainLedger` `AuditRecord`,`GENESIS`,`verify_chain_integrity`,`record_read_access_fail_closed`; `DataGovernanceEngine`,`DataLineage`,`Deletion`,`Retention`,`GDPR/DPDP`,`MNC-021/22/23`; `eghil observe audit verify` |
| Approval/dual control | `governance::DualControlEngine` `CommandProposal`,`ApprovalSignature`,`ProposalState`,`PROPOSAL-001/2/3`,`GOV_*`,`hash_payload`,`required_approvals`,`TTL≤24h`, self-approval; **`_executor_id`,`_rejector_id` unused; tenant not verified; `signature_token` opaque; in-memory; `Draft`**; `compliance::PolicyException` dual-control; `RolloutStatus` `RUN-006`; `DeploymentApproval`; `ChannelGovernance` quorum crypto; `eghil-deployment`; `Elevation`; `workflows::approval_ops` `WorkflowApprovalService` `PolicyVersion`,KF06,`AuthenticatedWorkflowActor`,`WorkflowApprovalAuthorizer`,`GateExpired`,`ConcurrentUpdate`,KF04,DB-clock, `ApprovalOperationsStore`; `eghil-runtime-control::Unapproved`; `release` quorum |
| Elevation | `eghil-elevation` `ElevationLease`,`MAX_LEASE_MINUTES=240`, independent approver, read_only, no tenant-wide write, scope canonical, `DurableElevationRepository`, `Grant/RevokeElevationCommand`, `validate_elevation_operation`, `ElevationStore`, in-memory!; `TenantElevationAdministrationService` `support.elevation.*`, `eghil_platform`,KF05; `ActorMode::Support`; `eghil-policies` PlatformPolicyAuthz `attributes.target_tenant`; `eghil_platform` |
| Feature flags | `eghil-feature-flags` `RolloutStage`,`FlagRule`,`FlagDefinition`,`FlagState`,`FlagInput`,`rollout_bucket`,`FeatureRevision`,`FlagStore`,`FileFlagStore`,`platform_registry`,`module_enabled`,`FeatureSnapshot`,`eghil-policies` `module_revision`/`feature_revision`; **`module_enabled` default true!**; `app.jwt`,`app.sessions`,`app.realtime`,`app.metrics`,`app.dashboard` |
| Validation | `eghil-validation` boundary collect-all, `Rule`,`RULE_NAMES=86`,`PasswordPolicy`,`current_password`,`DbProbe`,`CustomRule`,`GRAPH-*`,`ValidationLimits`,`ValidationReport`,`eghil-contracts`, no `regex:`, domain invariants in domain |
| platform-services | `PolicyEvaluator`,`DecisionCache`,`check_tenant_permission` AUTHZ-001,`PolicyEvaluationPlan` KDEF D1 bytecode `PolicyOpCode`,`PolicyDecision`,`PolicyFault`,`max_fuel`,`max_staleness`,`eghil-policy` doc drift; `tenancy`,`elevation`,`kill_switch`,`compliance`,`dual_control`,`audit_chain`,`data_governance`,`identity`,`workflows::approval_ops`,`CapacityAdmissionController`,`PolicyException`,`GDPR`,`membership`,`kill switch`; `PolicyEvaluator` cache not revision-pinned |
| Release trust | `crates/release` pkg `release` KF15: `ReleaseManifest` V1/2/3,`ArtifactDescriptor`,`EvidenceReference`,`Signing`,`SignatureEnvelope`,`SignatureVerifier`,`KeyProvider`,`TrustRoot`,`PinnedKey`,`KeyStatus`,`KeyRevocationList`,`SignedKeyRevocationList`,`apply_signed_crl`,`rotate_key`,`revoke_key`,`ArtifactProvenanceVerifier`,`verify_release_quorum[_for_roles]`,`InToto`,`Slsa`,`AttestationVerifier`,`SbomPolicy`,`UnknownLicensePolicy`,`VulnerabilityException`,`verify_sbom_and_scan`,`SignedVulnerabilityScanReport`,`CompatibilityEngine`,`expand-contract`,`VersionMatrix`,`SecurityAdvisoryBlock`,`specs/release/*.schema.json`, **KF15 NOT accepted**; `eghil_system` |
| Constitution/ADR | v2 `EGHIL-ARCH-CONSTITUTION-2` **DRAFT_NOT_RATIFIED**, invariants **A-01..A-10**, hierarchy, dispositions, A-07 public API, A-08 executable, A-09 evidence, A-10 claims; `package-ownership.csv` **79/79 UNASSIGNED,NOT_APPROVED,NOT_ASSESSED,REVIEW_REQUIRED,PENDING_KF01_REVIEW,MISSING(crates/build stale)**; `finding-disposition.csv`; `transitional-edge-register.csv` 16 unapproved; v1; `docs/refactor/P0/RF02/ADRs` PROPOSED NOT RATIFIED; constitution `ADRs` KF01-0001..0004 DRAFT; **`specs/ADR` ABSENT** though referenced; `claims.toml` C24; `deps-policy.toml`,`deny.toml`,`deps-duplicates`,`packages.toml`,`Cargo.lock` |
| eghil-analyzer | pkg `eghil-analyzer` lib `eghil_analyzer` `eghil-analyzer`; `Class`24, `Violation` codes, `allowed_deps`, `EXTERNAL_CAP=27`, `[policy] external_cap=27`, declaration-first class ADR-0024, `fail=refusal`, `POLICY_FILE`; `ACT-AUTHORITY` ADR-0047 (`SnapshotCell::publish`, no dup types/counters); `name_inventory`,`devloop`,`analyze_workspace`,`class_inventory`,`eghil check`,`cargo xtask`, CI; `G07/ARCH-002`,`G-10`,`C16/C22`,`ARCH-001/2` |
| KF-* | conformance `kfXX/acceptance-contract.json`,`evidence`; KF00-KF23 `scripts/kf*_guard`,`kf*_qualification`, `cargo fmt/test/clippy/deny/metadata`, `eghil-analyzer`, `claims.toml`; **KF statuses NOT ACCEPTED / NOT RUN / BLOCKED / source candidates**; `kf-*` no package; `eghil_*`; `KF23` `scripts/kf23_*`; `eghil-analyzer` act-authority |
| RFC Index | external `RFC Index.md`, V6, V9/Tab1, V8; precedence ratified>V8 addendum>V9>V6; RF01-RF18; `docs/refactor`; `CLOSED-BY-PLAN`≠execution; no invented evidence; `NOT_RUN`/`BLOCKED`/`FAILED`/`SOURCE_PRESENT`/`STATIC_PASS` |

## 2. Disposition

| Area | Decision | Tasks |
|---|---|---|
| Authority | sealed ctx; verified host; `SecurityPlane`; no request-metadata authority; `PolicyVersion`-pinned | GV-01..GV-03 |
| Policy | `eghil-policies` canonical; fix 2 failing tests + `policy.stale-revision` vs `AUTH_STALE_REVISION`; `stale_snapshot_error` test-only | GV-04..GV-05 |
| Revision | `*Revision` `is_stale` everywhere; `AuthorizationRevisionReader`; `observe/refresh`; not TTL; `AUTH_STALE_REVISION` | GV-06 |
| Membership/grants | `MembershipStore::active_for`; `AuthorizationGrantStore`; `EffectiveAuthorization`; no synthesized membership; `credential_abilities` | GV-07 |
| Scope/ownership | `ScopeSnapshot`,`OwnershipGraph`,`compatible_with`,`ResourceLedger`,`tenant-qualified`, no escalation | GV-08 |
| Ownership (package) | assign owners; `package-ownership.csv`; `finding-disposition`; canonicality; transitional expiry; `CLOSED-BY-PLAN`≠execution | GV-09 |
| A-01..A-10 | `eghil-analyzer` enforce; A-07; A-08; `ACT-AUTHORITY`; dep matrix; `EXTERNAL_CAP` | GV-10..GV-11 |
| Contracts/API | `eghil-contracts`,`eghil-contract`,`api-registry`,`PolicyVersion`,`GATE_DIMENSIONS`,`surface`, `KSN_*`, `SeamResult`,`PHI`,`Secret` | GV-12 |
| `eghil-validation` | boundary collect-all; `RULE_NAMES`; `PasswordPolicy`; `DbProbe`; `GRAPH-*`; `ValidationLimits` | GV-13 |
| Audit | hash-chain + hmac + ed25519 `eghil-integrity`; `AuditChainLedger`; `MNC-021/22/23`; `eghil-audit` model; `eghil_platform`; not on wasm32; `C24` | GV-14 |
| Approval/dual control | `DualControlEngine` real verified tenant + crypto + durable; `PolicyException`; `PolicyVersion`-pinned `WorkflowApprovalService` KF06; `ChannelGovernance`; `DeploymentApproval`; `Elevation`; `release` quorum | GV-15..GV-16 |
| Elevation | `eghil-elevation` durable + not in-memory + `eghil_platform` + `TenantElevationAdministrationService` + `ActorMode::Support` + KF05 | GV-17 |
| Feature flags | `module_enabled` NOT default true; `FeatureRevision`; audit/approval; revision; `platform_registry` | GV-18 |
| Delegation | `kernel::DelegationGrant` + `DelegationAuthorityService` not pub(crate)+unused; `PolicyVersion`; `ActorMode` | GV-19 |
| Release trust | KF15 accepted; `TrustRoot`,`CRL`,`SBOM`,`SLSA`,`exceptions`,`compatibility`,`quorum`,`eghil_system`; `specs/release` | GV-20 |
| KF01 + `specs/ADR` | `specs/ADR` populate; `package-ownership` 79 approved; constitution ratified; KF source accepted; `Cargo.lock`; `eghil-analyzer` | GV-21 |
| Claims/evidence | `claims.toml`,`api-registry`,`claims`,`evidence`, NOT_RUN, no invented pass, `CLOSED-BY-PLAN`≠execution; `BACKLOG` | GV-22 |

## 3. Task register (GV-01..GV-22)

| ID | Task | Acceptance | Gate |
|---|---|---|---|
| GV-01 | Sealed verified context + `ensure_verified_host` everywhere | no `GuestSnapshot`/`BuilderIssued` authority | G1/G4 |
| GV-02 | `SecurityPlane` enforcement | Edge/Platform/Tenant | G1/G4 |
| GV-03 | No request-metadata authority | `tenant_resolver`,`membership`,`eghil_session_tenant` | G1/G4 |
| GV-04 | `eghil-policies` canonical + fix failing tests | `policy.stale-revision`,`stale_snapshot_error`,`AUTH_STALE_REVISION`,`PolicyAuthz`,`PlatformPolicyAuthz` | G1/G4 |
| GV-05 | Snapshot freshness/`valid_until`/`module_enabled` policy | revision + age + skew + `module` default | G4 |
| GV-06 | `*Revision` pinned + `AuthorizationRevisionReader` + `AUTH_STALE_REVISION` | `is_stale`,`refresh`,`observe`,`cache` | G1/G4 |
| GV-07 | `MembershipStore`+`AuthorizationGrantStore`+`EffectiveAuthorization`+`credential_abilities` | active membership; atomic revision bump; tenant-scoped | G4 |
| GV-08 | `ScopeSnapshot`+`OwnershipGraph`+`ResourceLedger`+`compatible_with` | no escalation; canonical; tenant-qualified | G4 |
| GV-09 | Package ownership + findings + canonicality + transitional | 79 approved; `package-ownership.csv`; `finding-disposition`; expiry; `UNASSIGNED`→approved | G1 |
| GV-10 | `eghil-analyzer` enforce `A-01..A-10` + `deps-policy` | `eghil check`; `ARCH-*`; `C16/C22`; `G-10`; `claims` | G1/G8 |
| GV-11 | `ACT-AUTHORITY` + `SnapshotCell::publish` canonical + `A-07`/`A-08` | no dup activation; public API; executable | G1/G6 |
| GV-12 | Contracts + API registry + `PolicyVersion` + `eghil-contract` | `surface`,`api-registry`,`GATE_DIMENSIONS`,`SeamResult`,`KSN_*`,`PHI`,`Secret`,`KF-02` | G1/G12 |
| GV-13 | `eghil-validation` boundary + `RULE_NAMES`+`PasswordPolicy`+`DbProbe`+`GRAPH-*`+`ValidationLimits` | collect-all; no `regex:`; domain invariants | G1/G4 |
| GV-14 | Audit chain + `eghil-integrity` + `MNC-021/22/23` + `C24` | sha256+hmac+ed25519; `verify_chain`; `eghil_platform`; `C24` | G12 |
| GV-15 | `DualControlEngine` real verified tenant + crypto + durable | `PROPOSAL-*`,`_executor_id`,`_rejector_id`,`tenant`,`signature_token`,`GOV_*`,`Draft` | G12 |
| GV-16 | `PolicyVersion`-pinned `WorkflowApprovalService` + `ChannelGovernance` + `DeploymentApproval` + `release` quorum | KF06,KF04,`PolicyVersion`,`GateExpired`,`ConcurrentUpdate`,`RUN-006`,`quorum`,`ApprovalOperationsStore`,DB-clock | G12 |
| GV-17 | `eghil-elevation` durable + `eghil_platform` + `TenantElevationAdministrationService` + `ActorMode::Support` + KF05 | not in-memory; `MAX_LEASE_MINUTES`,`approver`,`read_only`,`scope`,`DurableElevationRepository`,`support.elevation.*` | G4/G12 |
| GV-18 | `eghil-feature-flags` `module_enabled` NOT default true + `FeatureRevision` + audit/approval | `platform_registry`,`FlagStore`,`FeatureSnapshot`,`app.*`,`eghil_policy` | G4 |
| GV-19 | `kernel::DelegationGrant` + `DelegationAuthorityService` + `ActorMode` + `PolicyVersion` | `create_child_grant`,`validate_at`,`GrantRevoked/Expired`,`tenant`,not `pub(crate)`+unused | G4 |
| GV-20 | `crates/release` KF15 accepted + `eghil_system` | `TrustRoot`,`CRL`,`SBOM`,`SLSA`,`VulnerabilityException`,`expand-contract`,`verify_release_quorum`,`schemas`,`eghil_*`,KF23 | G8/G12 |
| GV-21 | `specs/ADR` + KF01 + constitution ratified + `Cargo.lock` + `eghil-analyzer` | `specs/ADR` populated; `adaptation.adr`; `package-ownership` 79; `not draft`; KF source accepted; `cargo metadata --locked` | G1/G8 |
| GV-22 | `claims.toml` + `CLOSED-BY-PLAN`≠execution + evidence + NOT_RUN + `BACKLOG` | no invented pass; `A-09`,`A-10`,`C24`,`GATE_DIMENSIONS`,`eghil-analyzer claims`,`conformance evidence` | G12 |

## 4. Exit criteria

- One authority model; `eghil-policies` canonical; revision-pinned freshness; `A-01..A-10` + `eghil-analyzer`; `ACT-AUTHORITY`.
- Audit chain + crypto; real dual-control + `PolicyVersion`; `eghil_*` KF10; KF15 release trust; `specs/ADR`; `package-ownership` ratified.
- `CLOSED-BY-PLAN` != execution; NOT_RUN preserved; no invented evidence (currently NOT_RUN).

---

**End of governance architecture all-to-all master plan.**
