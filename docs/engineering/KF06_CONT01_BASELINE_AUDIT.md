# KF06 CONT-01 — Baseline Audit and Threat Model

**Status:** Source audit and first reference-engine hardening implemented; native execution unavailable.  
**Reviewed source:** `crates/platform-services/src/workflows/{engine,state_machine,step,compensation,workflow_definition}.rs`, `crates/platform-services/tests/{durable_workflow_saga_tests,workflow_saga_tests,distributed_fault_injection_tests}.rs`.

## Findings

| ID | Finding | Risk | CONT-01 disposition |
|---|---|---:|---|
| WF-001 | `DurableWorkflowEngine` stores state in process-local `RwLock<HashMap>` | Critical | Historical durability claim corrected; durable store deferred to CONT-02/03 |
| WF-002 | Multiple concurrent `run_or_resume` calls can execute the same step | Critical | Exact process-local execution token added |
| WF-003 | Cancellation/panic while a step or compensation is in flight can leave an ambiguous external effect | Critical | Drop guard quarantines the in-memory instance |
| WF-004 | Instance name was not compared with supplied workflow definition | High | Name mismatch rejected before execution |
| WF-005 | Duplicate/blank/oversized step IDs and empty definitions were accepted | High | Definition validation added |
| WF-006 | Checkpoint reuse depended only on step index | High | Checkpoint index/order/name/current-output consistency checked |
| WF-007 | Waiting-for-approval could fall through to execution | Critical | Execution returns `ApprovalRequired` until an approval is recorded |
| WF-008 | Waiting state could resume before its due time or without a due time | High | Timer admission fails closed |
| WF-009 | Terminal workflows could be invoked again and state bypassed | High | Terminal states rejected; runtime transitions checked |
| WF-010 | External state transitions could mutate a running instance | High | In-memory transition/approval methods reject while an execution token is held |
| WF-011 | Approval accepted an empty or oversized principal string | Medium | Input bounded; authenticated principal validation remains host responsibility |
| WF-012 | Step side effect and checkpoint are not atomic; process loss can duplicate the side effect | Critical | Explicitly retained as a non-closed risk; durable intent/idempotency/reconciliation in CONT-02–05 |
| WF-013 | Compensation has no durable ledger or per-compensation checkpoint | Critical | Explicitly retained as a non-closed risk; CONT-05 |
| WF-014 | No immutable definition version/digest is pinned to an instance | Critical | Stable name and step checks are partial guard only; version registry in CONT-02 |
| WF-015 | No tenant, execution lease, persisted event log, durable timer or production worker dispatcher | Critical | CONT-02–05 scope |

## Source changes in CONT-01

- The engine and instance docs now say the current implementation is process-local; the historical `Durable*` names remain for compatibility but do not imply durability.
- `execution_token` is an ephemeral `serde(skip)` field. It is assigned atomically before execution and matched on drop.
- A second runner for the same in-process instance receives `AlreadyExecuting`.
- Dropping a running future while state is `Running` or `Compensating` changes the reference instance to `Quarantined`, requiring reconciliation rather than blind replay.
- Definition validation checks workflow name, step count, non-empty bounded step names and uniqueness.
- Instance name must match definition name.
- Existing checkpoints must be contiguous, in range, use the same step names and agree with `current_output`.
- Approval, timer wait, terminal state and running transition admission are checked before execution.
- A cancellation test and concurrent-runner test have been authored.

## Threat model

| Threat | Required control | Remaining |
|---|---|---|
| Duplicate workers | Durable claim lease + fencing generation | CONT-02/03/04 |
| Stale worker commit | Resource-side same-transaction fence | CONT-04, reuse KF05 |
| Duplicate external effect | Durable intent + idempotency key + reconciliation | CONT-02/04 |
| Process death after external accept | Indeterminate state and receiver query | CONT-04/05 |
| Compensation duplicate/partial success | Compensation ledger + idempotent compensation | CONT-05 |
| Definition drift | Immutable version/digest and code registry | CONT-02 |
| Cross-tenant read/write | DB isolation, typed scope, hostile-tenant tests | CONT-03/06 |
| Approval spoof/replay | Authenticated principal, policy version, decision idempotency | CONT-05 |
| Timer early/duplicate fire | DB clock, durable timer lease, idempotent transition | CONT-05 |
| Payload exfiltration | Encryption, size limits, redaction, blob references | CONT-02/06 |

## Validation boundary

The source guard checks source structure and regression-contract markers only (33/33 checks passed); the Python regression suite reports 78 passed. The authored Rust/Tokio tests have not been executed.

The source guard checks source structure and regression-contract markers only. It does not compile Rust or execute Tokio tests. The available environment has no `cargo`, `rustc`, `rustfmt`, PostgreSQL, MySQL or Redis server. KF06 CONT-01 is therefore `SOURCE_PASS_RUNTIME_NOT_RUN`, not runtime-qualified and not production accepted.
