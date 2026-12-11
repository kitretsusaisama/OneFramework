# EGHIL — NO-REBUILD ALL-TO-ALL DEEP PLAN

**Document class:** Deep no-rebuild plan
**Date:** 2026-12-03
**Status:** PLAN COMPLETE — execution `NOT_RUN`
**Scope:** No-rebuild deep tasks DN7-S1 … DN7-S6 over release, build, serving, activation, evidence.

---

## 1. Deep task map

| Task | Deep task | Anchors | Exit |
|---|---|---|---|
| DN7-S1 | Release signing deep | `release_manifest.rs:38-60`, `validate:171`, `trust_root.rs:189-195,454-694`, `sbom.rs:129,264`, `provenance/attestation.rs:4` | G12 |
| DN7-S2 | Delta / zero-rebuild deep | `planner.rs:12,148,180,212-234`, `graph.rs:310`, `trace.rs:23,110,133` | G12 |
| DN7-S3 | Serving deep | `serving/mod.rs:266,332,377,399,491,531`, `serving/port.rs:26`, `context.rs:26`, admission `:174` | G6 |
| DN7-S4 | Activation/fleet/rollback deep | `runtime-control:activation.rs:150,282; candidate.rs:24; journal.rs:449; fleet:*; serving_bridge.rs:140` | G6 |
| DN7-S5 | Evidence deep | `xtask/src/zero_build_trace.rs:1-358`, `ZeroBuildTraceReport`, `zero-build-trace.json`, acceptance `phase-15/acceptance-matrix.csv:4` | G12 |
| DN7-S6 | Host/CLI deep | `tooling/eghil-console src/dev.rs:90-120,728-830,1271`, `main.rs:695-714,325,636,761,765`, `attest.rs:31-120` | G12 |

## 2. Deep task register (DN7-S1 … DN7-S6)

| Task | Content |
|---|---|
| DN7-S1 | Ed25519-only release quorum; SBOM/provenance; CRL; V2/V3 validation |
| DN7-S2 | Trust-tier D0-D2 gate; NR-BUILD classifier + trace |
| DN7-S3 | Sealed publish, pin, prune, admission lease; NR-RESTART |
| DN7-S4 | Activation journal/rollback/fleet; NR-FLEET/NR-ROLLBACK |
| DN7-S5 | Zero-build trace; NR-BUILD/NR-INTERRUPTION evidence |
| DN7-S6 | Dev/CLI no-rebuild wiring; attest feature diff |

## 3. Exit criteria

- Executable artifact chain → activation → serving → request with per-request pin.
- All NR-* gates measurable on the same commit; rejected candidate leaves active generation unchanged.

---

**End of no-rebuild deep plan.**
