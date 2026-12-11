# EGHIL Architecture Constitution v2.0 — Draft for Review

**Status:** Draft; not ratified  
**Scope:** All active Cargo workspace packages, excluded consumer/fixture projects, generated applications, platform services, adapters, runtime hosts, control-plane tools and release artifacts.  
**Authority:** This document defines architecture governance. It does not override Rust compiler semantics, Cargo manifests, signed release policy, or security-specific contracts.

## 1. Purpose and decision hierarchy

EGHIL is a Rust application framework and enterprise platform. The architecture must make the normal application lifecycle composable through one supported facade while preserving explicit lower-level ports, adapters, runtime and control-plane boundaries.

The repository has multiple implementation strata (`crates/*`, `platform/eghil-*`, `framework/eghil`, tooling and conformance). Co-location, naming, comments, README claims, lockfile entries and historic acceptance matrices do not establish canonical ownership.

The following authority hierarchy applies:

1. **Source manifests and executable source** establish what is present and what is compiled.
2. `Cargo.toml` workspace membership and `deps-policy.toml` establish the current build graph and reviewed direct dependency allowlists.
3. `automation/eghil-analyzer` is the current implementation of topology-class dependency posture. KF-01's Python preflight supplements it; it does not duplicate its class matrix.
4. `platform/eghil-contracts/api-registry.toml` governs declared API governance metadata, subject to verification against actual exports.
5. The KF-01 package registry records ownership and disposition decisions. A registry row is not itself proof that the named implementation works.
6. Historical P00/P02 registers are evidence leads. They must be reconciled against the current source before closure.
7. CI reports and acceptance evidence establish only the checks they actually executed.

## 2. Architecture principles

### A-01 — One accountable owner per capability

Every active package and cross-cutting capability must have one accountable owner, one canonical implementation, and a documented lifecycle. A facade may delegate; it may not create a second behaviorally divergent implementation.

### A-02 — Dependencies point toward stable policy

Domain and application policy must depend on contracts/ports, not concrete infrastructure. Adapters implement outward-facing ports. A dependency inversion exception requires an ADR, an owner, a migration plan, an expiry milestone and automated enforcement.

### A-03 — Composition is explicit

The application composition root is the only normal place where configuration, providers, modules, adapters and runtime services are assembled. Lower-level libraries must not discover global services or silently mutate application authority.

### A-04 — Runtime and control-plane authority are separate

The serving/data plane executes an immutable, validated runtime plan. The control plane authorizes and coordinates candidate activation. Neither plane may mutate the other's authoritative state through undocumented imports or shared mutable maps.

### A-05 — State transitions are observable and recoverable

Boot, readiness, shutdown, module installation, activation, rollout, rollback, outbox dispatch, migration and resource retirement require explicit state machines. Each transition must define preconditions, durable state where needed, owner, retry semantics, compensation and observable evidence.

### A-06 — Security context is derived from trusted boundaries

Untrusted inputs, deserialized structs, headers and request hints do not become authoritative principal, tenant, policy, capability or plane identity without a trusted verification step. Internal APIs must make trust provenance explicit.

### A-07 — Public API is smaller than the implementation graph

The public facade exports only supported and version-governed APIs. Internal registries, operator internals, concrete database engines and implementation-specific state remain internal unless separately approved.

### A-08 — Architecture rules are executable

Package ownership, exact dependency allowlists, topology classes, public API stability, compatibility, unsafe-code inventory and security exceptions must be checked by tools in CI. Prose-only rules are insufficient.

### A-09 — Migration is evidence-driven

Do not delete or merge a package because a spreadsheet says it is duplicated. First identify consumers, feature gates, API surface, tests, runtime wiring, data contracts and release users. Migrate consumers, prove behavioral equivalence, then deprecate and remove.

### A-10 — Claims are scoped to evidence

`PASS`, `BLOCKED`, `FAIL`, `NOT_RUN`, `NOT_ASSESSED` and `DEFERRED` are different states. Static inventory cannot prove runtime behavior, performance, security certification, multi-process safety or production readiness.

## 3. Logical architecture views

### 3.1 Context view

External actors include application developers, application operators, end users, infrastructure operators, release authorities, adapter providers and AI/tool consumers. Applications consume the public `framework/eghil` facade where supported. Operators use CLI/xtask/control tooling. End users interact through transport adapters.

### 3.2 Workspace/container view

The current source contains:

- `framework/eghil`: public application-facing facade;
- `crates/kernel`, `runtime`, `application`, `platform-services`, `adapters`, `control`, `release`, `testkit`: umbrella and legacy integration strata;
- `platform/eghil-*`: granular capability implementations and contracts;
- `tooling/`, `automation/`, `xtask/`: developer, analysis and operator tools;
- `conformance/`: executable architecture and compatibility checks;
- `examples/`, excluded fixture workspaces and `your-app/`: consumers and proof fixtures.

This is a source topology, not a statement that every path is canonical or fully integrated.

### 3.3 Component/dependency view

Each package has a topology class in `deps-policy.toml`. The exact direct dependency allowlist is package-specific. The class matrix is implemented in `automation/eghil-analyzer/src/lib.rs` and must remain the class-matrix authority until an ADR migrates it to a shared declarative source consumed by both Rust and pre-Cargo tooling.

No new package or direct internal dependency may enter the active graph without a package-policy entry and an ownership-registry row.

### 3.4 Data and persistence view

Business state, transaction boundaries, idempotency records, outbox/inbox state, schema versions and audit evidence require one explicit authoritative store contract per capability. Database engines and their RLS semantics are adapter-specific. PostgreSQL and MySQL guarantees must not be described as equivalent unless a common conformance suite proves the same security property.

### 3.5 Security/trust-boundary view

Trust boundaries include external ingress, identity verification, tenant resolution, application authorization, adapter/database credentials, extension/WASM host calls, AI tools, release signing, artifact installation and control-plane approval. Every crossing requires a typed contract, least privilege, input bounds, auditability and a failure-closed policy where security is involved.

### 3.6 Runtime/control-plane view

The serving plane holds immutable generation snapshots and pins one generation for an operation's lifetime. The control plane verifies and approves candidates, coordinates activation and reconciles state. A distributed activation protocol must define its durable commit point, fencing token, idempotency, crash recovery and rollback semantics.

### 3.7 Deployment/operations view

Deployment packages, toolchain versions, database versions, feature sets, WASM targets, release signatures, SBOM/provenance and operational dependencies are explicit compatibility dimensions. A deployment is not qualified solely because a local binary compiles.

### 3.8 Quality view

Quality attributes are measured independently: correctness, security, resilience, maintainability, portability, compatibility, observability, performance, resource efficiency and developer productivity. A weighted quality score must never average away a critical security or correctness failure.

## 4. Package disposition vocabulary

Each package must receive exactly one reviewed disposition:

- `CANONICAL`: authoritative implementation for a bounded capability;
- `FACADE`: stable public surface that delegates to canonical packages;
- `ADAPTER`: infrastructure-specific implementation of an approved port;
- `MIGRATION_BRIDGE`: temporary compatibility layer with expiry;
- `TEST_FIXTURE`: intentionally isolated test/compile/runtime fixture;
- `EXAMPLE`: illustrative or reference consumer;
- `DEPRECATED`: still supported during an announced migration window;
- `DELETE_CANDIDATE`: removal proposed but not approved;
- `REVIEW_REQUIRED`: no disposition decision has been made.

A package's Cargo topology class and its disposition are separate fields. A class does not imply canonicality.

## 5. Dependency governance

1. `deps-policy.toml` remains the exact shipped-dependency allowlist.
2. `automation/eghil-analyzer` remains the topology-class policy implementation.
3. `scripts/kf01_architecture_guard.py` validates package registry coverage, manifest-to-policy reconciliation, missing path targets, ownership status, historical finding coverage, transition exception coverage and dependency graph output before Cargo can run.
4. All transitional edges must be recorded with source evidence, owner, approval, expiry phase, migration action and removal test.
5. An exception without owner, expiry or approval is review-required and cannot be represented as an approved architectural state.
6. Dev-dependencies are not shipped dependencies but remain subject to class posture and test-graph review.
7. Cycles in the shipped internal dependency graph are forbidden.

## 6. Public API governance

Every supported public API must have a stable ID, owning package, surface (`facade` or `workspace`), stability level, introduced version, deprecation policy, compatibility tests and migration guidance. Re-exports do not transfer implementation ownership. Optional features must be checked for accidental activation and dependency leakage.

## 7. ADR and change-control requirements

A material architecture change requires an ADR before implementation. The ADR must record: context, decision drivers, options, chosen decision, rejected alternatives, consequences, package/API impact, dependency graph impact, threat impact, data/schema impact, migration, rollout, rollback, observability, tests and owner approvals.

Changes that affect tenant authority, execution authority, cryptographic verification, durable state, module ABI, generation activation or public API stability require security and compatibility review in addition to package-owner review.

## 8. Transitional architecture policy

The duplicate/disconnected/orphan findings from P00 and P02 are imported as review items, not accepted as current truth. Each must be revalidated from current source. The 16 historical adapter-to-platform dependency findings are preserved as transitional exceptions because the current `deps-policy.toml` explicitly allowlists their package edges while the P02 register labels them transitional. They are not considered approved until an accountable owner and expiry are recorded.

The historical P00 finding that 49 crates were outside the active graph must be re-evaluated: the current source scan found 0 package manifests outside both `workspace.members` and `workspace.exclude`, with 20 explicit exclusions and one missing declared member (`crates/build`). This is static repository evidence only, not Cargo metadata proof.

## 9. Ratification and versioning

This constitution is `DRAFT`. It becomes authoritative only after the architecture board records acceptance, assigns package owners, approves the package dispositions and confirms the dependency policy. Ratification must not be inferred from a traceability CSV row or from this document being present in the repository.
