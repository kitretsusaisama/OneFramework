# EGHIL — CONTROL ARCHITECTURE DEEP PLAN

**Document class:** Deep control-architecture plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE - execution `NOT_RUN`
**Scope:** Deep tasks DC-S1..DC-S12 for control architecture.
**Maps:** C-01..C-22 in `CONTROL-ARCHITECTURE-ALL-TO-ALL-MASTER-PLAN.md`; `NO-REBUILD-ALL-TO-ALL-MASTER-PLAN.md`; `DEEP-NO-REBUILD.md`; `DEEP-PLATFORM-RUNTIME.md`.

---

## 1. Deep task map

| Task | Deep task | Anchors | Gate |
|---|---|---|---|
| DC-S1 | Activation deep | `crates/control::activation::*`, `DurableActivationJournal`, `CutoverCoordinator`, `GenerationBarrier`, `eghil-runtime-control::{Activator,Candidate,Journal,RolloutStatus}`, `RUN-*`, KF17 | G6 |
| DC-S2 | Fencing/epoch deep | `FencingToken`,`StaleWriterGuard`,`RegionEpoch`,`ControlEpoch`,`SnapshotCell::publish` CAS, `PgFencingAuthority`, unused `Stale*`/`ActiveLeasesRemain`,`StaleGenerationPromotion` | G6 |
| DC-S3 | Fleet deep | `NodeRegistry`,`HeartbeatMonitor`,`GenerationConvergence`,`FleetGenerationCoordinator`,`FleetReconciler`, `RuntimeFleetManager` KF19, durable membership, drain-on-promote | G6 |
| DC-S4 | Reconciliation deep | `InfrastructureInventory::detect_drift`, `MultiRegionCoordinator::reconcile`, `DistributedServingReconciler`, `ServingBridge`, `Diverged`, read-only vs actuation | G6/G12 |
| DC-S5 | Deployment deep | `DeploymentState`,`DeploymentApproval`,`DeploymentExecutor`,`DeploymentStrategy`, `advance_traffic`,`evaluate_health_gate`,`complete`,`rollback`, `eghil-deployment::PromotionPipeline`,`RollbackExecutor`,`FilePromotionLock` | G12 |
| DC-S6 | Channel governance + release deep | `eghil-deployment::ChannelGovernance`, quorum crypto KF15, `ChannelHeadStore`, TUF, transactional install/uninstall, `InstallManifest`,`verify_install_release*`, `PromotionState`,`RollbackExecutor`,`CompatibilityMatrix` | G12 |
| DC-S7 | Rollout/canary deep | `CanaryEvaluator`,`CanaryMetrics/Thresholds`,`RolloutStrategy`,`RollbackTrigger`, `DeploymentStrategy::Canary`,`FleetRolloutStatus`,`ExtensionUpgrade*`, unify canary, bake-time, `RUN-006`,`fails_closed` | G6/G12 |
| DC-S8 | Remediation + approval deep | `RemediationEngine`,`RemediationSafetyPolicy`,`RemediationAction`, dual-control `dual_approved_`, `eghil-runtime-control::Unapproved`, `eghil-deployment::ChannelApproval`, `eghil-elevation`, real effects | G12 |
| DC-S9 | Extension + marketplace deep | `kernel::extension`, `DependencyResolver`,`ExtensionLifecycleManager`,`EnterpriseExtensionRegistry`,`ExtensionRevocationCoordinator`,`TenantExtensionGovernor`,`ExtensionUpgradeCoordinator`, `MarketplaceCatalog`,`FleetExtensionDistributor`, `sig_` vs crypto | G12 |
| DC-S10 | Command bus + ownership + lifecycle deep | `eghil-command::CommandBus`,`SignedExecutionContextV2`,`VerifiedExecutionContext`,`TypedHandler`,`OperationOutcome`, raw-dispatch fail-closed, `eghil-ownership`, `eghil-lifecycle`, `ResourceLedger`, `kernel::AppState` | G2/G3/G6 |
| DC-S11 | Regions + multi-region + infra deep | `MultiRegionCoordinator`,`RegionalControlPlane`,`Command*`,`CommandPayload`,`RegionEpoch`,`MultiRegionEventRouter`,`ConsistencyTier`, infrastructure `*`, DR/edge/placement/sovereignty/zero-trust/storage-portability | G6/G12 |
| DC-S12 | Persistence + CLI + data-plane split deep | `crates/control` `InMemory*`, no durable, `control::cli::{CommandParser,ControlClient}`, `eghil`, `eghil-cli`, ADR-0028/D-90, `SnapshotCell`, `eghil-runtime-data-plane`, `eghil-deployment`, no `eghil-ops`/`eghil-admin` | G6/G12 |

## 2. Exit criteria

- Durable control-plane; real reconciliation/fencing/rollout; no in-memory-only or stub transport; canary unified; approval real.
- Control/data-plane split (`SnapshotCell` canonical); control never mutates registries; `eghil_*`; no-rebuild intact; NOT_RUN until executed.

---

**End of control architecture deep plan.**
