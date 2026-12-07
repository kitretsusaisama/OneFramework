# 3. The security model

Kelson's security is a pipeline, and every stage fails closed. This chapter
walks the pipeline once, then explains the two halves — *identity* and
*authority* — that feed it.

## The pipeline

```
Request
  │
  ├─ 1. Identity      who is making this call?
  │                     (session, bearer credential, or signed host context)
  │
  ├─ 2. Tenant        which tenant does the call act in?
  │                     (no tenant on a tenant-plane operation → deny)
  │
  ├─ 3. Capability    does the operation require one?  (from the plan)
  │
  ├─ 4. Policy        does this principal hold it, for this tenant, right now?
  │                     (PolicyAuthz → ALLOW conjunction)
  │
  ├─ 5. Module        is the owning module activated for this tenant?
  │                     (module.<name> in the same snapshot)
  │
  └─ 6. Admission     may the tenant start any more in-flight work?
                        (budget; else 429)
```

Stages 1–2 are *identification*. Stages 3–6 are *authorization*. A request that
cannot establish any stage is denied — there is no implicit administrative
access and no silent tenant fallback.

## The authorization request

The engine asks the port a narrow, explicit question:

```rust
pub struct AuthzRequest<'a> {
    pub capability: Option<&'a str>,
    pub resource_owner_path: Option<&'a str>,
    pub resource_state: Option<&'a str>,
    pub module_enabled: Option<bool>,
    pub module: Option<&'a str>,
    pub attributes: Option<&'a InstanceAttributes>,
}
```

Source: [`platform/keel-contracts/src/lib.rs`](../../platform/keel-contracts/src/lib.rs).

Two fields deserve attention:

- **`capability`** — what the plan says is required (`appointments.book`).
- **`module`** — the owning module (the operation id's prefix). It is
  **advisory to be derived from the plan, decided by the policy layer**.
  `module_enabled` exists for source compatibility and is documented as
  advisory: when `module` is named, `PolicyAuthz` ignores the flag and resolves
  the module against the tenant's snapshot instead, so a caller cannot set
  `true` to bypass a missing grant.

## The capability snapshot

Authority is a **snapshot**, not a lookup per decision. For a
`(principal, tenant)` pair the platform hydrates an `AccessSnapshot` whose
`capabilities` is a `BTreeSet<String>` sourced from the tenant's
`capability_grants` rows.

`PolicyAuthz::decide` is an ALLOW **conjunction**: every condition must hold.

| Condition | Denied when |
|---|---|
| Membership active | The principal has no active membership for the tenant |
| Snapshot fresh | The snapshot's revision is stale |
| Capability held | The capability is not in the snapshot |
| Module activated | `module.<name>` is not in the snapshot (tenant plane) |
| Resource scope | The resource's owner path is outside the principal's scope |
| Resource state | The resource's lifecycle state forbids the operation |

Any one failing yields `AuthzDecision::deny(code, message)`. There is no partial
allow and no "soft deny".

## Why the module gate lives in the policy layer

An operation belongs to a module; a tenant may have that module **deactivated**.
The check is therefore: is `module.<name>` in the tenant's snapshot?

The natural temptation is to derive that from the *capability* string and put
the gate in the engine. That is wrong for a subtle reason: capabilities are
frequently **module-local** (`with_capability(OP_BOOK)` sets `book`, not
`appointments.book`). A gate keyed on the capability prefix would silently do
nothing for those operations. So:

- The **engine** supplies the module from the operation id (`appointments.book`
  → `appointments`), which is the naming the whole platform already uses.
- The **policy layer** decides enablement against the tenant's snapshot — the
  same snapshot, and the same rows, that serve the capability itself.

One source of truth, one decision point.

## Reference principals vs platform principals

Kelson has two authorization adapters and they are **not** interchangeable:

| Adapter | Resolves against | Holds tenant grants |
|---|---|---|
| `PolicyAuthz` | the customer tenant's snapshot | **yes** |
| `PlatformPolicyAuthz` | the **system** tenant's operator snapshot | **no** customer grants |

Platform lifecycle operations (elevation, fleet) run against the system tenant.
The rule stated in `examples/keel-host-demo/src/host.rs` is worth repeating:
**never add customer-tenant authority to a platform context to make
`PolicyAuthz` accept it.** If a platform operation needs a customer resource,
that is an elevation, and elevation is an explicit, time-bounded, audited
lease (`platform/keel-elevation`).

## Elevation

Cross-plane access is never implicit. An elevation lease is:

- **explicit** — requested with a stated reason;
- **time-bounded** — it expires;
- **audited** — it appears in the audit stream.

A handler cannot mint one for itself; the platform issues it, and the policy
layer honours it only within its bounds.

## Context provenance

The engine refuses a context that did not come from trusted ingress:

```rust
ctx.ensure_verified_host()?;
```

Source: [`platform/keel-engine/src/engine.rs`](../../platform/keel-engine/src/engine.rs).
The origin seal is private to `keel-context` and the expiry lives in the
immutable context, so a downstream clone cannot extend an admission lease. This
is why handlers and edges use `execute_attested` / `execute_verified_context`
and never the deprecated raw entry.

## Admission control

After authorization, a per-tenant budget limits in-flight work. The reservation
is released by `Drop`, so success, error, timeout and panic-unwind all return
the slot. Exceeding the budget is `429 TOO_MANY_REQUESTS`, not a denial — the
caller is allowed but must retry.

Source: [`platform/keel-http/src/enforce.rs`](../../platform/keel-http/src/enforce.rs).

Next: [Chapter 4 — Multi-tenancy](04-multi-tenancy.md).
