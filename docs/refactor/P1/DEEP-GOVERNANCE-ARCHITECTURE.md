# EGHIL — GOVERNANCE ARCHITECTURE DEEP PLAN

**Document class:** Deep governance-architecture plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE - execution `NOT_RUN`
**Scope:** Deep tasks DG-S1..DG-S12 for governance architecture.
**Maps:** GV-01..GV-22 in `GOVERNANCE-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`; `DEEP-R1-GOV.md`,`DEEP-R5-AUTH.md`,`DEEP-R8-QUAL.md`.

---

## 1. Deep task map

| Task | Deep task | Anchors | Gate |
|---|---|---|---|
| DG-S1 | `eghil-policies` deep + fixes | `decide`,`snapshot_is_current`,`CondOp`,`AuthzDecision`,`AuthorizationPort`,`PolicyAuthz`,`PlatformPolicyAuthz`,`AuthorizationSnapshotHydrator`,`AuthorizationRevisionReader`,`AUTH_STALE_REVISION`,`policy.stale-snapshot`,`policy.stale-revision`,`stale_snapshot_error`,`MAX_*`,`module_enabled`,`credential_abilities`,`platform-*`; 2 failing tests | G1/G4 |
| DG-S2 | Authority + sealed context + plane | `eghil-context`,`ExecutionContext`,`_construction_seal`,`GuestSnapshot`,`BuilderIssued`,`ensure_verified_host`,`SecutionPlane`,`eghil-core`,`SnapshotV2`,KF10,`eghil-identity`,`PrincipalId.system/anonymous`,`TenantId.system`,`eghil_platform` | G1/G4 |
| DG-S3 | `*Revision` + `PolicyVersion` + `is_stale` + `valid_until` | `eghil-core::revision!`,`PolicyVersion`,`validated_key!`,`AuthorizationRevisionReader`,`refresh_authorization_revision`,`observe_authorization_revision`,`feature/module revision`,`D-52`,`STALE_REVISION`, `not TTL` | G1/G4 |
| DG-S4 | Membership + grants + `credential_abilities` + scope + ownership | `MembershipStore::active_for`,`AuthorizationGrantStore`,`EffectiveAuthorization`,`ScopeSnapshot`,`eghil-scopes`,`eghil-ownership`,`OwnershipGraph`,`compatible_with`,`ResourceLedger`,`OwnerKind`,`LeakReport`,MNC-001,A-01 | G4 |
| DG-S5 | Package ownership + finding + canonicality + transitional + `specs/ADR` + `claims` | `package-ownership.csv`,79 members,`finding-disposition.csv`,`transitional-edge-register.csv`,`finding-disposition`,`UNASSIGNED`,`NOT_APPROVED`,`NOT_ASSESSED`,`REVIEW_REQUIRED`,`PENDING_KF01_REVIEW`,`crates/build` stale,`specs/ADR` absent,`claims.toml` C24 | G1/G8 |
| DG-S6 | Constitution v2 + invariants `A-01..A-10` + `eghil-analyzer` + `deps-policy` + `deny` | `EGHIL-ARCH-CONSTITUTION-2` DRAFT_NOT_RATIFIED,`ARCHITECTURE_CONSTITUTION.md`,`A-01..A-10`,`A-07`,`A-08`,`A-09`,`A-10`,`ACT-AUTHORITY`,`Class24`,`Violation`,`allowed_deps`,`EXTERNAL_CAP=27`,`ARCH-001/2`,`G07`,`eghil check`,`cargo xtask`,`deps-policy.toml`,`deny.toml`,`deps-duplicates`,`packages.toml`,`Cargo.lock`,`cargo-metadata --locked` | G1/G8 |
| DG-S7 | Contracts + API registry + `eghil-contract` + `PolicyVersion` | `eghil-contracts`,`api-registry.toml`,`ApiEntry`,`AdaptationRule`,`GATE_DIMENSIONS`,`surface`,`cargo-semver-checks`,`eghil-contract` ADR-0020,`SeamResult`,`""`,`ModelStore`,`TokenStore`,`PHI`,`Secret`,`KSN_INTERNAL`,`PolicyVersion`,KF-02 | G1/G12 |
| DG-S8 | `eghil-validation` deep | boundary collect-all,`Rule`,`RULE_NAMES=86`,`PasswordPolicy`,`PasswordVerifier`,`current_password`,`DbProbe`,`CustomRule`,`GRAPH-RULE-UNKNOWN`,`GRAPH-VALIDATION-RULE`,`ValidationLimits`,`ValidationReport`,`no regex:`,`eghil-contracts`,domain invariants | G1/G4 |
| DG-S9 | `eghil-integrity` + `eghil-audit` + `platform-services::compliance` | sha256 chain `audit_hash`,`canonical_*`,`chain_id_for`,`verify_chain`,`GENESIS`,`hmac`,`SignatureEnvelope`,`TrustRoot`,`eghil_platform`,`eghil-audit`,`AuditChainLedger`,`AuditRecord`,`verify_chain_integrity`,`record_read_access_fail_closed`,`MNC-021`,`DataGovernanceEngine`,`MNC-022`,`MNC-023`,`GDPR/DPDP`,`eghil observe audit verify`,`not wasm32`,`C24` | G12 |
| DG-S10 | `governance::DualControlEngine` + `PolicyException` + `CapacityAdmissionController` | `CommandProposal`,`ApprovalSignature`,`ProposalState`,`PROPOSAL-001/2/3`,`GOV_*`,`hash_payload`,`TTL≤24h`,`_executor_id`,`_rejector_id`,`tenant`,`signature_token`,`in-memory`,`Draft`,`PolicyException`,`dual-control`,`SelfApprovalDenied`,`expiry`,`PolicyDigestMismatch`,`CapacityAdmissionController`,`25%`,`RwLock` | G12 |
| DG-S11 | `WorkflowApprovalService` + `ChannelGovernance` + `DeploymentApproval` + `release` quorum + `ChannelGovernance` + `TUF` + `install` | KF06,`AuthenticatedWorkflowActor`,`WorkflowApprovalAuthorizer`,`PolicyVersion`,`GateExpired`,`ConcurrentUpdate`,`ApprovalOperationsStore`,KF04,`DB-clock`,`ChannelGovernance`,`ChannelApprovalPolicy`,`ChannelHeadStore`,quorum,`DeploymentApproval`,`verify_against_plan`,`eghil-deployment`,`crates/release`,`TrustRoot`,`CRL`,`SBOM`,`SLSA`,`VulnerabilityException`,`verify_release_quorum`,`TUF`,`verify_install_release`,`eghil_system`,KF15 | G12 |
| DG-S12 | `eghil-elevation` + `TenantElevationAdministrationService` + `kernel::DelegationGrant` + `DelegationAuthorityService` + `ActorMode` | `ElevationLease`,`MAX_LEASE_MINUTES=240`,approver≠operator,`read_only`,no tenant-wide write,`DurableElevationRepository`,`Grant/RevokeElevationCommand`,`eghil_platform`,`support.elevation.*`,`PlatformPolicyAuthz`,KF05,`DelegationGrant`,`create_child_grant`,`validate_at`,`max_delegation_depth`,`GrantRevoked/Expired`,`tenant`,`ActorMode::Support`,`pub(crate)`+unused,`PolicyVersion` | G4/G12 |

## 2. Exit criteria

- One authority model; `eghil-policies` canonical; revision-pinned freshness; `A-01..A-10` + `eghil-analyzer`; `ACT-AUTHORITY`.
- Audit chain + crypto; real dual-control + `PolicyVersion`; `eghil_*`; KF15 release trust; `specs/ADR`; `package-ownership` ratified; `claims` + NOT_RUN + `CLOSED-BY-PLAN`!=execution.

---

**End of governance architecture deep plan.**
