# EGHIL — PHASE R8 DEEP IMPLEMENTATION PLAN — RELEASE, OPERATIONS, PERFORMANCE, QUALIFICATION

**Document class:** Deep implementation plan
**Date:** 2026-12-02
**Plan version:** 1.0
**Status:** COMPLETED (deep layer authored; delta tasks appended)
**Harness:** [`MNC-GRADE-REFRACTOR-MASTER-PLAN.md`](../MNC-GRADE-REFRACTOR-MASTER-PLAN.md)
**Ledger:** [`MNC-GRADE-REFRACTOR-STEP-LEDGER.md`](../MNC-GRADE-REFRACTOR-STEP-LEDGER.md)

---

## 0. Source tasks under deep coverage

S8.1 (build L3/TUF/SBOM), S8.2 (crypto/keys), S8.3 (observability/SLO/burn), S8.4 (cells/DR/overload/canary), S8.5 (performance), S8.6 (reference apps/PRR).

## 1. Deep task authoring status

| Deep task | Status |
|---|---|
| Deep S8.1-01 — build L3 fn-level | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S8.2-01 — crypto fn-level | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S8.3-01 — observability/SLO fn-level | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S8.4-01 — cells/DR/overload fn-level | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S8.5-01 — performance fn-level | AUTHORED (contracts below; tests/acceptance defined) |
| Deep S8.6-01 — qualification/PRR fn-level | AUTHORED (contracts below; tests/acceptance defined) |

## 2. Deep task contracts (authed, to be formalised)

- S8.1: build L3, reproducible builds, TUF, SBOM, verification policy, rejection suite.
- S8.2: key hierarchy, hybrid PQ mTLS (`X25519MLKEM768`), algorithm agility, drills.
- S8.3: SLO YAML, burn-rate multiwindow, error budget, telemetry pipeline, golden signals, runbooks.
- S8.4: cell contract, placement directory, shuffle sharding, restore drill, rollout waves, auto-rollback.
- S8.5: instruction-count lane, wall-clock micro/macro load, capacity arithmetic, efficiency budgets.
- S8.6: first external golden path from clean env; reference app journeys; GA per feature+adapter+platform+profile; readiness formula.

## 3. Missing items audit (R8)

- **None flagged** at deep layer authoring.

## 4. Exit linkage

- Deep exit -> phase exit (W10-W16, RC/GA G0-G12).

---

## 4. Deep delta tasks (DELTA-06, DELTA-10, DELTA-11, DELTA-12)

### Deep S8.7-01 — Observability/verification split
- **Targets:** `platform/eghil-telemetry`, `eghil-metrics`, `eghil-tracing`, `platform/eghil-logging`, `platform/eghil-audit`; `docs/operations`.
- **Contract:** signal registry entry `{capability, signal_kind: Metric|Log|Trace|Audit, name, schema, redaction_class}`; trace carries correlation only, never authority; verification assertions consume emitted telemetry.
- **Tests:** UT registry; ADV redaction/injection; LOAD overhead; DRILL alert/runbook.
- **Acceptance:** every capability emits registered signals; zero secret/PII leakage; runbooks resolve.

### Deep S8.8-01 — Evidence registry
- **Targets:** new `evidence/` tree; CI collector; gate index.
- **Contract:** `EvidenceRecord { gate, phase, requirement_ids, inputs_closure_digest, signer, timestamp, artifact_hashes }`; stale closure digest invalidates.
- **Tests:** FIT schema; MC stale evidence rejected; REVIEW signer.
- **Acceptance:** G0-G12 evidence resolvable; unsigned/stale rejected.

### Deep S8.9-01 — Distribution artifacts
- **Targets:** new `distribution/` (TUF metadata, SBOM, signatures, provenance, verification policy); `crates/release`; `trust/`.
- **Tests:** ADV tampered artifact rejected; FIT policy completeness; DRILL key rotation.
- **Acceptance:** verification policy accepts valid signed artifacts, rejects tampered/unsigned; reproducible digests.

### Deep S8.10-01 — Documentation qualification
- **Targets:** `docs/` build + link check; rustdoc examples; runbooks/upgrade/versioned docs.
- **Tests:** FIT docs build/link; MC broken link fails; REVIEW accuracy.
- **Acceptance:** G11 evidence: clean build, zero broken links, reviewed, versioned.

---

## 5. Verified code anchors (2026-12-02)

Full register: [`CODE-ANCHORS-AND-CORRECTIONS.md`](../CODE-ANCHORS-AND-CORRECTIONS.md).

- Release: `crates\release\src\manifest\release_manifest.rs:38,131,171`; `signing\signature_verifier.rs:7,10` (ring 3); `trust_root.rs:189 TrustRoot`, `:458 ArtifactProvenanceVerifier`, `:604 verify_release_quorum` (ring 11); `sbom.rs:264`; `provenance\attestation.rs:4`.
- `ring` declared `crates\release\Cargo.toml:28` and used, yet P0 test expects removal — resolve feature gating/test expectation (DCODE-16).
- Build: `crates\build\src\planner.rs:12,21,148,204`; `trace.rs:23 ZeroBuildTraceReport`.
- Evidence: root `evidence/` absent; `conformance\evidence\` has 101 files; `xtask\src\evidence.rs` exists.
- Distribution: root `distribution/` absent; `xtask\src\dist.rs`, `sbom.rs`, `provenance.rs`, `specs\release\`, `install\`.
- Benchmarks: `benchmarks\baseline.json` = `SEED_BASELINE`, zeroed p50/p95 (6 benches).
- Docs/specs: `specs\` empty dirs + release schemas; `specs\ADR` missing but read by `eghil-cli\src\lib.rs:215`; `tests\` is 5 empty `.gitkeep` dirs.

---

**End of Phase R8 deep implementation plan.**
