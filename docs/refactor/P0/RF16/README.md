# RF16 — Public Facade and No-Rebuild Module Integration

**Status:** manifest discovery, plan generation, signed-artifact installation into a running host, revocation under live leases, and the operator lifecycle commands are wired.

## Implemented path

`framework/keel/src/builder.rs` validates the configured application root, calls `keel_registry::discover_manifests`, compiles `PlatformGraph`, derives canonical `ApplicationPlan` and attaches it to the host. Registry scanning routes through root containment checks and rejects external symlink/junction escapes. The facade remains the app-facing dependency and does not directly depend on concrete DB adapters.

**RF16-001 — installed signed module.** `framework/keel/tests/rf16_signed_module_install.rs` drives the real production path end to end with no rebuild and no mock: the guest is an artifact on disk (`packages.toml` -> `PackageIndex::wasm_manifest` -> `resolve_path` -> `fs::read` -> `WasmHost::prepare`), and activation is gated twice — the ADR 0034 attestation gate (trust root, detached signature, subject digest, module identity, capability set) runs inside `wasm_manifest` before a byte is compiled, and `WasmPlugin::commit` (the `Prepared -> Ready` CAS) runs after the plane publishes the bundle. The listener is already serving generation 1 when the module is installed; a generation-1 request parked in a handler keeps its lease across the generation-2 cutover and completes on generation 1, the bundle is not pruned while that lease is live, and a request arriving after publication pins generation 2 and dispatches into the guest (`POST /api/echo` -> `echo.echo`, header `x-kelson-generation: 2`). The negative half is the same running plane: artifact bytes altered after signing are refused with `SUBJECT_MISMATCH` and the active generation is untouched.

`keel-integrity` is a `[dev-dependencies]` entry on the facade — an operator internal used only to sign the test fixture, so it stays out of the shipped closure, the D-62 external budget, and the facade's compile-fail/documentation surface.

**RF16-002 — revocation under live leases.** `revoking_an_installed_module_fences_new_admission_and_drains_old_leases` drives the control-plane revocation sequence over the same real plane: `claim_activation_authority` (which fails closed — a claim is not readiness), `set_admission_blocked(true)` fences every new request with `ERR_SERVING_ADMISSION_BLOCKED`, `publish_with_handlers` promotes a generation whose router no longer carries the revoked module, and `set_admission_blocked(false)` reopens. It asserts that no request arriving after the publish pins the revoked generation (`GET /api/echo` is `NotFound`, a fresh request is generation 2), that the request already inside the revoked guest keeps its lease, completes on generation 1 with the revoked guest's answer, and that the revoked bundle is freed only after that lease drains (`prune_drained()==0` then `1`). The artifact-level half is the same gate: rewriting the trust root with `[policy].revoked_keys` makes `wasm_manifest` refuse the artifact with `REVOKED_KEY`, so revocation outlives the process that applied it.

## Operator surface — `kelson module`

`tooling/keel-console/src/module_ops.rs` (RF16 operator box). The seven verbs
split on where their authority actually lives:

| verb | scope | mechanism |
| --- | --- | --- |
| `install` | local files | `PackageIndex::resolve_path` → `ModuleManifest::from_toml` → `wasm_manifest` (the same ADR 0034 gate discovery runs) → `verify_pins_against_index` → `save` |
| `verify` | local files | every `[[wasm]]` through `wasm_manifest`, then `verify_pinned_boot`; fail-closed, prints `ok`/`REFUSED` per module |
| `audit` | local files | `keel_runtime_control::Journal::read` — event, epoch, generation, hash prefix, torn-tail bytes |
| `revoke` | local files | append to `[policy].revoked_keys`, re-parse through `TrustRoot::from_toml`, refuse unless `is_revoked` then write; idempotent |
| `rollback` | local files | `promotion::load_checkpoint` → `verify_pins_against_index` **before** writing → `ModulePinAdapter::pin_versions` |
| `activate` | live host | `POST /admin/modules/activate` with the operator bearer |
| `disable` | live host | `POST /admin/modules` `{"action":"disable"}` with the operator bearer |

`activate` and `disable` go over HTTP because the serving plane's activation
handle is sealed inside the process (`ServingPlane::claim_activation_authority`
returns an `Arc`-backed handle, not a cross-process one); the demo host's
authenticated admin routes are the only reachable lifecycle edge. Both are
gated by session/PAT + tenant + `platform.modules.manage`. The bearer comes
from `--token` or `KELSON_OPERATOR_TOKEN`; the read lives in `main.rs` because
the boot env-var lint sanctions only that entrypoint.

`install` and `rollback` are fail-closed at the same gates the host applies:
neither can index bytes `wasm_manifest` would refuse, and `rollback` refuses a
checkpoint pinning an uninstalled version so the next boot cannot fail on a bad
pin. `degrade`/`recover` are deliberately not exposed — RF16 names only the
seven verbs above.

## Remaining limit

Native (dynamic-library) module loading is not part of the accepted path; Wasm is the implemented loader with explicit ABI, fuel/memory limits, host imports and capability grants. Process-crash recovery and the rollback of a partially-staged activation are covered at the journal level by `keel-runtime-control` (RF13's `fault_battery` cuts the file between `prepared` and `activated`; `activation::tests::reconciliation_{acknowledges,rejects}_*` and `process_restart_recovers_published_candidate_with_missing_activated_ack` reconcile a staged-but-unacknowledged candidate against the live pointer). What remains unwired is the host-side `RuntimeGenerationArtifactPort` that would drive that recovery from a real artifact store (RF12).

## Required implementation

- [x] Signed module package index and immutable artifact-store resolver.
- [x] Verified artifact bytes and capability set before activation (`wasm_manifest`).
- [x] A module loader boundary (Wasm) with explicit ABI, memory/fuel limits, host imports, capability grant.
- [x] ApplicationPlan and serving Generation closure updated together; no route may point at an unloaded handler.
- [x] Atomic staged activation with rollback and old-generation leases retained until drained.
- [x] Revocation while leases are active (RF16-002).
- [x] Operator-visible install, verify, activate, disable, revoke, rollback and audit commands.

## Acceptance

RF16-001 (**PASS**): install a module into a running host without rebuilding it; prove signature and digest verification; serve new routes only after readiness; retain an existing in-flight request on the old generation. RF16-002 (**PASS**): revoke while old requests are active — no new request pins a revoked generation, old leases drain safely, and the revoked key is refused at the gate. Operator surface: `kelson module {install,verify,audit,revoke,rollback,activate,disable}` — proven by `module_ops::tests` (install → verify → tamper-refuse → revoke-refuse; rollback restores a drifted pin and refuses an uninstalled one). Journal-level crash recovery and partial-staging rollback are proven in `keel-runtime-control` (RF13); the host-side artifact port that would exercise them from a real store is the open RF12 item.
