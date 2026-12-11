---
doc_id: EGHIL-SUB-003
title: Application Lifecycle and Host Subsystem
document_type: subsystem
domain: subsystem

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - operations

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0031
  - ADR-0053
related_specs: []
related_packages:
  - application
  - eghil-application-host
  - eghil-lifecycle
  - eghil-composition
related_requirements:
  - REQ-0009
related_tests:
  - mnc_036_the_drain_ceiling_releases_a_stalled_handler
related_evidence: []
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Application Lifecycle and Host Subsystem

How a EGHIL process starts, serves, drains and stops.

**Implementation status: `SOURCE_PRESENT`.** `platform/eghil-application-host` is
642 lines in one file. `crates/application` carries the lifecycle engine. No
build or run is recorded.

## 1. Executive summary

A EGHIL application boots by composing providers, starting them in order,
serving requests against an immutable generation, then draining and stopping in
reverse order. Rollback is required if startup fails partway.

The host is the *public* boot path (`ADR-0031`); the engine owns the async half
of the lifecycle (`ADR-0053`).

## 2. Scope

Boot sequencing, provider startup and rollback, request admission, drain
semantics, shutdown ordering, lifecycle states.

## 3. Non-goals

- Request routing (`eghil-http`).
- Generation activation (`eghil-runtime-control`).
- Configuration parsing (`eghil-configuration`).

## 4. Lifecycle states and transitions

The engine drives a state machine over `eghil-lifecycle`. The load-bearing
transitions:

```mermaid
stateDiagram-v2
    [*] --> Initialising
    Initialising --> Starting: providers in order
    Starting --> Starting: next provider
    Starting --> Failed: a provider fails
    Starting --> Serving: all providers up
    Serving --> Draining: stop accepted
    Draining --> Stopped: accepted work finished
    Draining --> Draining: drain ceiling cuts a stalled handler
    Stopped --> Serving: activation swap (not a restart)
    Failed --> [*]
    Stopped --> [*]
```

**Rollback:** a failure during `Starting` stops providers already started, in
reverse order, before reporting `Failed`. Without this, a partially started
process leaks connections it never closes.

## 5. Drain semantics and the ceiling

Drain is the part that is easy to get wrong:

1. Stop admitting new work.
2. Wait for accepted work under a declared drain deadline.
3. Close providers in reverse order.
4. If a handler does not finish by the ceiling, **cut the socket** rather than
   serving a response past the deadline.

Step 4 is the claim `mnc_036_the_drain_ceiling_releases_a_stalled_handler`
verifies (`claims.toml:drain-ceiling-cuts-the-connection`). The intent: a peer
sees the connection end, which is honest; it does not see a response produced
after the process claimed to be gone.

The implementation reference is `crates/application/src/lifecycle/contract.rs`,
which names the drain ceiling.

**`SOURCE_PRESENT`** for the test. It has not been executed at this commit.

## 6. Why the async half lives in `crates/application`

`deps-policy.toml` records `ADR-0053`: the engine is "the lowest layer allowed
to await". `crates/kernel` stays async-free, so the provider contract cannot
move down into it.

Consequence: `eghil-lifecycle` carries the `Provider` contract, `crates/application`
drives it, and `eghil-application-host` presents it publicly. A provider that
wants to be driven by the host implements the trait from `eghil-lifecycle`, not a
host-specific one.

## 7. Failure modes

| Failure | Observable behaviour | Recovery |
|---|---|---|
| A provider fails during startup | Process stops providers already started, in reverse | Fix the provider; restart |
| A handler ignores cancellation | Drain ceiling cuts the socket at the deadline | Investigate the handler; it is a bug |
| Drain deadline expires with work outstanding | Remaining work is abandoned after the ceiling | Inspect logs for the abandoned unit |
| Process killed mid-drain | State depends on what each provider persisted | Provider-specific; see its runbook |

## 8. Configuration

Boot configuration is read through `eghil-configuration` from `config/*.toml`
(`dev.toml`, `dev-mysql.toml` in this tree) or environment. See
`docs/subsystems/configuration.md`.

## 9. Observability

Lifecycle transitions are the events an operator needs: started, draining,
drained, failed, rolled back. **Not established:** that each transition emits a
structured log or metric. That is a per-provider audit.

## 10. Testing

| Claim | Test | State |
|---|---|---|
| Drain ceiling releases a stalled handler | `mnc_036_...` in `examples/eghil-host-demo/tests/graceful_shutdown.rs` | `SOURCE_PRESENT` |
| Rollback after partial startup | not located in source | `NOT_RUN` |
| Reverse-order shutdown | not located in source | `NOT_RUN` |

## 11. Known limitations

1. The host is 642 lines in a single file; the boundary between host
   responsibilities and engine responsibilities is defined by ADR-0031, which
   has no document.
2. No recorded run of the graceful-shutdown suite exists.
3. `examples/eghil-host-worker` disables job execution until its authenticated
   `JobClaimBroker` bootstrap is configured (stated in `README.md`), so worker
   lifecycle differs from serving lifecycle in a way no single document covers.

## 12. Open risks

| Risk | Severity |
|---|---|
| Drain ceiling is the only shutdown guarantee with a named test, and it has not run | High |
| `ADR-0031` and `ADR-0053` — the two decisions that define this boundary — have no documents | High |
| No owner | High |

## 13. Implementation references

| Path | What |
|---|---|
| `platform/eghil-application-host/src/lib.rs` | Public boot path |
| `crates/application/src/lifecycle/mod.rs` | Lifecycle engine |
| `crates/application/src/lifecycle/contract.rs` | Provider contract and drain ceiling |
| `platform/eghil-lifecycle/` | The async `Provider` trait |
| `crates/kernel/src/lifecycle/state.rs` | Lifecycle state types |
| `examples/eghil-host-demo/tests/graceful_shutdown.rs` | The drain-ceiling test |

## 14. Acceptance criteria

- [ ] `cargo test -p eghil-application-host` passes at a named commit
- [ ] The graceful-shutdown suite runs and the ceiling test passes
- [ ] Rollback after partial startup has a test
- [ ] Every lifecycle transition emits a structured event
- [ ] An owner accepts the boundary

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from source at `7bf91e3`; status SOURCE_PRESENT |
