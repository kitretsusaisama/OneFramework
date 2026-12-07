# Recovery and runbooks

For when something is wrong **now**. Each scenario gives the symptom, the
likely cause, and the safe action. The safe action is never "disable the check".

## First, isolate the layer

```bash
kelson doctor            # config/environment
kelson generation:list   # runtime pin
kelson migrate:status    # schema state
```

Then a live request:

```bash
curl -i http://localhost:<port>/healthz
curl -i http://localhost:<port>/readyz
```

A failing `/healthz` is a host problem. A healthy `/healthz` with failing
tenant calls is a grants/identity problem.

---

## Scenario: every tenant-plane request returns 403

**Most likely:** the tenant has no active capability snapshot, or lacks the
module grant.

Diagnose:

1. Is the identity resolving? A 403 (not 401) means identity is fine.
2. Does the principal hold the capability? Check the tenant's
   `capability_grants`.
3. Is the module activated? Check for `module.<name>` in the same rows.

Fix: grant the capability / activate the module. This is **not** a bug — a
host with empty snapshots correctly denies everything.

**Do not** add a fallback that treats an absent snapshot as allowed.

---

## Scenario: 401 on every request

**Most likely:** identity resolution fails.

| Cause | Check |
|---|---|
| Session expired | Session TTL (`keel-sessions`) |
| Membership revoked | `memberships.active_for(principal, tenant)` |
| Principal suspended/deleted | `principal.is_valid()` |
| Credential rotated | The credential's hash/kid |

`resolve_identity` re-reads the principal and membership on **every** request,
so a suspension or revocation takes effect immediately. That is correct; an
operator who "fixed" it by caching would be reintroducing the vulnerability.

---

## Scenario: outbox lag grows, events stop

**Most likely:** the outbox pump is not running, or a consumer is stuck.

1. Is `kelson-worker` running? It owns the claim loop and the outbox pump.
2. Is the pump claiming rows but failing? Look for `DB_ERROR` on the pump.
3. Is a poison event blocking the queue? Check the attempts/backoff state.

The outbox rows are committed with their domain mutation, so **no event was
lost** — they are waiting. Draining the pump delivers them in order.

---

## Scenario: a migration will not apply

**Likely:** the tenant is below its module's contiguous prefix, or a checksum
mismatched.

| Cause | Behaviour |
|---|---|
| Missing predecessor | Refused — you cannot apply version 3 without 1 and 2 |
| Checksum mismatch | Refused — the file changed after it was recorded |
| Forbidden operation | Refused — `GRANT`, `USE`, `SET GLOBAL` etc. are banned |
| Relation outside allowlist | Refused |

Fix the cause; do not edit the ledger. The ledger is the record of what actually
ran.

---

## Scenario: a generation drained past its ceiling

This is **logged, not a failure**. The new generation is live; the old one is
retired on the next pass. If it recurs, the drain ceiling is too short for the
work the old generation is finishing — raise it, or shorten the in-flight work.

---

## Scenario: the database is unreachable

- In **Prod/Staging**, the host fails rather than falling back to memory
  (`requires_durable_database()`). This is the correct behaviour: a silently
  non-durable deployment accepts writes it will lose.
- In **Dev/Test**, an in-memory fallback is allowed unless `[database].required`
  is set.

Restore the database; the host will boot when it can reach it.

---

## Scenario: a worker refuses to start in Staging/Prod

**Most likely:** a process-local fallback was attempted.

The worker reads its Ed25519 context-attestation key and the replay database URL
from the secrets provider. In Staging/Prod it **refuses** every process-local
fallback, including an in-memory replay store. Provide:

- the Ed25519 PKCS#8 key, and
- a shared replay store URL.

A worker with an in-memory replay store would accept replayed contexts across
restarts — hence the refusal.

---

## Scenario: a WASM module serves 503

Distinguish which refusal:

| Body code | Meaning |
|---|---|
| `KSN_WASM_FUEL` | The guest burned its instruction budget |
| A memory-cap refusal | The guest exceeded its memory cap |
| A concurrency refusal | The module's `budget.max_concurrency` is saturated |

All three are **fail-closed** and pinned to 503 because they behave like a
timeout, not a client error. A saturated plugin refuses **before** a guest is
instantiated, so it does not queue behind the others.

---

## Escalation rule

If a fix would require **disabling** one of:

- context provenance verification,
- the authorization conjunction,
- the module activation gate,
- the tenant/schema separation,
- the migration checksum,

then the "fix" is wrong. Find why the check is failing. Every check in that list
exists because its absence is a security incident, not a convenience.
