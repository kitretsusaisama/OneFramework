# EGHIL — NO-REBUILD ALL-TO-ALL MASTER PLAN

**Document class:** No-rebuild architecture master plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE — execution `NOT_RUN`
**Scope:** No-rebuild architecture — artifact signing/verification (`crates/release`), zero-rebuild planning (`crates/build`), serving (`crates/runtime`), module registry (`platform/eghil-registry`), runtime control (`platform/eghil-runtime-control`), integrity (`platform/eghil-integrity`), deployment (`platform/eghil-deployment`), CLI/evidence (`tooling/eghil-console`, `xtask`).
**Phase:** R7 (V8-07 / Waves W8–W9 / RF16, RF12)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Register:** [`PLATFORM-ALL-TO-ALL-MASTER-PLAN.md`](../PLATFORM-ALL-TO-ALL-MASTER-PLAN.md)

---

## 1. Verified truth snapshot

| Area | Implemented | Partial | Planned/Stub |
|---|---|---|---|
| Release signing/verification | ReleaseManifest V1–V3, signing_bytes, validate, Ed25519 quorum, SBOM, provenance, TUF, install verify | Trust-root record-only (`KF20`); strict install rejects | — |
| Build / zero-rebuild | SemanticChangeClass, is_zero_rebuild, DeltaPlan, DeltaEngine, trust tiers D0–D2, ZeroBuildTraceReport | NR-BUILD window measurement tooling exists (`xtask/src/zero_build_trace.rs`, evidence file) | — |
| Serving | ServingPlane sealed-publish, prune, per-request pin, admission lease; ServingBridge; PublishError | NR-RESTART plumbing | — |
| Registry / activation | ModuleManifest, PlatformGraph, ApplicationPlan, Activator, Candidate, Journal, RolloutStatus, ServingBridge | — | — |
| Integrity | TrustRoot, Ed25519, HMAC chain, AEAD artifact crypto, module attestation | — | — |
| Deployment | InstallManifest, ReleaseManifest install verify, PromotionPipeline, RollbackExecutor, TUF, ChannelGovernance | Promotion/rollback ports use test fakes | — |
| CLI / evidence | `eghil release --verify`, dev, serve, build --use_cache, observe, promote; attest | — | — |
| NR gates | NR-BUILD/NR-RESTART/NR-INTERRUPTION/NR-FLEET/NR-ROLLBACK semantics | NR-FLEET/NR-INTERRUPTION partial | Evidence pipelines open |

## 2. Disposition

| Component | Decision |
|---|---|
| Artifact store / trust | keep signed manifests + Ed25519 quorum + SBOM/provenance/TUF; Ed25519-only policy |
| Delta planner | keep zero-rebuild classifier; NR-BUILD trace evidence pipeline |
| Serving | keep sealed-publish + pin + prune; per-request generation pin + admission lease |
| Activation/fleet/rollback | keep journal/candidate/rollout/bridge; NR-FLEET/NR-ROLLBACK evidence open |
| Host/CLI | keep `release --verify`, `dev --artifact`, `build --use_cache`; NR evidence binding |

## 3. Task register (NR-01 … NR-22)

| ID | Task | Deep task | Gate |
|---|---|---|---|
| NR-01 | Artifact signing/verification deep | DN7-S1 | G12 / G6 |
| NR-02 | Delta / zero-rebuild deep | DN7-S2 | G12 / G6 |
| NR-03 | Serving no-rebuild deep | DN7-S3 | G6 |
| NR-04 | Activation/fleet/rollback deep | DN7-S4 | G6 |
| NR-05 | No-rebuild evidence deep | DN7-S5 | G12 |
| NR-06 | Host/CLI deep | DN7-S6 | G12 |
| NR-07 | NR-BUILD evidence | xtask zero-build-trace + ZeroBuildTraceReport | G12 |
| NR-08 | NR-RESTART evidence | serving swap/prune/publish | G6 |
| NR-09 | NR-INTERRUPTION evidence | cutover window metrics | G12 |
| NR-10 | NR-FLEET evidence | fleet attestation/reconciler | G6 |
| NR-11 | NR-ROLLBACK evidence | rollback executor / coordinator | G6 |
| NR-12 | RF16 executable loading boundary | artifact resolver/loader | G6 |
| NR-13 | Compatibility/adoption deep | `compatibility_engine.rs:41`, `migration_check.rs:11` | G10 |
| NR-14 | TUF/install deep | `tuf.rs`, `install.rs` | G12 |
| NR-15 | Dev-loop deep | `dev.rs`, CLI attest | G12 |
| NR-16 | Crypto/ops deep | integrity AEAD/attestation, ops evidence | G8/G9 |
| NR-17 | Conformance deep | acceptance matrix P15-NRB | G6 |
| NR-18 | Rollback/native deep | native build tier D3, rollback | G6 |
| NR-19 | Evidence/chain deep | chain verify + artifact | G12 |
| NR-20 | Cross-phase deep | RF16/RF12/RF11/RF14 | G12 |

## 4. Exit criteria (R7 / G6 / G12)

- Executable no-rebuild artifact chain signed/verified/quorumed → activation → serving → request, with one-generation pin.
- NR-BUILD/RESTART/INTERRUPTION/FLEET/ROLLBACK measured and recorded per commit.
- Rejected candidate leaves active generation unchanged.

---

**End of no-rebuild all-to-all master plan.**
