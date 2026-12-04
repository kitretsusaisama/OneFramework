# RF15 — Identity, Tenant and Policy Enforcement

**Status:** the serving trust-construction gap is closed for its named criterion
(RF15-001); binding the fuller claim set, verifier-instance admission and the
live RLS lanes remain open. RF15-003 is analysed below and remains OPEN_SECURITY
for a concrete, non-test reason.

## Existing security chain

The documented path is verified principal/context → tenant and membership validation → scope → ownership → capability policy → operation engine → adapter-level tenant controls. `crates/runtime/src/serving/mod.rs` accepts a `VerifiedPrincipal` and derives tenant/principal/capabilities for `ServingContext`; route-level capability checks happen before handler invocation. `platform/keel-context/src/attestation.rs` has `VerifiedExecutionContext`, an opaque wrapper created by `ContextVerifier`, with verifier-instance binding and an expiring verified-host origin. PostgreSQL RLS and explicit adapter tenant filters provide storage-side checks.

## Closed 2026-12-04 — opaque verified principal (RF15-001)

`crates/runtime::serving::VerifiedPrincipal` is no longer publicly constructible.
It has **private fields**, no `pub` constructor and no `From` impl; the only way
to hold one is to receive it from a `PrincipalIssuer`, whose seal (`Arc<()>`,
private) is created only inside `ServingPlane` and handed to the
`PrincipalResolver` at ingress. A caller with the API can therefore no longer
assemble tenant or capability claims. Commit `c0f29d6` ("feat(RF15): make the
verified principal unforgeable").

The named security test now exists: two doctests on `VerifiedPrincipal`
(`serving/mod.rs`) — a positive control that compiles against the real type and
its accessors, and a `compile_fail` twin that tries to build the struct from its
parts. Non-vacuity was verified mechanically (strip the marker → hard-fails with
`E0451: fields … are private` while the control still compiles), so the guard
fails only for the intended reason.

Executed 2026-12-04 in this worktree:
`cargo test -p runtime --doc` → **4 passed; 0 failed**
(`serving::VerifiedPrincipal` positive control + `compile_fail` twin, and the
`ServingContext` pair). Matrix row RF15-001 is marked PASS against this run.

Residual, not closed: `ServingPlane::principal_issuer()` is still `pub`, and
`PrincipalIssuer::issue` is `pub` — so any caller that already has a `&ServingPlane`
can still mint a principal, bypassing credential verification. The accepted
follow-up is to demote `principal_issuer()` to `pub(crate)` (the HTTP bridge
already holds `&ServingPlane`) and route the four direct-mint integration tests
through a resolver. That is a visibility change with external test-crate
fallout, tracked separately from RF15-001.

## RF15-003 stays OPEN — and why it is not a test away

Row RF15-003 asks that a revoked or expired verified context be rejected at
ingress *and* execution. The verification half exists and is pinned:
`keel-context::ContextVerifier::verify_at` refuses expired, revoked,
wrong-audience, future-dated and oversized claim sets
(`attestation.rs:547-620`, tests `expired_attestation_is_rejected`,
`revoked_and_wrong_audience_keys_are_not_accepted`,
`future_issued_context_is_rejected_beyond_clock_skew`).

The *serving* half has nothing to reject. `ServingPlane::handle`
(`crates/runtime/src/serving/mod.rs:595-647`) consumes
`request.principal: Option<VerifiedPrincipal>` and checks only the route
capability; `VerifiedPrincipal` carries tenant, principal and capability set — no
expiry, no issuer identity, no revocation handle. So an already-minted principal
is valid forever, and no test can make the plane reject an expired one because the
plane never learns that it expired.

Closing this needs a type change, not a matrix flip: carry the verified context's
expiry (and issuer/nonce, for revocation) into `VerifiedPrincipal`, mint it from
the verified envelope, and re-check at admission. That is a design decision about
the serving trust boundary and is deliberately not made here. `crates/runtime`
already depends on `keel-context`, so the wiring itself is not blocked — the
carried fields are the open question.

## Required integration

1. Replace public forgeable principal construction with an opaque verified ingress capability issued only by the authentication/context-verification boundary.
2. Bind principal, actor, tenant, membership, credential abilities, authorization revision, scope, policy revision, audience, expiry and generation.
3. Check verifier-instance/trust-root identity at serving admission; refuse expired or revoked contexts.
4. Ensure every alternate ingress (HTTP, job, MCP, internal call, WASM host import) re-enters the same authority chain.
5. Set database role and tenant context transaction-locally; prove SQL injection cannot choose a different tenant or role.
6. Test RLS policy under the real restricted runtime role, not a superuser/owner session.

## Acceptance

No public API can fabricate a trusted serving principal. Tenant identity comes only from a validated proof; capability sets are derived/intersected by authorization; every SQL transaction is tenant-bound; unset or malicious tenant context denies by default; cross-tenant probes fail on PostgreSQL and MySQL.
