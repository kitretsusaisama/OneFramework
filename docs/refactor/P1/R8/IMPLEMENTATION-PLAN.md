# EGHIL — PHASE R8 IMPLEMENTATION PLAN — RELEASE, OPERATIONS, PERFORMANCE, QUALIFICATION

**Document class:** Phase implementation plan (planned)
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** PLANNED — execution pending (Phase R0 completed, final W0 exit-gate sign-off pending)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Scope and mandate

Phase R8 executes **V8-08 / Waves W10-W16 / EPIC K6 + M6** of the MNC-grade refactor: release engineering, operations, performance, reference qualification.

---

## 1. Source anchors

- V9 Production Engineering Spec — §§8-15 (overload, WASM, supply chain, crypto, performance/SLO, cells/canary/rollback), §§16-18 (fitness/readiness/evidence), §§20-25 (no-rebuild/self-heal/perf/perf-threat/distribution/methodology)
- V8-08 phase mapping; RF17 (compatibility), RF18 (CI/release), RF15 adjacency; V6 §D release policy; V9 §25 PRR; V8 §38 qualification matrix

---

## 2. Sub-phase task breakdown (S8.1-S8.6)

| Sub-phase | Task | Description | Acceptance criterion | Exit artefact |
|---|---|---|---|---|
| S8.1 | Build L3 / reproducible / TUF / SBOM | Ephemeral runners, provenance, reproducibility controls, cargo-deny/vet/auditable, canonical SBOM, verification policy. **Verified anchors:** `release\src\manifest\release_manifest.rs:38,131,171`; `release\src\trust_root.rs:189 TrustRoot` (quorum 604); `release\src\sbom.rs:264`; `release\src\provenance\attestation.rs:4`; `xtask\src\dist.rs`, `sbom.rs`, `provenance.rs`. **Caveat:** `release\Cargo.toml:28` ring is used (`trust_root.rs:11`, `signing\signature_verifier.rs:3`) yet P0 test `test_release_does_not_retain_unused_direct_ring_dependency` fails — resolve by feature-gating/routing via `eghil-integrity` or correcting the test; do not delete blindly | §10 controls hold; rejection suite green; ring disposition recorded | Release engineering record |
| S8.2 | Crypto / keys | Key hierarchy, hybrid PQ mTLS (`X25519MLKEM768`), algorithm agility, drills. Anchors: `trust_root.rs:189-345` (rotate/revoke), `signing\key_provider.rs:10` | Drills pass; agility allow-list | Crypto qualification record |
| S8.3 | Observability / SLO / burn alerts | SLO YAML, burn-rate multiwindow, error budget, telemetry pipeline, golden signals, runbooks. Anchors: `platform\eghil-telemetry`, `eghil-tracing`, `eghil-metrics`, `platform\eghil-audit` (hash-chain: `eghil-integrity\src\chain.rs:119,145`) | Burn alerts within budget | Observability qualification record |
| S8.4 | Cells / DR / overload / canary | Cell contract, placement directory, shuffle sharding, restore drill, rollout waves, auto-rollback | Restore drill; auto-rollback | DR/ops record |
| S8.5 | Performance | Instruction-count lane, wall-clock micro/macro load; capacity arithmetic; efficiency budgets. **Verified:** `benchmarks\baseline.json` is `SEED_BASELINE` with zeroed p50/p95 for 6 benches — replace with measured baselines | Budgets met | Performance record |
| S8.6 | Reference apps & PRR | SaaS/workflow/commerce/healthcare/API/agent journeys; GA per feature+adapter+platform+profile. **Verified:** root `evidence/` and `distribution/` do not exist; evidence lives in `conformance\evidence\` (101 files), distribution via `xtask dist/sbom/provenance`; `tests\` is an empty scaffold; `specs\` has empty dirs and `specs\ADR` is missing though `eghil-cli\src\lib.rs:215` reads it | First service profile passes computed readiness check; RC/GA gates G0-G12 per exact candidate | Qualification dossier |

---

## 3. Module-wise work package mapping

- WP-DX-06 (distribution), WP-GOV-06 (distribution/trust), WP-GOV-05 (observability/SLO), WP-ADT-06 (provider conformance).

---

## 4. Features delivered

- Release/ops/performance qualification packs.

---

## 5. Enterprise double-checks

- **W10-W16 exits**; **G0-G12** final release gates; independent approval (G12); security/data owner sign-off for R3-class changes.

---

## 6. Exit gate and evidence

- **Exit gate:** W10-W16 exits; RC/GA gates G0-G12 per exact candidate.
- **Evidence prerequisites:** first external golden path from clean environment; reference applications pass journeys; independent reviewer signs qualification dossier; residual risks accepted with owner/scope/compensating control/expiry.

---

## 7. Risks and open prerequisites

- All evidence prerequisites remain `NOT_RUN`/`BLOCKED` until R0-R7 exit gates close.

---

## 8. Delta-closure tasks (audit DELTA-06, DELTA-10, DELTA-11, DELTA-12 — binding)

### S8.7 Observability and verification split (V8 §32-34)
- **Actions:** signal registry (metric/log/trace/audit) per capability across `platform/eghil-telemetry`, `eghil-metrics`, `eghil-tracing`, `platform/eghil-logging`, `platform/eghil-audit`; trace = correlation only; verification assertions over telemetry; redaction rules; runbooks linked.
- **Acceptance:** every capability emits registered signals; zero secret/PII leakage in ADV tests; runbooks resolve.

### S8.8 Evidence registry
- **Actions:** create `evidence/` schema `{gate, phase, requirement_ids, inputs_closure_digest, signer, timestamp, artifact_hashes}`; CI collection + retention; staleness invalidation; per-gate index.
- **Acceptance:** G0-G12 evidence resolvable; stale/unsigned evidence rejected.

### S8.9 Distribution artifacts
- **Actions:** create `distribution/` (TUF metadata, SBOM, signatures, provenance, verification policy); `crates/release` + `trust/` signing/verification; deterministic packaging.
- **Acceptance:** valid signed artifacts accepted, tampered/unsigned rejected; reproducible digests.

### S8.10 Documentation qualification (G11)
- **Actions:** docs build + link check; API docs coverage; runbooks, upgrade guide, versioned docs; rustdoc examples compile.
- **Acceptance:** G11 evidence produced: clean build, zero broken links, reviewed accuracy, versioned.

---

## 9. RF17/RF18 and capability completion tasks (binding)

### S8.11 Compatibility and migration conformance (RF17)
- **Actions:** compatibility matrix per axis (HTTP API, DB schema, module ABI, event schema, job payload, checkpoint format); expand/contract migration rehearsal on PostgreSQL and MySQL; downgrade and forward-fix procedures; minimum supported skew tests; G10 evidence.
- **Code anchors:** `crates\release\src\manifest\release_manifest.rs`; `database\migrations-pairs\*.up.sql`/`*.down.sql`; `database\migrations-mysql\*`; `platform\eghil-registry\src\lib.rs` (`ModuleManifest`); `platform\eghil-jobs\src\lib.rs:100 DurableJob`; `crates\build\src\planner.rs:12`.
- **Acceptance:** mixed-version matrix passes within declared skew; downgrade proven; no destructive migration.

### S8.12 CI qualification and release operations (RF18)
- **Actions:** one commit-bound GitHub workflow run; pinned Rust 1.92 `fmt`/`check`/`test`/`clippy`; live DB matrix; chaos/load lanes; signed artifacts + SBOM + provenance verification; deployment health/rollback drill.
- **Code anchors:** `.github\workflows\kf00-integrity.yml`, `kf02-contracts.yml`, `kf15-release-gates.yml`, `kf20-production-qualification.yml`, `kf21-native-evidence-qualification.yml`, `kf22-tpm2-qualification.yml`; `scripts\kf*.py`; `xtask\src\{gates,gate_evidence,dist,sbom,provenance}.rs`.
- **Acceptance:** one commit-bound green run covering G2/G3/G5/G8/G9; all artifacts verified; rollback drill recorded.

### S8.13 Realtime multi-node adapter (CAP-02)
- **Actions:** replace the single-node hub in `platform/eghil-realtime` with a pluggable multi-node adapter (PG LISTEN/NOTIFY or broker); ordering, reconnect, tenant isolation.
- **Acceptance:** multi-node delivery converges; ordering and isolation proven.

### S8.14 Live AI provider client (CAP-04)
- **Actions:** replace the stub in `platform/eghil-client` with a live provider adapter behind the existing contract; deadline/cancel; tenant-safe prompt/response handling.
- **Acceptance:** live provider integration test with deadline/cancel and no cross-tenant data.

### S8.15 Export sink runtime (CAP-05)
- **Actions:** implement `Exporter` for `platform/eghil-export` (`ManagedExporter` currently does not implement it); durable export jobs; redaction.
- **Acceptance:** scheduled export completes, is redacted and resumable.

---

## 10. Platform ops/vertical execution (binding)

- **Detail:** [`PLATFORM-ALL-TO-ALL-MASTER-PLAN.md`](../PLATFORM-ALL-TO-ALL-MASTER-PLAN.md) — P2-20, P2-48..P2-57, P2-59.
- **Tasks:** shared feature-flag store (P2-20), telemetry/tracing/metrics/logging boundaries (P2-48..51), deployment adapters (P2-52), notification adapters (P2-53), repo conformance incl. OAuth2 tests (P2-54..57), realtime/search/export tenant isolation (P2-59).
- **Exit additions:** single observability init; deployment promotion/rollback adapters; repo adapters conform on PG/MySQL.

---

**End of Phase R8 implementation plan.**
