# RF16 — Public Facade and No-Rebuild Module Integration

**Status:** manifest discovery, plan generation, and signed-artifact installation into a running host are wired; revocation under live leases remains open (RF16-002).

## Implemented path

`framework/keel/src/builder.rs` validates the configured application root, calls `keel_registry::discover_manifests`, compiles `PlatformGraph`, derives canonical `ApplicationPlan` and attaches it to the host. Registry scanning routes through root containment checks and rejects external symlink/junction escapes. The facade remains the app-facing dependency and does not directly depend on concrete DB adapters.

**RF16-001 — installed signed module.** `framework/keel/tests/rf16_signed_module_install.rs` drives the real production path end to end with no rebuild and no mock: the guest is an artifact on disk (`packages.toml` -> `PackageIndex::wasm_manifest` -> `resolve_path` -> `fs::read` -> `WasmHost::prepare`), and activation is gated twice — the ADR 0034 attestation gate (trust root, detached signature, subject digest, module identity, capability set) runs inside `wasm_manifest` before a byte is compiled, and `WasmPlugin::commit` (the `Prepared -> Ready` CAS) runs after the plane publishes the bundle. The listener is already serving generation 1 when the module is installed; a generation-1 request parked in a handler keeps its lease across the generation-2 cutover and completes on generation 1, the bundle is not pruned while that lease is live, and a request arriving after publication pins generation 2 and dispatches into the guest (`POST /api/echo` -> `echo.echo`, header `x-kelson-generation: 2`). The negative half is the same running plane: artifact bytes altered after signing are refused with `SUBJECT_MISMATCH` and the active generation is untouched.

`keel-integrity` is a `[dev-dependencies]` entry on the facade — an operator internal used only to sign the test fixture, so it stays out of the shipped closure, the D-62 external budget, and the facade's compile-fail/documentation surface.

## Remaining limit

Revocation of an installed module while old requests are active (RF16-002) is open: the generation/revocation concurrency path is not yet proven. Native (dynamic-library) module loading is not part of the accepted path; Wasm is the implemented loader with explicit ABI, fuel/memory limits, host imports and capability grants.

## Required implementation

- [x] Signed module package index and immutable artifact-store resolver.
- [x] Verified artifact bytes and capability set before activation (`wasm_manifest`).
- [x] A module loader boundary (Wasm) with explicit ABI, memory/fuel limits, host imports, capability grant.
- [x] ApplicationPlan and serving Generation closure updated together; no route may point at an unloaded handler.
- [x] Atomic staged activation with rollback and old-generation leases retained until drained.
- [ ] Revocation while leases are active (RF16-002).
- [ ] Operator-visible install, verify, activate, disable, revoke, rollback and audit commands.

## Acceptance

RF16-001 (**PASS**): install a module into a running host without rebuilding it; prove signature and digest verification; serve new routes only after readiness; retain an existing in-flight request on the old generation. RF16-002 remains **OPEN_IMPLEMENTATION**: revocation while old requests are active must prove no new request pins a revoked generation and old leases drain safely. Process-crash recovery and rollback of a partially-staged activation are not covered by an automated test.
