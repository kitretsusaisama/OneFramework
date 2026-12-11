# KF06 Saga Compensation Runner Runbook

## Before enabling a compensation worker

1. Register all compensation handlers against exact immutable definition references and digest.
2. Ensure each source workflow step has the expected `compensation_handler_key`.
3. Confirm handler implementations send `EffectId` as provider idempotency key.
4. Review each local resource mutation and verify it checks the workflow lease and KF05 resource-specific fence in the same transaction as the mutation.
5. Configure bounded concurrency and lease TTL; ensure database capacity supports concurrent heartbeat and handler transactions.
6. Do not advertise readiness while any required handler binding is missing.

## Worker behavior

- A runner invocation attempts one reverse-ordinal compensation.
- `Intent` and `RetryableFailure` are eligible for durable start, subject to database ordering.
- `Running`, `PermanentFailure` and `Indeterminate` are never automatically replayed.
- A failed heartbeat cancels the handler task and leaves its row in `Running` for provider/resource reconciliation.
- A timeout or panic commits `Indeterminate` only if the current lease remains valid. If the lease was lost, the row remains `Running`.
- Retryable outcomes must prove non-acceptance and are scheduled using bounded deterministic backoff.
- A successful outcome emits the next-compensation wake-up through KF04 transactional outbox in the same database transaction.

## Reconciliation

For `Running` or `Indeterminate`:

1. Stop automatic dispatch for the affected instance if required by the incident.
2. Read the exact effect ID and request digest.
3. Query the external provider or protected resource using that stable identity.
4. Compare the provider/resource result with the intended compensation payload.
5. Do not edit SQL rows directly and do not replay the handler.
6. Use the future CONT-05-04 dual-control repair operation to record an audited decision.

## Lock order

Protected database handlers must follow:

`workflow execution lease -> KF05 resource-specific authority/fence -> business domain rows`.

The workflow lease generation is instance-scoped; never use it as the only fence for a resource shared by different workflows. The resource fence validation must be performed in the same transaction as the protected mutation.

## Current limitations

CONT-05-02 source candidate does not mean the runner is mounted into `eghil-host-worker`, and it does not mean every application repository has been instrumented. Rust and live PostgreSQL/MySQL qualification have not been run in the current environment. See `docs/engineering/KF06_CONT05_02_QUALIFICATION.md`.
