# 1. The Kelson model

## What Kelson is

Kelson is an application platform for building enterprise systems that need
**strong architectural boundaries, predictable runtime behaviour, and security
enforcement that cannot be bypassed by a careless handler**.

It is a Rust workspace of 72 crates organised into layers. You do not use all of
them; an application depends on the umbrella facade `keel` and selects the
adapters it needs.

## The layers

```
┌──────────────────────────────────────────────────────────────┐
│  Your application  (a generated project, a module, a host)   │
├──────────────────────────────────────────────────────────────┤
│  keel  — the umbrella facade (one dependency)                │
│    framework/keel: re-exports ports, contracts, app-facing   │
│    types. No persistence engines, no operator internals.     │
├──────────────────────────────────────────────────────────────┤
│  Application kernel                                          │
│    crates/kernel · keel-core · keel-contracts · keel-context │
│    TCB: typed ids, AppError, ExecutionPlan, contracts        │
├──────────────────────────────────────────────────────────────┤
│  Execution                                                   │
│    keel-engine · keel-command · keel-jobs · keel-lifecycle   │
│    One engine executes every operation the same way.         │
├──────────────────────────────────────────────────────────────┤
│  Security                                                    │
│    keel-identity · keel-policies · keel-scopes · licenses    │
│    Identity, tenancy, capability model, ALLOW conjunction.   │
├──────────────────────────────────────────────────────────────┤
│  Infrastructure adapters  (selected, never forced)           │
│    crates/adapters: Postgres, MySQL, broker, object storage  │
├──────────────────────────────────────────────────────────────┤
│  Operator internals  (deliberately outside the facade)       │
│    keel-telemetry · keel-integrity · keel-deployment         │
└──────────────────────────────────────────────────────────────┘
```

The split between the last two layers matters. `framework/keel` **must not**
reachably depend on the persistence engines or the operator internals — a
`cargo xtask surface` gate fails if it does. An application selects an engine
through an adapter, never through the facade. The comment stating this is in
[`framework/keel/Cargo.toml`](../../framework/keel/Cargo.toml).

## The central idea: operations are plans

An operation is not a function you call. It is a **declaration of
requirements** that is compiled into an `ExecutionPlan`:

```rust
pub struct ExecutionPlan {
    pub operation: OperationId,
    pub plane: SecurityPlane,
    pub profile: ExecutionProfile,
    pub authorization: AuthorizationPlan,
    pub transaction: TransactionPlan,
    pub concurrency: ConcurrencyPlan,
    pub consistency: ConsistencyPlan,
    pub idempotency: IdempotencyPlan,
    pub retry: RetryPolicy,
    pub delta: IncrementalIntent,
    pub audit: AuditPlan,
    pub timeout_secs: u64,
}
```

Source: [`platform/keel-engine/src/plan.rs`](../../platform/keel-engine/src/plan.rs).

The plan is produced **once**, at build/registration time, by
`PlanCompiler::compile`. From then on the engine consumes it verbatim and
**never re-derives semantics at execution time**. This is what makes the same
operation behave identically whether it arrives over HTTP, the REPL, a job, a
workflow, an agent, or an MCP tool call.

```
declared intent ──► PlanCompiler ──► ExecutionPlan ──► Engine ──► outcome
   (what you              (resolve        (frozen)        (execute
    ask for)               semantics)                      verbatim)
```

## Why plans, not handler code

If authorization, transaction scope and audit were re-derived inside each
handler, then every new entry point (a CLI, a job, an AI tool) would need to
re-implement them — and each would drift. Three consequences follow, and they
are the three rules stated in the chapter index:

1. **Requirements live in the plan.** To change what an operation requires,
   change the plan or manifest, not the handler.
2. **Authority lives in one layer.** To change who may run something, change
   the policy layer. A route guard can be bypassed by a second entry point; the
   engine's authorization call cannot.
3. **Storage lives behind ports.** To change how data is stored, write an
   adapter. The engine talks to ports.

## The execution profiles

Every operation declares a profile, which fixes most of its semantics:

| Profile | Transaction | Delta | Audit | Idempotency | Typical use |
|---|---|---|---|---|---|
| `Read` | no | no | no | no | Listings, lookups |
| `Command` | yes | yes | yes | yes | Mutations |
| `System` | yes | — | — | — | Jobs, internal work |

The profile is resolved by `ExecutionProfile::resolve(kind)` and the compiler
fills the individual plans from it. An operation may override a specific field,
but the defaults come from the profile — there is one place that decides what a
"command" means.

## What you get for free

Because everything goes through one engine and one plan:

| Concern | Where it is enforced | Not in |
|---|---|---|
| Authentication | HTTP edge / host context verification | handlers |
| Tenant isolation | execution context + RLS / schema routing | queries |
| Authorization | `PolicyAuthz` before the handler | route guards |
| Transaction boundary | the engine opens and commits it | handler code |
| Delta + outbox | the engine's execution unit | handler code |
| Idempotency | the engine's idempotency port | handler code |
| Audit | the engine's audit hook | handler code |
| Timeout | `ExecutionPlan::timeout_secs` | handlers |

A handler's job is to be **pure business logic**: read input, mutate through the
data port, return a result. Everything around it is the platform's.

## Where to go next

- [Chapter 2 — Execution engine](02-execution-engine.md): what the engine does,
  step by step, with the failure boundaries.
- [Chapter 3 — Security model](03-security-model.md): the authentication →
  authorization pipeline the plan feeds into.
