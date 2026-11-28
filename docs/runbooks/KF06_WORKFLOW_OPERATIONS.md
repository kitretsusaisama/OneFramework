# KF06 Workflow Operations — Initial Safety Runbook

This runbook describes only the CONT-01 process-local reference engine. It is not a production workflow runbook.

## Current behavior

- A second in-process runner for an actively running instance is rejected.
- A future cancelled or panicked while a step/compensation may be active leaves the reference instance in `Quarantined`.
- An instance in `WaitingForApproval` cannot be executed until the approval API records a principal string.
- An instance in `Waiting` resumes only when a due timestamp exists and has elapsed.
- A terminal instance cannot be re-run.

## Operator response

1. Do not manually change `Quarantined` to `Running`.
2. Identify any external step effect that may have occurred before the interruption.
3. Query the external system using the step's business idempotency identity.
4. Record whether the effect succeeded, failed without acceptance, or remains indeterminate.
5. Do not replay an indeterminate effect without an approved reconciliation/idempotency procedure.
6. Preserve the instance snapshot, logs and correlation IDs for investigation.

## Production boundary

The current process-local map disappears on process restart. Do not run critical workflows on this engine in production. Production execution requires KF06 CONT-02 through CONT-06, native/database qualification, and explicit release approval.
