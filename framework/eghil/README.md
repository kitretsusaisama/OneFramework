# `eghil` — public KEEL framework facade

This package is the intended application-facing facade. Its source re-exports public framework modules and exposes the `Eghil` / `Eghil` application builder. It is designed to keep ordinary applications from depending directly on internal platform implementation crates.

## Public surface

The facade currently re-exports application-host types, configuration, execution context, lifecycle/provider contracts, HTTP primitives, identity, policy, registry/plan types, jobs, events, storage, search, sessions, tenancy, views and WASM. The optional `experimental-ai` feature exposes the AI-related crates; the `realtime` feature forwards the view layer's live transport feature. Default features are empty.

The exact export set is defined by `src/lib.rs` and the API registry at `platform/eghil-contracts/api-registry.toml`. The facade should remain a re-export boundary rather than becoming a second implementation of platform behavior.

## Builder entry point

The source currently defines:

- `Eghil::application(name)` and `Eghil::app(name)`;
- configuration path or programmatic configuration methods;
- module-directory selection;
- provider registration;
- route/router registration;
- `prepare`, `run` and shutdown-aware execution methods.

Treat the builder as an evolving API until the public boot path has passed the application-composition and lifecycle acceptance gates. The P0 source change now wires `discover_modules(application_root)` into `prepare()`, calls the canonical registry discovery and graph compiler, and refuses malformed/conflicting manifests. Four Rust facade regression tests cover discovery, missing roots, malformed manifests and conflicting duplicate declarations; two registry tests reject module-directory and route-file symlink escapes. All six require execution with the pinned Rust toolchain before runtime qualification can be claimed.

## Dependency boundary

The facade intentionally omits concrete database engines and operator-only integrity/telemetry internals. Applications should select concrete infrastructure through the adapter and composition mechanisms rather than taking direct dependencies on implementation crates.

## Validation

From the workspace root, after KF-00 repository integrity is clear:

```bash
cargo check -p eghil --all-targets
cargo test -p eghil
cargo doc -p eghil --no-deps
```

These commands have not been run in the current documentation environment because Cargo/rustc are unavailable. The current KF-00 preflight confirms that `crates/build` is present and the repository structure has no KF-00 blockers; this does not substitute for compilation, tests or rustdoc generation. The application builder's module-discovery code path has been wired in source, but the new Rust regression tests have not yet been run in this environment.
