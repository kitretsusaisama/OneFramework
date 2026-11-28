# KF06 Saga Compensation Runbook

## Operator rule

**Do not replay a compensation record in `Running` or `Indeterminate` state.** The external effect may already have been accepted. Reconcile the provider/resource by the stable `EffectId` and its recorded request digest before authorizing any repair action.

## States

- `Intent`: persisted plan item, no handler invocation has been admitted.
- `Running`: `mark_running` committed before handler execution. If a worker disappears, treat the outcome as uncertain.
- `Succeeded`: external compensation reported accepted and its outcome event committed.
- `RetryableFailure`: handler proved the operation was not accepted; a delayed workflow wake-up was atomically committed. A `Succeeded` outcome may also enqueue the next reverse-ordinal compensation.
- `PermanentFailure`: proven not accepted but no automatic retry; require operator assessment.
- `Indeterminate`: acceptance cannot be proven; require external reconciliation. Never blind-retry.

## Ordered execution

The database only admits a compensation whose lower `reverse_ordinal` predecessors have all succeeded. A false return from `mark_running` is a no-op admission result; it must not invoke the external handler. Do not bypass the database order check in application code.

## Recovery checklist

1. Read the instance and compensation record using the exact platform/tenant scope.
2. Verify the active workflow lease and fence generation.
3. For `Running`/`Indeterminate`, query the external provider/resource using the stable effect identity and request digest.
4. Record an audited reconciliation decision using the future CONT-05-04 operator-repair contract; do not directly edit SQL rows.
5. For `RetryableFailure`, confirm its durable wake-up exists and is due before permitting a retry.
6. Inspect append-only `workflow.compensation.*` events after every action.
7. If order, payload digest, scope or lease evidence is inconsistent, stop and quarantine the instance.

## Current scope limitations

CONT-05-01 provides durable fenced lifecycle primitives. The orchestrating handler registry/runner, resource-side fencing adapters, approval expiry operations, timer/deadline sweeps and audited operator repair are subsequent work. Live PostgreSQL/MySQL and multi-process execution qualification has not been performed.
