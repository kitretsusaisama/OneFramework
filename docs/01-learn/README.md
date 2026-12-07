# Learn — how Kelson works

Read these in order. Each chapter builds on the previous one, and each ends
with the source files it is describing.

| # | Chapter | You will understand |
|---|---|---|
| 1 | [The Kelson model](01-the-kelson-model.md) | What problem Kelson solves, and the layers it is built from |
| 2 | [Execution engine](02-execution-engine.md) | From declared intent to a committed mutation |
| 3 | [Security model](03-security-model.md) | Identity → tenant → capability → policy → admission |
| 4 | [Multi-tenancy](04-multi-tenancy.md) | Tenant resolution, isolation and the schema model |
| 5 | [Data and transactions](05-data-and-transactions.md) | Ports, backends and the transaction↔outbox guarantee |
| 6 | [Modules](06-modules.md) | `module.toml`, the registry, activation and WASM guests |
| 7 | [Building an application](07-building-an-application.md) | Route → operation → handler → delta, end to end |

## The one-sentence version

Kelson is an application platform where **every operation is a declared
plan**: you state what an operation requires (capability, transaction, delta,
audit, idempotency, timeout), a compiler resolves those requirements into an
`ExecutionPlan`, and one engine executes that plan identically over HTTP, the
CLI, jobs, workflows, agents and MCP tools.

## Where to make changes

Once you have read chapter 2 and chapter 3 you can work productively:

- Change **what an operation requires** → the plan/manifest, never a handler.
- Change **who may run it** → the policy layer, never a route guard.
- Change **how data is stored** → an adapter behind a port, never the engine.

Those three rules are the whole architecture. The chapters explain why.
