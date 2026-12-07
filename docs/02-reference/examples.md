# Examples — what each one demonstrates

The `examples/` directory ships working systems, not snippets. Each one is
selected to prove a specific property.

## Start here

| Example | Package | Demonstrates |
|---|---|---|
| `keel-example-minimal` | `keel-example-minimal` | The golden path: host boot → module registration → engine execution → delta stone |
| `keel-host-demo` | `keel-host-demo` (bin `kelson-demo`) | A full API host: ApplicationHost, health/readiness, HTTP routes, policy |
| `multi-tenant-saas` | `multi-tenant-saas` | The multi-tenant reference: a clinic management system |

## Application modules

These are modules in the sense of [chapter 6](../01-learn/06-modules.md) —
each has a `module.toml`:

| Module | Demonstrates |
|---|---|
| `app-appointments` | Clinic appointments: book, cancel, list, availability, show |
| `app-orders` | Orders & Invoicing: place, pay, invoice, list, get |
| `app-oauth2` | An OAuth2 authorization server: authorize, token, revoke, client registry |
| `app-counter` | Increment/decrement/get with storage and notifications — the complex-module proof |
| `app-echo` | Returns its input unchanged — the third-party module proof |
| `keel-example-reference` | The reference application: appointments end-to-end, delta+outbox, search, MCP tools |

## Hosts

| Host | Binary | What it runs |
|---|---|---|
| `keel-host-demo` | `kelson-demo` | The API edge: routes, policy, sessions |
| `keel-host-worker` | `kelson-worker` | Durable jobs: claim loop, handlers, outbox pump |

Run either with:

```bash
cargo run -p keel-host-demo
cargo run -p keel-host-worker
```

## Running an example's tests

The application modules are **excluded from the root workspace** on purpose — a
module ships as an artifact a host loads, never as a library the root closure
links. Run their tests via the manifest path:

```bash
cargo test --manifest-path examples/app-orders/Cargo.toml
cargo test --manifest-path examples/app-appointments/Cargo.toml
```

(The `--target-dir target` trick documented in each `Cargo.toml` reuses the
already-compiled dependencies.)

## Which example should I base my app on?

| If you are building… | Start from |
|---|---|
| A single-tenant service with a few routes | `keel-example-minimal` |
| A multi-tenant SaaS | `multi-tenant-saas` |
| A module that ships as an artifact | `app-appointments` (simplest readable module) |
| Something needing an OAuth2 surface | `app-oauth2` |

## What is deliberately *not* an example

The `keel-host-demo` links the Sentinel metrics layer, which does not ship to
crates.io. That is why it is a demo host and not part of the published facade
closure — and why `cargo xtask surface` keeps the facade from reaching it.
