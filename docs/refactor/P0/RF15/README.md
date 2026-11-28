# RF15 — Identity, Tenant and Policy Enforcement

**Status:** security path mapped; a serving trust-construction gap remains.

## Existing security chain

The documented path is verified principal/context → tenant and membership validation → scope → ownership → capability policy → operation engine → adapter-level tenant controls. `crates/runtime/src/serving/mod.rs` accepts a `VerifiedPrincipal` and derives tenant/principal/capabilities for `ServingContext`; route-level capability checks happen before handler invocation. `platform/keel-context/src/attestation.rs` has `VerifiedExecutionContext`, an opaque wrapper created by `ContextVerifier`, with verifier-instance binding and an expiring verified-host origin. PostgreSQL RLS and explicit adapter tenant filters provide storage-side checks.

## Critical gap

`crates/runtime::serving::VerifiedPrincipal` is publicly constructible: it is a public struct with public fields and public `new`/`with_capability` constructors. It is therefore an asserted trust projection, not proof that the identity, membership or capability claims passed `ContextVerifier` or another authentication authority. The serving source comments assign verification to the resolver, but the type itself cannot enforce that obligation. A caller with access to the API can construct tenant and capability claims directly.

## Required integration

1. Replace public forgeable principal construction with an opaque verified ingress capability issued only by the authentication/context-verification boundary.
2. Bind principal, actor, tenant, membership, credential abilities, authorization revision, scope, policy revision, audience, expiry and generation.
3. Check verifier-instance/trust-root identity at serving admission; refuse expired or revoked contexts.
4. Ensure every alternate ingress (HTTP, job, MCP, internal call, WASM host import) re-enters the same authority chain.
5. Set database role and tenant context transaction-locally; prove SQL injection cannot choose a different tenant or role.
6. Test RLS policy under the real restricted runtime role, not a superuser/owner session.

## Acceptance

No public API can fabricate a trusted serving principal. Tenant identity comes only from a validated proof; capability sets are derived/intersected by authorization; every SQL transaction is tenant-bound; unset or malicious tenant context denies by default; cross-tenant probes fail on PostgreSQL and MySQL.
