# RF16 — Public Facade and No-Rebuild Module Integration

**Status:** manifest discovery and plan generation are wired; executable no-rebuild loading is open.

## Implemented path

`framework/keel/src/builder.rs` validates the configured application root, calls `keel_registry::discover_manifests`, compiles `PlatformGraph`, derives canonical `ApplicationPlan` and attaches it to the host. Registry scanning routes through root containment checks and rejects external symlink/junction escapes. The facade remains the app-facing dependency and does not directly depend on concrete DB adapters.

## Actual limit

Manifest discovery is not executable module loading. The sample `your-app` uses a statically declared module composition and links concrete module packages at build time. The current facade does not prove that a newly installed signed module artifact can be discovered, verified, loaded, activated, routed and dispatched without rebuilding the application binary.

## Required implementation

- Signed module package index and immutable artifact-store resolver.
- Verified artifact bytes, ABI, dependency closure, permissions, migration compatibility and revocation before activation.
- A module loader boundary (native dynamic library or Wasm) with explicit ABI, memory/fuel limits, host imports, capability grant and unload constraints.
- ApplicationPlan and serving Generation closure updated together; no route may point at an unloaded handler.
- Atomic staged activation with rollback and old-generation leases retained until drained.
- Operator-visible install, verify, activate, disable, revoke, rollback and audit commands.

## Acceptance

Install a module into a running host without rebuilding the host executable; prove signature and digest verification; reject ABI/dependency/capability violations; serve new routes only after readiness; retain existing in-flight requests on old generation; roll back safely; recover after process crash; prove revocation blocks future admission.
