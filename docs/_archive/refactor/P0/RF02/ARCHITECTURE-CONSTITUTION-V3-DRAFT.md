# KELSON Architecture Constitution v3 — P0 Draft

**Status: PROPOSED / NOT RATIFIED**  
**Supersedes:** none. This draft extends and consolidates the existing v2 draft; v2 remains the current checked-in authority until a formal decision ratifies a replacement.

## 1. Product and packaging decision

KELSON is one application framework with a monolithic-by-default deployment model. The supported application-facing dependency is `framework/keel` (package `keel`, library `keel_framework`). A generated application must not need to name internal `platform/keel-*` packages directly.

This is a single public package contract, not a requirement to merge all implementation code into one Cargo crate. Internal crates remain permissible where they establish meaningful compile-time, security, ownership, testing or infrastructure boundaries.

## 2. Monolith decision

The default application is composed and deployed as one logical application with one composition root, one configuration authority, one application lifecycle, one runtime plan and one release identity. Internal modules communicate through in-process contracts by default. External databases, caches, brokers, object stores and key services remain adapters.

Distributed workers, fleet control and multi-host serving are optional deployment modes. They must reuse the same capability contracts and preserve durable transaction, identity, fencing and audit semantics. They are not a reason to turn every internal capability into a network service.

## 3. Authority boundaries

- Kernel: stable, low-level trusted types and contracts only.
- Application composition: discovers, validates and compiles application declarations into an immutable plan.
- Application host: owns provider lifecycle boot, readiness, drain and shutdown for one host process.
- Operation engine: executes application commands/queries/units under the verified execution context.
- Serving runtime: owns request routing/serving and per-operation generation pinning where its contract applies.
- Runtime control: authorizes, coordinates and durably records activation/fencing; it does not become the serving runtime's mutable in-process service locator.
- Adapters: implement infrastructure ports; they do not own business policy.
- Public facade: re-exports supported contracts and composes the boot path; it does not fork capability implementations.

These are logical authorities. They may be implemented in more than one package only when each package has a distinct bounded responsibility and a tested contract.

## 4. Core invariants

1. One accountable owner per capability.
2. No unreviewed direct dependency edge.
3. One public application entry point.
4. No duplicate application lifecycle or generation authority.
5. Composition is explicit and deterministic.
6. Untrusted input cannot manufacture principal, tenant, policy or capability context.
7. Security-sensitive failures are fail-closed.
8. Durable transitions define idempotency, fencing, retries, recovery and audit.
9. Database transactions and outbox/inbox semantics are explicit.
10. The control plane and serving plane have separate authorities.
11. No package is removed until consumers, behavior, schemas, tests and rollback are proven.
12. Evidence states distinguish static checks, compile checks, runtime tests and production qualification.

## 5. Package and dependency governance

Retain the nine root umbrella packages as candidate integration boundaries pending package-by-package review. They are not automatically canonical merely because the root manifest calls them canonical. The 79-member workspace and 100 parsed manifests must remain fully accounted for, including excluded fixtures and templates.

A package disposition is a proposal until it has an accountable owner, reviewer, ADR reference, timestamp and evidence. `REVIEW_REQUIRED` remains the correct state when evidence is incomplete.

The exact dependency allowlist is not modified by this draft. All 22 current KF01 edge findings remain blockers until each edge is explicitly reviewed and approved or removed through a tested migration.

## 6. Public API and compatibility

The public facade is the supported application boundary. Internal crate APIs are not automatically stable. Public API additions require registry entries, compatibility tests and a migration policy. Generated consumer projects must compile using only the facade plus explicitly documented third-party dependencies if any remain.

## 7. Required ADRs before ratification

- ADR-P0-01: public facade and monolithic application model.
- ADR-P0-02: package disposition and ownership.
- ADR-P0-03: kernel versus legacy foundation ownership.
- ADR-P0-04: application composition and host lifecycle authority.
- ADR-P0-05: operation engine versus serving runtime authority.
- ADR-P0-06: generation activation and control-plane boundary.
- ADR-P0-07: dependency exception disposition.
- ADR-P0-08: compatibility and package retirement.

## 8. Ratification record

No ratification is claimed. The approving body, decision owners, approver identities, decision timestamp and recorded vote must be supplied by the project's authorized maintainers. An automated assistant cannot invent that authority or self-approve package owners.
