# KF17 — Durable Runtime Activation Authority

## Purpose

The KF17 activation head is the database-authoritative desired generation for one stable service/cluster authority key. A process-local serving snapshot is only a projection. It must not independently declare a generation globally active.

## Storage model

- `eghil_runtime_activation_heads` is the mutable compare-and-swap projection: latest event sequence, highest generation number ever reserved (including rejected attempts), latest accepted fencing epoch, active generation identity, pending prepared intent, and derived status.
- `eghil_runtime_activation_events` is append-only audit history. Each prepare, activation, or rejection consumes exactly one event sequence.
- `eghil_coordination_fence_counters` and `eghil_resource_fences` from KF05 supply the monotonic cross-process fencing lease. The KF17 adapter checks the live token inside the same SQL transaction that locks and updates the activation head and appends the event.

A generation identity is `(generation, sha256)`. Generation numbers are strictly increasing across all prepared attempts, including rejected or abandoned attempts; a rejected sequence cannot be reused with a different artifact. The digest must be 64 lowercase hexadecimal characters and is intended to identify the canonical signed generation manifest, not a route-only or config-only snapshot.

## State transitions

| Current state | Operation | Next state | Rule |
|---|---|---|---|
| Empty / Active | `prepare` | Prepared | Expected-active compare-and-swap must match exactly; only one pending intent is allowed |
| Prepared | `commit` | Active | Same activation ID and same live fencing epoch; target becomes the authoritative active identity |
| Prepared | `reject` | Empty / Active | Same live fencing epoch; active identity remains unchanged |
| Prepared | `abandon_stale` | Empty / Active | Caller must present a strictly newer live fencing epoch; active identity remains unchanged |
| Active | repeated `commit` | Active | Idempotent only for the already-committed activation identity and a currently valid fencing token |

A newer leader must not commit an older leader's prepared intent. It first abandons the stale intent, then creates a new activation ID under its own epoch.

## Transaction and uncertainty rules

Every mutating operation follows this order in one database transaction:

1. Validate the current KF05 fencing token, locking the fencing authority row.
2. Create or lock the activation head row.
3. Validate state, sequence, activation ID, and expected-active precondition.
4. Append the immutable event.
5. Update the head projection.
6. Commit.

A connection error returned during `COMMIT` is an uncertain outcome. The caller must `read(authority_key)` and compare the exact `active_activation_id`, active generation number, and digest. It must not infer rollback from a lost acknowledgement.

`read` locks the head against concurrent mutation while checking event-count continuity and the latest event projection. PostgreSQL reads additionally require `current_user = 'eghil_platform'`; a role hidden by RLS must never be interpreted as an empty authority.

## Database roles

### PostgreSQL

The migration enables and forces RLS on both KF17 tables, revokes PUBLIC privileges, grants `SELECT, INSERT, UPDATE` on the head to `eghil_platform`, and grants `SELECT, INSERT` on events. It also grants the same minimum DML set needed by the reused KF05 fencing adapter (`SELECT, INSERT, UPDATE`) on `eghil_coordination_fence_counters` and `eghil_resource_fences`; KF05 RLS policies continue to limit platform rows to `eghil_platform`. The runtime adapter rejects any `current_user` other than `eghil_platform`. The role must not be superuser and must not have `BYPASSRLS`; event mutation is blocked by a trigger. The platform role also needs schema `USAGE`.

### MySQL

MySQL has no PostgreSQL-style RLS in this design. Deploy the adapter with a dedicated platform-only database account and grant only:

- `SELECT, INSERT, UPDATE` on `eghil_runtime_activation_heads`;
- `SELECT, INSERT` on `eghil_runtime_activation_events`;
- `SELECT, INSERT, UPDATE` on `eghil_coordination_fence_counters` and `eghil_resource_fences` from KF05.

Do not grant the runtime account `ALTER`, `DROP`, `TRIGGER`, or `DELETE` on these tables. The migration creates triggers that reject event updates and deletes, but an account able to alter schema can remove those triggers. Example grants (replace the database name and account host with deployment values):

```sql
GRANT SELECT, INSERT, UPDATE ON `<database>`.eghil_runtime_activation_heads TO 'eghil_platform'@'<host>';
GRANT SELECT, INSERT ON `<database>`.eghil_runtime_activation_events TO 'eghil_platform'@'<host>';
GRANT SELECT, INSERT, UPDATE ON `<database>`.eghil_coordination_fence_counters TO 'eghil_platform'@'<host>';
GRANT SELECT, INSERT, UPDATE ON `<database>`.eghil_resource_fences TO 'eghil_platform'@'<host>';
```

## Important integration boundary

This increment implements the shared database authority contract and PostgreSQL/MySQL adapters. It does **not yet replace** the existing process-local `Activator`/`ServingBridge` write path. Until the bridge is wired to this authority and serving processes rebuild their local projection from the committed manifest digest during boot/recovery, the system is not yet cross-host crash-consistent and the old local activation journal must not be described as the global source of truth.

## Required next integration

1. Verify a signed immutable generation manifest and all executable artifact hashes before prepare.
2. Acquire/renew the KF05 cluster fencing lease for the authority key.
3. Prepare the exact immutable generation reference.
4. Commit the authoritative desired generation through KF17.
5. Each serving process reads the committed head, resolves/verifies the immutable artifact, applies its local generation-pinned snapshot and handler bundle, then publishes a generation/epoch-bound readiness acknowledgement.
6. Keep ingress sealed on any node until it has applied the exact committed identity; do not equate DB commit with fleet convergence.
7. On restart, reconstruct from the authoritative active manifest digest. Never guess based on local journal or sequence number alone.

## Operational qualification still required

- Apply and roll back both dialect migrations on disposable production-version databases.
- Run the ignored KF17 integration tests against real PostgreSQL and MySQL services using platform credentials.
- Kill clients at prepare, commit-before-ack, and post-commit projection boundaries.
- Run concurrent prepare, stale-leader commit, lease-expiry, and database failover tests.
- Verify MySQL account grants and PostgreSQL RLS role behavior in deployment configuration.
- Measure head lock waits, event-history read cost, and activation latency under concurrent fleet polling. `read()` currently verifies event-count continuity, so read cost grows with retained history; define a compaction/partition strategy or a bounded cryptographic checkpoint before the event stream reaches high volume.
- Configure database failover so an acknowledged activation transaction cannot disappear after promotion. PostgreSQL synchronous replication / commit policy and MySQL replication mode must meet the deployment RPO requirement; an asynchronous replica promotion can violate the authority guarantee even when the SQL transaction was correct.


**KF05 grant rollback note:** the PostgreSQL KF17 down migration intentionally retains the platform DML grants on the pre-existing KF05 fencing tables. Those privileges correct the KF05 runtime-role contract and are required by other platform fencing consumers independently of KF17.
