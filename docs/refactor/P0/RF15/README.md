# RF15 — Identity, Tenant and Policy Enforcement

**Status:** the serving trust-construction gap is closed for its named criteria
(RF15-001 forging, RF15-003 expiry/revocation at dispatch); binding the fuller
claim set, verifier-instance admission and the live RLS lanes remain open.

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

## Closed 2026-12-05 — expired and revoked context refused at dispatch (RF15-003)

Row RF15-003 asks that a revoked or expired verified context be rejected at
ingress *and* execution. The verification half already existed and was pinned:
`keel-context::ContextVerifier::verify_at` refuses expired, revoked,
wrong-audience, future-dated and oversized claim sets
(`attestation.rs:547-620`, tests `expired_attestation_is_rejected`,
`revoked_and_wrong_audience_keys_are_not_accepted`,
`future_issued_context_is_rejected_beyond_clock_skew`).

The serving half was empty, for a concrete reason — not a missing test.
`ServingPlane::handle` consumed `request.principal: Option<VerifiedPrincipal>`
and checked only the route capability; `VerifiedPrincipal` carried tenant,
principal and capability set — no expiry, no revocation handle — so an
already-minted principal was valid forever and no test could make the plane
reject an expired one. The row's own note said exactly that: *"Needs
expiry/identity in the principal, not a test."*

`VerifiedPrincipal` now carries both bounds, stamped by the `PrincipalIssuer`
at mint time:

- `expires_at: Deadline` — a monotonic deadline (`Deadline::from_timeout`), so a
  wall-clock change cannot extend or expire a credential;
- `epoch: u64` — the issuer's revocation epoch, read atomically at mint.

`ServingPlane::handle` re-checks both **before route selection**, so an expired
or revoked credential cannot reach even an unauthenticated route's handler. An
epoch mismatch is refused with `ERR_PRINCIPAL_REVOKED`; an elapsed window with
`ERR_PRINCIPAL_EXPIRED` (both `AUTH_UNAUTHENTICATED` / `Authentication`).
`ServingPlane::revoke_principals()` bumps the epoch, invalidating every
credential already in hand while newly resolved ones are minted under the new
epoch and stay valid. `with_principal_ttl(Duration)` sets the window
(default 300 s).

Two deliberate scoping choices:

- The kernel primitives are used natively rather than wiring `keel-context` in,
  because `keel-context` is a **dev-dependency** of `crates/runtime` — the lib
  cannot see `VerifiedExecutionContext`.
- This is the **in-process** half of revocation. Durable revocation still lives
  with the token/context stores; a process restart resets the epoch.

Because both bounds are stamped inside `PrincipalIssuer::issue`, all six
`PrincipalResolver` implementations and every existing `issue(...)` call site
compile and behave unchanged (300 s TTL, epoch 0) — no caller was edited.

The named proof is `serving::ingress_ordering_tests::an_expired_or_revoked_principal_never_reaches_its_handler`
(`crates/runtime/src/serving/mod.rs`), which on a real plane asserts: a
zero-TTL principal is refused with `ERR_PRINCIPAL_EXPIRED` and the handler never
runs; a live credential is served (positive control); after
`revoke_principals()` the already-held credential is refused with
`ERR_PRINCIPAL_REVOKED` while a freshly issued one is accepted again.

Executed 2026-12-05 in this worktree:
`cargo test -p runtime --lib serving::` → **10 passed; 0 failed**;
`cargo test -p runtime` → every suite plus **4 doctests** green (including the
extended `compile_fail`). Matrix row RF15-003 is marked PASS against this run.

## Required integration

1. [x] Replace public forgeable principal construction with an opaque verified ingress capability issued only by the authentication/context-verification boundary.
2. Bind principal, actor, tenant, membership, credential abilities, authorization revision, scope, policy revision, audience, expiry and generation.
3. Check verifier-instance/trust-root identity at serving admission; refuse expired or revoked contexts. — *Expiry and revocation are refused at dispatch (RF15-003); verifier-instance/trust-root identity is still carried, not checked.*
4. Ensure every alternate ingress (HTTP, job, MCP, internal call, WASM host import) re-enters the same authority chain.
5. Set database role and tenant context transaction-locally; prove SQL injection cannot choose a different tenant or role.
6. Test RLS policy under the real restricted runtime role, not a superuser/owner session.

## Acceptance

No public API can fabricate a trusted serving principal. Tenant identity comes only from a validated proof; capability sets are derived/intersected by authorization; every SQL transaction is tenant-bound; unset or malicious tenant context denies by default; cross-tenant probes fail on PostgreSQL and MySQL.
