# 4. Multi-tenancy

A tenant is the isolation boundary. Everything an application does happens
**inside** a tenant, and the platform's job is to make it impossible to
accidentally act outside one.

## Tenant resolution

A request's tenant comes from the authenticated identity — a session's tenant, a
credential's tenant, or the tenant a signed host context was minted for. It is
**never** taken from a request body or an unauthenticated header.

Once resolved, the tenant flows into the `ExecutionContext`:

```rust
let ctx = ExecutionContext::builder(profile, now)
    .principal(PrincipalContext { id, display })
    .tenant(TenantContext { id, slug, plan })
    .build()?;
```

The context is immutable after construction. Downstream code cannot change which
tenant it is acting for.

## What isolation means here

Kelson enforces isolation at **three** layers, and each is defensive on its own:

### 1. The context

Every operation runs under exactly one tenant. The engine and the authorization
layer read the tenant from the context, not from parameters.

### 2. The data plane

Tenant data is separated physically (a schema or database per tenant) and
defensively by **row-level security** where a shared table is unavoidable. A
query that forgets its tenant predicate still cannot see another tenant's rows
because the database refuses it.

| Backend | Tenant separation |
|---|---|
| PostgreSQL | schema per tenant; RLS on shared tables |
| MySQL | schema per tenant; the migration runner is tenant-scoped |

### 3. The authorization snapshot

Even a correctly-scoped query is only reachable if the principal's snapshot
grants the capability **for that tenant**. Membership is the link: no active
membership ⇒ no snapshot ⇒ no authority.

## The tenant lifecycle

```
provision   create the tenant record + its schema
migrate     apply the tenant data-plane shipment (see ch. 5)
activate    grant module.<name> per module the tenant may use
operate     normal request/job traffic
suspend     status change; snapshots stop authorizing
```

Tenant status is enforced, not advisory: a suspended tenant's membership no
longer resolves an active snapshot, so its requests are denied at stage 4 of the
[pipeline](03-security-model.md).

## Per-tenant schema and migrations

Each tenant owns a schema named deterministically from its id:

```
kelson_t_<32 hex chars, no dashes>
```

The tenant migration system ships a **closed file set** and refuses anything
outside its profile:

- Every migration file has a declared SHA-256; a mismatch aborts.
- A forbidden-operation scan rejects `GRANT`, `REVOKE`, `CREATE USER`, `USE`,
  `SET GLOBAL`, and related statements. A tenant migration may not alter
  privileges or cross schemas.
- An allowlist of relation names bounds what tables a tenant migration may
  create.
- The runner is serialised with `GET_LOCK` so two deployers cannot interleave.

Source: [`crates/adapters/src/database/mysql/tenant_migrations.rs`](../../crates/adapters/src/database/mysql/tenant_migrations.rs).

### The ledger, and why it is keyed by module

Applied migrations are recorded in a ledger. The invariant is that applied
migrations form a **contiguous prefix**: you cannot apply version 3 without 1
and 2.

Per-module migrations change that picture — several modules ship their own
migration sequences, so "version 3" is ambiguous across modules. The ledger is
therefore keyed on **`(module, version)`**, with the checked-in core shipment
stamped as the empty module `""`. The contiguous-prefix invariant holds **per
module**, which is the only form that makes sense:

```
module ""            versions 1..N   (the shared core)
module "appointments" versions 1..M  (this module's own)
module "orders"       versions 1..K
```

An existing tenant schema upgrades in place: the ledger tables gain a `module`
column and a composite primary key, guarded by an `information_schema` check, so
the migration is idempotent.

## Cross-tenant access

A request may only read another tenant's data through **elevation** — an
explicit, time-bounded, audited lease (see
[chapter 3](03-security-model.md#elevation)). A handler has no mechanism to
"just" query another tenant; the data plane will refuse the row and the policy
layer will have refused the capability.

## Anti-patterns this design forbids

| Don't | Why |
|---|---|
| Take the tenant from a request body | Tenant is identity-derived; body values are attacker-controlled |
| Add a "default tenant" fallback | Silent fallback is how cross-tenant leaks happen |
| Query without a tenant predicate and rely on app code | RLS is the defence that survives a missed predicate |
| Share one schema across tenants "for simplicity" | One missed predicate becomes a breach |
| Put a tenant id in a URL on a tenant-plane route | It invites the caller to choose the tenant |

Next: [Chapter 5 — Data and transactions](05-data-and-transactions.md).
