# 10. Modules, extensions and WebAssembly

## 10.1 Why modules exist

Modules are a way to isolate business capabilities and extension packages from the platform kernel. A module declares its identity, version, dependencies, operations/capabilities and integration requirements in a manifest. The host validates the manifest and graph before exposing the module to application traffic.

The repository has several module-related pieces:

- `platform/eghil-contract`: host/guest seam and wire-level argument/reply contracts;
- `platform/eghil-sdk`: guest-side SDK and host-backed contract implementations;
- `platform/eghil-registry`: manifest parsing, package index and graph compilation;
- `platform/eghil-composition`: application composition manifests and extension precedence;
- `platform/eghil-wasm`: sandboxed Wasmtime runtime and guest ABI;
- `tooling/eghil-module-marker`: marker module and reviewed sidecar;
- `automation/eghil-codegen` and `tooling/eghil-cli`: module scaffolding and developer commands.

## 10.2 Manifest-first lifecycle

A module lifecycle should move through explicit states, such as Discovered → Validated → Registered → Initialized → Ready, with Degraded/Disabled states for controlled failure. The manifest must be checked before loading guest code. Dependencies and capabilities must resolve to allowed host contracts.

The sidecar manifest is security-sensitive. `packages.toml` describes WASM artifacts and their manifest paths. The comments in that registry specify that the guest's `eghil_manifest()` result must normalize to the same reviewed sidecar document or loading is refused with drift. Artifact path/name/version and manifest identity must be consistent.

## 10.3 Host/guest ABI

The module contract defines the argument shape, reply envelope and dispatcher both sides of the WASM import boundary agree on. The guest SDK wraps host-backed operations so guest code does not get direct unrestricted access to the host's process, filesystem, network or database.

The correct security model is capability-limited imports:

- expose only the operations declared by the manifest;
- bind each call to the invoking principal/tenant/context;
- authorize every protected host operation;
- apply fuel/time/memory/input/output limits;
- reject unknown imports and malformed envelopes;
- version the ABI and handle compatibility explicitly;
- record module digest and runtime generation for auditability.

Do not treat WASM as a security boundary unless the host import surface is minimal, resource-limited and independently tested. Sandboxing limits guest access; it does not make an over-privileged host import safe.

## 10.4 Runtime sandbox

`platform/eghil-wasm` uses Wasmtime, fuel metering and a constrained import surface. The source describes `eghil_manifest()`/`eghil_call()` guest entry points and fail-closed import behavior. Component-model support is optional behind a package feature. Exact memory/fuel/time limits must be read from the current runtime configuration and enforcement code, not invented in app documentation.

A module should be tested against malicious input, excessive loops, allocation pressure, invalid ABI versions, missing imports, trap/panic, cancellation, host timeout, module revocation and runtime restart.

## 10.5 Extension marketplace and certification

The control plane and platform services include extension/marketplace concepts: publisher records, package/catalog, certification, permission policy, extension configuration and rollout. A marketplace entry must not imply that an extension has permission to execute. The host must verify publisher/signature/digest, compatibility, certification state, permissions, dependencies, policy and revocation at install/activation time.

## 10.6 Current integration caution

The P0 composition fix wires the `Eghil` facade builder's `discover_modules(application_root)` into `prepare()`: it discovers module manifests, indexed package sidecars and root route files through the canonical registry, then compiles the graph and attaches the resulting plan before host boot. The argument is the application/workspace root, not the nested `modules/` directory. This closes the earlier empty-graph boot gap; it does not prove that every declared operation is connected to a handler or that every WASM artifact participates in a live no-rebuild generation swap. Some examples and `packages.toml` show the WASM package index, and the host demo has secure-WASM-related code, but a fully automatic drop-in-module/no-rebuild lifecycle must be qualified for each host. The `your-app` sample explicitly says its current module list is compile-time until dynamic `ModuleLoader` integration lands.

Therefore, distinguish:

- **Manifest and graph code exists** from **full discovery enabled in the application's boot path**.
- **WASM runtime exists** from **all production module capabilities being sandboxed and qualified**.
- **Runtime generation/activation infrastructure exists** from **every app route and worker swapping to new code without rebuilding the host**.

## 10.7 Module author workflow

1. Define a narrow domain boundary and operation contracts.
2. Generate or author module scaffolding.
3. Add `module.toml` with identity, version, dependencies, exported capabilities and allowed permissions.
4. Implement guest entry points using the SDK, or implement an in-process module where appropriate.
5. Avoid direct network/filesystem/database access from guest code; request host-backed capabilities.
6. Add unit tests for domain logic and conformance tests for manifest and ABI behavior.
7. Build the WASM artifact for the pinned target and update the reviewed sidecar/index together.
8. Verify manifest drift, artifact digest, compatibility and signing.
9. Stage activation and test rollback before serving production traffic.
10. Keep module ownership, support window, revocation and data migration policy documented.

## 10.8 Related examples

- `examples/app-appointments/`
- `examples/app-orders/`
- `examples/app-oauth2/`
- `examples/app-echo/`
- `examples/app-counter/`
- `examples/eghil-example-reference/`
- `tooling/eghil-module-marker/`

Use each example's `module.toml`, source and tests as the actual implementation reference. Check artifact presence/freshness before using checked-in WASM files.
