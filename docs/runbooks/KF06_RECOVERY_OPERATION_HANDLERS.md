# KF06 recovery operation handlers — operator runbook

## Readiness gate

Do not enable this service in production based on source inspection alone. The KF13.01 follow-on now includes PostgreSQL/MySQL atomic operation commit adapters and host registration of their governance, execution, source and commit storage ports, but native Rust and live database qualification are still pending. Production recovery-policy authorization, worker authentication, provider replay, evidence verification and heartbeat/cancellation must be explicitly bound by the application. A handler binding missing for an exact immutable definition must fail readiness; do not fall back to a similarly named handler or latest definition.

## Safety rules

- Approved is not execution authority; an approved action must still be claimed by an authenticated, policy-authorized worker. Reauthorize the claimed worker under the pinned policy version.
- The host must supervise execution heartbeat and cancel work on lease loss. Never treat process-local cancellation as proof that an external provider did not accept a request.
- Reuse the exact source attempt, effect ID, request digest and provider idempotency key. A timeout or lost acknowledgement is `Indeterminate`; do not mint a fresh key or blindly replay.
- Quarantine release requires an exact `Indeterminate` attempt plus authoritative evidence. `Quarantined` is terminal in the generic state machine; do not weaken global transition rules to enable operator recovery.
- Definition migration must use exact from/to immutable references and approved mapping/dry-run proof digests.
- Every protected mutation must use a separate resource-specific KF05 fence in the same SQL transaction as the mutation. The workflow attempt/step/definition lock identity is not a substitute for the actual shared business-entity resource ID.
- Never commit a domain mutation without its workflow event, KF04 outbox intent, audit entry and execution/attempt settlement in the same transaction.
- Never call a provider, handler, verifier or other network service while holding the final SQL commit transaction.

## Operator response to an uncertain result

Keep the attempt quarantined. Gather authoritative provider evidence through the approved evidence system; reconcile using the original effect identity. If acceptance cannot be proven, retain `Indeterminate` and escalate. Do not release or replay based only on a log line, worker timeout or operator assertion.

## Required next gate

Use CONT-05-04-02-02-02 only after both SQL adapters implement the atomic commit port and pass native, live DB, stale-fence, lost-ack, duplicate-command, rollback and multi-worker race tests.
