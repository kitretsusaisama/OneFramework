# Overload / quota lane — EXT-003

**Lane:** the wasm fault lane plus the `ext_003_*` assertions in
`examples/eghil-host-demo/src/wasm_tests.rs`.
**Row:** EXT-003 — *A tenant-supplied module cannot exhaust the host through
concurrency queue bounds or per-tenant quota.*
**Report kind:** W21/W22 note. This is prose written by hand. It carries no
`Result:` line, and that is deliberate: `cargo xtask gate-bundle` only binds a
verdict a lane's own run wrote, so a note binds nothing and says so
(`GATE-BUNDLE-NO-VERDICT`).

**Verdict: NOT-RUN** — the lane was **not executed on this candidate**. No live
wasm host is available in this checkout, so no tenant supplied a module and no
queue was saturated. Nothing below is a measurement.

## What the row is actually asking

The scarce resource is the **host**, not the tenant. A tenant-supplied module
that can open unbounded concurrent dispatches, or that can hold a store slot
until the epoch deadline, is a denial of service on every other tenant sharing
that host. The lane therefore asserts two independent bounds:

1. **Shedding happens before guest work.** A saturated plugin must refuse a call
   before a guest is instantiated — the refusal is cheap, and a host that only
   refuses after entering the guest has already paid the cost it was defending.
2. **A bystander module keeps serving.** The proof is not "the offender was
   blocked", it is "the offender was blocked *and* an unrelated module answered
   normally in the same window". One without the other is a stall, not a bound.

The pinned posture underneath both: wasmtime fuel, an epoch deadline, and a
host-owned `SandboxLimits` resource limiter, with latched refusals surfacing as
the pinned `KSN_WASM_MEMORY` envelope rather than an `Err`-trap path.

## Why it is not run here

| Requirement | Present on this candidate? |
| --- | --- |
| A booted host with the wasm plugin bus | No |
| Two tenants, one of them supplying the offending module | No — no live services |
| A plausible saturation workload | No — the lane defines it, and the lane did not run |

A note that says NOT-RUN is not a soft pass. The failure this row exists to
catch is invisible in any unit test: it needs real concurrency, and concurrency
that is not run cannot be observed.

## What a green run would have to leave behind

- the shed refusal, with its pinned envelope and a timestamp;
- the bystander module's successful response inside the same window;
- the per-tenant quota accounting, before and after, showing the offender
  charged and the bystander unaffected.

Until that is recorded, EXT-003 stays unproven. Re-run the lane; do not edit
this file into a pass.
