---
doc_id: EGHIL-SUB-006
title: WASM Modules and Extension Subsystem
document_type: subsystem
domain: subsystem

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - security
  - external-developer

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0020
  - ADR-0032
  - ADR-0033
related_specs: []
related_packages:
  - eghil-wasm
  - eghil-contract
  - eghil-sdk
  - eghil-module-marker
related_requirements:
  - BR-0004
  - REQ-0008
related_tests: []
related_evidence:
  - packages.toml
  - tooling/eghil-module-marker/module.toml
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# WASM Modules and Extension Subsystem

How a EGHIL application is extended without rebuilding its host binary.

**Implementation status: `SOURCE_PRESENT`.** `platform/eghil-wasm` is 3,959 lines
with 41 `#[test]` functions. Six module artifacts are declared in
`packages.toml`. No sandbox-escape test is recorded.

## 1. Executive summary

A module is a WebAssembly artifact that supplies request handlers. The host
loads it at boot from `packages.toml`, verifies that the guest's own manifest
normalises to a reviewed sidecar, and dispatches to it across an ABI seam.

The design intent (`ADR-0020`, no document) is that application modules cross
the seam instead of being statically linked into the kernel. `packages.toml`
records that `appointments` and `oauth2` are why the demo host no longer links
those modules directly: "their handlers cross the ADR 0020 seam instead of being
statically linked into the kernel, so these bytes are the only path from a route
to a handler."

## 2. The manifest drift guard

The most concrete safety property in this subsystem:

> The manifest each guest declares in `guest_entry!` must normalise to the
> reviewed sidecar in `packages.toml`, or the load is refused with
> `WasmError::Drift` before a single request reaches it.

This prevents a module from being substituted for another: the reviewed sidecar
is what the operator approved; the guest's self-declaration must match.
`cargo xtask wasm-sync --check` is the gate.

**`SOURCE_PRESENT`.** The check exists; its execution at this commit is
`NOT_RUN`.

## 3. Declared modules

From `packages.toml` — six entries, all version `0.1.0`:

| Module | Artifact | Purpose |
|---|---|---|
| `marker` | `tooling/eghil-module-marker/artifact/eghil_module_marker.wasm` | The Stage C marker module |
| `appointments` | `examples/app-appointments/artifact/` | Appointment bounded context |
| `oauth2` | `examples/app-oauth2/artifact/` | RFC 6749 authorization endpoints |
| `echo` | `examples/app-echo/artifact/` | Minimal echo |
| `counter` | `examples/app-counter/artifact/` | State demo |
| `orders` | `examples/app-orders/artifact/` | Orders and invoicing bounded context |

`packages.toml` states paths resolve against the workspace root, so booting from
another directory loads no module and changes nothing.

## 4. ABI and runtime

The guest runtime is `wasmtime`, pinned to exactly `=36.0.19`. `Cargo.toml`
records why: "an exact pin to the audit-proven patched release — a range would
let `cargo update` move runtime code inside the TCB without a review."

That is a correct supply-chain decision. The TCB here is wasmtime itself: a
sandbox escape in the runtime is not contained by the sandbox.

The target is `wasm32-wasip1`, pinned in `rust-toolchain.toml`.

## 5. What the drift guard does and does not prove

| Proves | Does not prove |
|---|---|
| The loaded artifact matches a reviewed manifest | That a hostile module is contained |
| A substituted module is refused before serving | That resource exhaustion is bounded |
| The reviewed bytes are the running bytes | That the guest cannot exhaust memory, CPU or the host's patience |

**No sandbox-escape or resource-exhaustion test is recorded.** Until one is,
the security posture of this subsystem is "manifest integrity verified;
isolation unverified".

## 6. Failure modes

| Failure | Behaviour | Verified |
|---|---|---|
| Module manifest drifts from sidecar | Load refused, `WasmError::Drift` | Code present; run not recorded |
| Artifact missing | Boot loads no module; routes referencing it are absent | Not tested |
| Module panics | Unknown containment behaviour | **Not tested** |
| Module exhausts memory | Depends on wasmtime store limits | **Not tested** |
| Module exceeds an execution deadline | Unknown | **Not tested** |
| wasmtime vulnerability | In the TCB; the pin is the mitigation | Advisory-dependent |

## 7. Packaging

Module artifacts are `cdylib` targets built for `wasm32-wasip1` and synced with
`cargo xtask wasm-sync`. They are `exclude`d from the root workspace closure so
the root build never compiles them.

## 8. Known limitations

1. `ADR-0020` — the decision that defines this entire seam — has no document.
2. Sandbox isolation is not tested.
3. `packages.toml` is the module index and is hand-maintained; there is no
   generator.
4. Guest SDK is `platform/eghil-sdk`, contract is `platform/eghil-contract`; the
   ABI version compatibility policy is not documented anywhere.

## 9. Open risks

| Risk | Severity |
|---|---|
| Sandbox escape untested; wasmtime is in the TCB | High |
| No ABI compatibility policy — a host upgrade may break every guest | High |
| No owner | High |
| `ADR-0020` missing | High |

## 10. What a module author needs

1. Implement `guest_entry!` so the declared manifest normalises to the sidecar
   the operator reviews.
2. Build for `wasm32-wasip1`.
3. Add an entry to `packages.toml` with `name`, `version`, `path`, `manifest`.
4. Run `cargo xtask wasm-sync --check`.

If step 4 refuses, the manifest drifted — fix the manifest, not the guard.

## 11. Implementation references

| Path | What |
|---|---|
| `packages.toml` | The module index and its review rules |
| `platform/eghil-wasm/` | Host runtime, loader, drift guard |
| `platform/eghil-contract/` | The seam's data contract |
| `platform/eghil-sdk/` | Guest-side SDK |
| `tooling/eghil-module-marker/module.toml` | The reviewed sidecar |
| `xtask/src/wasm_sync.rs` | The sync and check gate |

## 12. Acceptance criteria

- [ ] `cargo xtask wasm-sync --check` passes at a named commit
- [ ] A hostile guest module cannot escape the sandbox (test)
- [ ] Resource limits (memory, CPU, deadline) are enforced and tested
- [ ] An ABI compatibility policy exists
- [ ] An owner assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from `packages.toml` and source at `7bf91e3` |
