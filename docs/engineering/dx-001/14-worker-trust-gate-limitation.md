---
doc_id: EGHIL-QA-009
title: Worker Dispatch Trust Gate — Restored Seam
document_type: implementation-report
domain: engineering
status: DRAFT
version: 2.0.0

owner: QA/engineering
reviewers: []

audience:
  - engineering
  - operations

classification: internal
review_cycle: on-change

created: 2026-12-11
updated: 2026-12-11

related_adrs: []
related_specs: []
related_packages:
  - eghil-host-worker
  - eghil-jobs
related_requirements: []
related_evidence:
  - examples/eghil-host-worker/src/main.rs
  - platform/eghil-jobs/src/claim_broker.rs
  - platform/eghil-jobs/src/panic_boundary.rs
implementation_status: IMPLEMENTED
---

# Worker Dispatch Trust Gate — Restored Seam

## Summary

`cargo test -p eghil-host-worker --bin eghil-worker` is **green: 30 passed, 0
failed**. Six tests in that binary had been failing because the dispatch path
refused every claim unconditionally. This record explains why they failed, what
was restored, and what is still genuinely absent.

## What was wrong

`DispatchCtx::once` bound the handler and then never called it:

```rust
Some(_handler) => {
    // ... Refuse execution until that trust path is provisioned.
    Err(AppError::denied(
        "job execution is disabled: authenticated JobClaimBroker bootstrap is not configured",
    ))
}
```

An earlier commit, `fix(worker): refuse untrusted dispatch before claiming`,
had this right: a `DispatchCtx.authenticator: Option<Arc<dyn
WorkerAuthenticator>>` field and an `ensure_dispatch_trust()` that returned
`Err` only when the field was `None`, checked **before** `claim`. A later
refactor collapsed that into the unconditional `Err` above and dropped the
field — leaving the decision untestable and, worse, returning the refusal from
*inside* the handler match, i.e. after the claim had already cost an attempt.

## What was restored

1. **The seam.** `DispatchCtx` carries
   `authenticator: Option<Arc<dyn WorkerAuthenticator>>` again, and
   `once()` calls `ensure_dispatch_trust()` before `claim()`. The trait already
   existed in `eghil_jobs::claim_broker`; nothing new was designed.
2. **Fail-closed production.** `main` passes `authenticator: None`, so the
   shipped binary still refuses every claim with the same message. No
   runner-side signing fallback was introduced.
3. **A permissive test double** (`permissive_test_authenticator`) used only by
   the test harness, so the dispatch *mechanics* — migration ordering,
   unique-lock skipping, rate-limit hold, middleware composition, context
   isolation — can be exercised independently of how a credential is verified.
   The credential path has its own coverage in `eghil_jobs::claim_broker` and
   `engine_parity`.
4. **A panic boundary.** Two further tests (`a_panicking_job_handler_does_not_
   take_the_worker_down`, `a_panicking_handler_does_not_consume_the_next_jobs_
   attempt`) exposed a real gap: once handlers actually ran, a handler panic
   unwound the dispatch task. `eghil_jobs::panic_boundary` (F-25) now turns a
   panic into a failed *attempt* with the constant
   `PANIC_FAILURE` message — the payload is never stored, because it can carry
   a secret and the job row is admin-visible.
5. **A mail validation bug.** `chain_mail_adapts_the_failover_chain` had its own
   cause, unrelated to the gate: `MailChain::send_mailable` skipped
   `mail.validate()`, so an empty recipient list reached the transport. It now
   validates before selecting a mailer, matching the `send` path.

## What is still genuinely absent

The `WorkerAuthenticator` implementation the production binary would need: an
Ed25519 worker-token trust root. That work exists on a divergent branch as
commit `3effed8` (`trust.rs`, ~513 lines, plus broker changes), which shares no
history with this tree. Until it is landed by a human with review, production
keeps refusing claims — which is the correct behaviour, and now the *only*
thing standing between this host and execution.

## Acceptance

- `cargo test -p eghil-host-worker --bin eghil-worker` → 30 passed, 0 failed.
- `cargo test --workspace` → 4,030 passed, 0 failed, exit 0.
- The production gate is still fail-closed and still tested: `p8_dispatch`
  passes the double, `main` passes `None`.
