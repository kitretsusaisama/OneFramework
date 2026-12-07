# 6. Modules

A module is a unit of application functionality that declares its own contract
and can be activated or deactivated per tenant. This chapter covers the manifest,
the registry that compiles it, and how a module's operations actually run.

## The manifest — `module.toml`

Every module ships a manifest. It is the module's **interface**, not a config
file; `kelson graph` compiles it and the host validates against it.

```toml
envelope_context = true

[module]
name         = "appointments"
api          = 1
version      = "0.1.0"
maturity     = "L0"
plane        = "tenant"
description  = "Clinic appointments: book, cancel, list"

[capabilities]
book         = { profile = "COMMAND", inputs = ["patient", "slot", "photo"] }
cancel       = { profile = "COMMAND", inputs = ["password"] }
list         = { profile = "READ",    inputs = ["page"] }
availability = { profile = "READ",    inputs = ["date"] }
show         = { profile = "READ",    inputs = [] }

[dependencies]
contracts = []

[[routes]]
method     = "POST"
path       = "/api/v1/appointments"
operation  = "book"
capability = "book"
name       = "book"

[[routes]]
method     = "GET"
path       = "/api/v1/appointments/{id}"
operation  = "show"
capability = "show"
name       = "show"
bindings   = [{ param = "id", model = "Appointment", version_column = "version" }]
```

Source: [`examples/app-appointments/module.toml`](../../examples/app-appointments/module.toml).

### What each section means

| Section | Meaning |
|---|---|
| `[module]` | Identity: name, API version, semver, maturity, security plane |
| `[capabilities]` | Operation name → profile + declared input shape |
| `[dependencies]` | Contract dependencies the module needs at compile time |
| `[[routes]]` | HTTP surface: method, path, operation, capability, bindings |

`inputs` is not documentation: the graph-validation gate refuses a
`[[validation]]` field outside a capability's declared `inputs`, which keeps a
module's accepted shape honest.

### Security planes

| Plane | Meaning |
|---|---|
| `tenant` | Runs inside a customer tenant; requires tenant context |
| `platform` | Runs against the system tenant (operator surface) |

A tenant-plane route without a resolvable tenant is **denied**, per
[chapter 3](03-security-model.md).

## The registry

`platform/keel-registry` turns manifests into a compiled graph:

```
module.toml ──► ModuleManifest::from_toml
                       │
                       ▼
              PlatformGraph::compile(vec![…])
                       │
                       ├─ module graph validation
                       ├─ operation registration  ({module}.{operation})
                       ├─ route table
                       └─ capability set
```

`PlatformGraph::compile` rejects a bad graph before anything serves: duplicate
operation ids, a route whose capability is undeclared, an incompatible API
version, and so on. A failure here is a **boot failure**, not a runtime 500.

## How operations are named

An operation's canonical id is `{module.name}.{operation}` — for example
`appointments.book`. This prefix is load-bearing:

- It is the key `PlatformGraph` registers under.
- It is how the edge maps a route to an operation.
- It is how the engine derives the owning module for the activation gate
  (`ExecutionPlan.module`, see [chapter 2](02-execution-engine.md)).

Changing a module's `name` changes its operation ids.

## Activation — per tenant

A module is only usable by a tenant that has it activated. Activation is a
**grant**, not a flag in config: the tenant's `capability_grants` rows include
`module.<name>`, and that is what the policy layer checks.

```
tenant has module.appointments ──► operations may authorize
tenant lacks it                ──► 403, coded body
```

There is no separate activation table and no config file that can disagree with
the grants — one source of truth.

### Fail-closed activation

The gate is `Option<Arc<dyn ModuleActivation>>` on the serving state. `None`
means *not configured*, which **denies tenant-plane routes**. Silence never
means "allowed".

## Running a module's operations

A module's handlers implement the same `OperationHandler` contract as anything
else, so they go through the same engine. Two delivery models exist:

| Model | How it runs | Use |
|---|---|---|
| Native | Handlers linked into the host | First-party modules |
| WASM guest | The module ships as a `wasm32-wasip1` artifact; the host instantiates it in a sandbox | Third-party / untrusted modules |

### The WASM sandbox

`platform/keel-wasm` runs guests under wasmtime with a deliberately narrow
surface:

- **Fuel-metered** — a guest cannot spin forever; exhaustion yields a pinned
  503 envelope.
- **Memory-capped** — exceeding the cap is refused, not OOM-killed.
- **Fail-closed imports** — a guest may only call the host functions the ABI
  declares. An undeclared write or audit call is refused.

The guest-side SDK is `platform/keel-sdk`; the host-side seam is
`platform/keel-contract`.

## Module migrations

A module may ship its own tenant migrations alongside its core tables. The
mechanism is described in
[chapter 4](04-multi-tenancy.md#per-tenant-schema-and-migrations): the ledger is
keyed `(module, version)`, and the module's directory is declared in its
`module.toml` so the runtime can merge it with the core shipment.

## Anti-patterns

| Don't | Why |
|---|---|
| Put business logic in the manifest | The manifest declares; handlers implement |
| Invent a second activation mechanism | Grants are the one source of truth |
| Let a module name an operation outside `{module}.{op}` | It breaks route mapping and the activation gate |
| Assume an unset activation means enabled | Unset is denied, by design |

Next: [Chapter 7 — Building an application](07-building-an-application.md).
