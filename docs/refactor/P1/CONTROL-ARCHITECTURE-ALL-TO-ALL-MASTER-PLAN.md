# EGHIL — CONTROL ARCHITECTURE ALL-TO-ALL MASTER PLAN

**Document class:** Control-architecture master plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE - execution `NOT_RUN`
**Scope:** Control - `crates/control` (activation, application_registry, catalog, cli, deployment, extension, fencing, fleet, infrastructure, marketplace, organization, regions, remediation, rollout); `platform/eghil-runtime-control`; `platform/eghil-command`; `platform/eghil-ownership`; `platform/eghil-deployment`; `platform/eghil-lifecycle`; `eghil-runtime-data-plane`. NOTE: `eghil-ops`, `eghil-admin` do NOT exist; `eghil-observability` is alias->`eghil-logging`.
**Phase:** R7 (G6) + R8 (G12); no-rebuild `NO-REBUILD-ALL-TO-ALL-MASTER-PLAN.md`; `DEEP-PLATFORM-RUNTIME.md`.
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)

---

## 1. Verified truth snapshot

| Fact | Value |
|---|---|
| `crates/control` | pkg `control`, no binary; 75 src + 38 test; 92 tests; `pub mod` 15; in-memory `Arc<RwLock>`, no persistence, no real transport; no `todo!` |
| activation | `ActivationProtocol` stub; `CutoverCoordinator`; `DeltaTransportCoordinator` in-memory 2PC+quorum+REAL Ed25519; `DurableActivationJournal` in-memory(!); `GenerationBarrier` (`>=`) |
| fencing | `FencingToken{epoch}`; `StaleWriterGuard` strictly-newer; `DurableActivationJournal` monotonic; `RegionEpoch`; `StaleGenerationPromotion`(unused); `ActiveLeasesRemain`(unused) |
| fleet | `NodeRegistry`,`HeartbeatMonitor`,`GenerationConvergence`,`FleetGenerationCoordinator` (promote ignores leases),`FleetReconciler`; `FleetRolloutStatus::RolloutProgress` unused; no persistence/RPC |
| deployment | `DeploymentState` full machine + digest-bound TTL `DeploymentApproval` + `DeploymentExecutor` in-memory; `advance_traffic` ignores `step_percentage`; non-Canary gate `Ok(true)`; `Scheduled/Paused/Cancelled` unproduced; `StaleGenerationPromotion` unused |
| rollout | `CanaryEvaluator`,`RollbackTrigger`,`RolloutStrategy` stateless; no controller; canary scattered (3 control + Deployment + RolloutStrategyKind + UpgradePhase + Fleet) |
| remediation | `RemediationEngine` no side effects; `dual_approved_` magic string; `ActionExecutionFailed` unused |
| extension | `DependencyResolver` cycle-safe; `ExtensionLifecycleManager`; `EnterpriseExtensionRegistry` no crypto; `ExtensionRevocationCoordinator`; `TenantExtensionGovernor`; `ExtensionUpgradeCoordinator` shallow; `timestamp=0`; `sig_` prefix check |
| marketplace | `MarketplaceCatalog`,`Publisher`,`FleetExtensionDistributor`; `sig_`+digest NOT crypto; `Suspended` unproduced; `CapabilityDenied` unused; publisher key unused |
| organization | `Organization` last-owner + transfer; `Purged` unproduced; no purge timer; `DeletionScheduled` no executor |
| regions | `MultiRegionCoordinator` epoch+sequence+dedup+partition+strict `+1`; `MultiRegionEventRouter`; `Diverged` unused; `CommandPayload` not executed; `Draining` unset; `CommandStatus::{Rejected,Expired}` unused; `RegionalControlPlane` |
| infrastructure | `InfrastructureInventory::detect_drift` read-only; `DurableProvisioningEngine` in-memory+injected failure; `PolicyPlacementEngine`; `MultiCloudDisasterRecoveryCoordinator` no real failover RTO ignored `FailbackComplete` unreachable; `EdgeCoordinator`; `Hybrid`; `NetworkSecurityFabric` `inject_partition`; `ZeroTrustInfrastructureSecurity` predictable token; `StoragePortabilityCoordinator` no data move; `SovereigntyGovernor`; telemetry render-only |
| `eghil-runtime-control` | `Activator`,`Candidate`,`Journal`,`RolloutState`,`RolloutStatus`,`RUN-001/003/004/006`,`REQUIRED_CHECKS=6`,`fails_closed`,`Unapproved`, durable epoch; `serving-bridge`,`DistributedServingReconciler` KF18, `RuntimeFleetManager` KF19, fleet trust KF20/KF21, TPM2 KF22, HPKE KF23, `legacy-serving-bridge`, feature-gated; single-process; multi-node deferred; `candidate` approval not crypto |
| `eghil-deployment` | `PromotionPipeline`,`PromotionState`,`RollbackExecutor`,`FilePromotionLock`, `Config/Migration/Module/Job/Event/Health/PromotionLock`, checkpoint->promote->rollback, not transactional across dims; `ChannelGovernance` quorum crypto KF15; TUF; transactional install/uninstall; `InstallManifest`; `ReleaseManifest`; `verify_install_release*` |
| `eghil-command` | `CommandBus`,`SignedExecutionContextV2`,`VerifiedExecutionContext`, attested dispatch, exact handler closure, `TypedHandler`,`OperationOutcome`, raw dispatch fails closed, no CLI |
| `eghil-ownership` | `OwnershipGraph`,`OwnershipRef`,`OwnershipSnapshot`,`compatible_with`, scope-vs-ownership, separate from `ResourceLedger` |
| `eghil-lifecycle` | module lifecycle + `ServiceRegistry`+`Provider`, boot topo->init->boot->ready->freeze->shutdown; `Provider::is_optional` IGNORED; not control-plane reconciliation |
| CLI | `crates/control::cli` `CommandParser`+`ControlClient` STUB no network no bin; real `eghil`/`eghil-cli` OUTSIDE scope; `eghil-deployment` `RELEASE_BINARIES` |
| Control/data plane | ADR-0028/D-90: control=desired/validation/approval/rollout/epoch/journal; data=request exec+pinned view; only edge `SnapshotCell::publish` CAS; forbidden control->registry mutation |

## 2. Disposition

| Area | Decision | Tasks |
|---|---|---|
| Activation | real persisted activation (replace stub `ActivationProtocol`, in-memory journals) | C-01..C-03 |
| Fencing/epochs | wire `FencingToken`; close unused errors; monotonicity | C-04 |
| Fleet | durable fleet + drain-on-promote + convergence evidence; `RuntimeFleetManager` canonical | C-05..C-06 |
| Reconciliation | `DistributedServingReconciler` canonical; `FleetReconciler` in-memory demo; `InfrastructureInventory` actuation gate | C-07..C-09 |
| Deployment | fix `advance_traffic`, health gate, `Scheduled/Paused/Cancelled`, step_percentage; produce outputs | C-10..C-11 |
| Rollout/canary | unify canary; real `RolloutStrategy` controller + bake-time; rollback | C-12..C-13 |
| Remediation | real effects + dual-control not magic string; wire fleet/deployment | C-14 |
| Extension/Marketplace | real crypto verification; revocation propagation; no `sig_`; `Published` lifecycle | C-15..C-16 |
| Organization/regions | purge executor; execute `CommandPayload`; `Diverged`; `Draining`; `CommandStatus` | C-17..C-18 |
| Infrastructure | real provisioning/DR/edge/network/zero-trust; read-only->actuation option | C-19 |
| Persistence | durable `crates/control` (no in-memory only); unbounded logs bounded | C-20 |
| CLI | wire `control::cli` or retire to `eghil`; no stub client | C-21 |
| Control/data split | `SnapshotCell` canonical; control never mutates registries; durable | C-22 |

## 3. Task register (C-01..C-22)

| ID | Task | Acceptance | Gate |
|---|---|---|---|
| C-01 | Persisted activation + `DurableActivationJournal` | no in-memory; KF17 | G6 |
| C-02 | Real `ActivationProtocol` | not no-op | G6 |
| C-03 | `DeltaTransportCoordinator` real transport | 2PC+quorum persisted | G6 |
| C-04 | Fencing/epoch wiring + close unused | `FencingToken`; `Stale*`; `ActiveLeasesRemain`; `StaleGenerationPromotion` | G6 |
| C-05 | Durable fleet + `RuntimeFleetManager` canonical | DB-authoritative KF19; membership | G6 |
| C-06 | Drain-on-promote + convergence evidence | `in_flight_leases`; `is_fully_converged` | G6 |
| C-07 | `DistributedServingReconciler` canonical + adapters | KF18/19; `serving-bridge` | G6 |
| C-08 | `InfrastructureInventory` optional actuation | drift->remediate gated | G12 |
| C-09 | `FleetReconciler` canary/drain/batching | no in-memory-only | G6 |
| C-10 | `DeploymentExecutor::advance_traffic` + `step_percentage` | Rolling/BlueGreen/RegionByRegion correct | G12 |
| C-11 | Health gate + `DeploymentState` complete | non-Canary; produce `Scheduled/Paused/Cancelled` | G12 |
| C-12 | Unify canary | one `Canary*`; remove scattered | G12 |
| C-13 | Real `RolloutStrategy` controller + bake + rollback | `RollbackTrigger`; `max_surge/unavailable` | G6/G12 |
| C-14 | `RemediationEngine` real effects + dual-control | no `dual_approved_`; wire fleet/deployment | G12 |
| C-15 | Extension real crypto + revocation propagation | no `sig_`; `sbom`; KF signing | G12 |
| C-16 | Marketplace + lifecycle completeness | `Suspended`; `CapabilityDenied`; publisher key; no dup | G12 |
| C-17 | Organization purge executor + `Purged` | `DeletionScheduled`; timer | G12 |
| C-18 | Regions execute `CommandPayload` + complete status | `Diverged`,`Draining`,`CommandStatus`; `CommandPayload::*` | G6 |
| C-19 | Infrastructure real provisioning/DR/edge/network/ZT | no stubs; `Executing`; `FailbackComplete`; `inject_partition` removed | G12 |
| C-20 | Durable `crates/control` + bounded logs | no `InMemory*` only; `command_log`; `applied_commands` | G12 |
| C-21 | CLI wiring | `control::cli` real or retired; no stub `ControlClient` | G12 |
| C-22 | Control/data-plane split canonical | `SnapshotCell`; no registry mutation; durable | G6 |

## 4. Exit criteria

- Durable control-plane; real reconciliation/fencing/rollout; no in-memory-only or stub transport; canary unified; approval real.
- Control/data-plane split (`SnapshotCell` canonical); no-rebuild no-rebuild intact; `eghil_*` (see data/tenancy).
- NOT_RUN at plan; evidence at execution; no `eghil-ops`/`eghil-admin` claimed (note gap).

---

**End of control architecture all-to-all master plan.**
