# KF19 Rollout and Legacy Bridge Retirement Runbook

## Preconditions

- KF17, KF18 and KF19 migration artifacts have been reviewed and applied to a backup-verified staging database.
- PostgreSQL or MySQL is the single authority for the target environment; do not run mixed authorities for one serving fleet.
- A complete independent inventory exists for every process that can serve traffic: orchestrator workload IDs, VM/host list, autoscaling groups, static endpoints, sidecars and manually managed nodes.
- The active fleet is known to be stable. Do not seal during a deployment, autoscaling event or incident.
- Database failover and host clock-skew bounds are measured and fit the KF18 admission lease reserve.

## Stage 1 — Prepare database and source

1. Back up the database and record the exact schema version.
2. Apply migrations in order: KF17, KF18, KF19.
3. Verify paired migration checksums and the PostgreSQL/MySQL mirror files.
4. Build the new serving binary with KF18 distributed serving enabled and **without** `legacy-serving-bridge`.
5. Keep the old binary/feature artifact only for a controlled rollback window before the seal. Never use rollback to restore an old process after the seal.

## Stage 2 — Declare the expected fleet

For every stable node ID in the independently reconciled infrastructure inventory:

1. Create exactly one `Expected` member.
2. On the new KF19 process, validate the host identity and create `Enrolled` with a fresh non-nil process incarnation, protocol version 19 or later, and a SHA-256 capability-profile digest.
3. Ensure old process incarnations are drained before enrolling a replacement under the same stable node ID.
4. Verify there are no missing, duplicate, unknown or unexplained endpoints. Do not treat a heartbeat list as a complete inventory.

## Stage 3 — Prove serving readiness

1. Let each enrolled process reconcile the exact KF17 committed generation through KF18.
2. Verify its artifact manifest signature and executable bytes using the deployment's trusted artifact adapter.
3. Verify runtime materialization identity and generation-pinned readiness probes.
4. Confirm durable KF18 `Serving` evidence and a live DB-clock admission lease.
5. Transition fleet membership from `Enrolled` to `Serving`. The adapter itself refuses this transition without KF18 evidence and a live lease.
6. Confirm every intended serving node appears exactly once and every excluded node is explicitly `Retired` without a live lease.

## Stage 4 — Review and seal

1. Read the authoritative fleet status and independently recompute the canonical sorted-node inventory SHA-256.
2. Compare it with infrastructure inventory, expected DNS/LB targets, orchestrator desired replicas and actual running process inventory.
3. Require zero unexplained nodes and zero unexplained endpoints.
4. Call `seal_legacy_bridge(authority_key, expected_membership_epoch, expected_inventory_sha256)` through the authorized fleet-administration path.
5. Verify `legacy_bridge_sealed=true`, `inventory_complete=true`, and the immutable `legacy_bridge_sealed` event exists.
6. Record the roster digest, membership epoch, binary build IDs, operator change ticket, database migration version and evidence references in the release record.

The DB method does not know which operator approved the inventory. Production administration must authenticate/authorize the caller and retain an external approval record. Database role identity alone is not human approval evidence.

## Stage 5 — Retire legacy processes

1. Confirm every traffic-serving process already uses a build compiled without `legacy-serving-bridge`; otherwise the initial seal preconditions have not been met.
2. Verify no old listener, service unit, container image, autoscaling template or stale VM can restart a legacy process. This is an external host/orchestrator check, not a database guarantee.
3. Check load balancer/orchestrator endpoints against the sealed roster.
4. Do not declare retirement solely from source feature flags or deployment desired state. Confirm actual process/build identity on the hosts.
5. After seal, do not roll back to a legacy bridge binary. Roll forward with KF19-compatible builds or keep traffic blocked.

## Stage 6 — Operate roster changes

A new node addition changes the roster digest. It causes `inventory_complete=false` and blocks admission acquisition/renewal and KF17 cutover until re-attestation.

1. Add the new stable node as `Expected`.
2. Enroll it with a fresh process incarnation and protocol/capability evidence.
3. Keep it non-serving until the roster has been reviewed.
4. Read and independently verify the new digest and fleet epoch.
5. Re-attest with `seal_legacy_bridge` at the current epoch. Because the seal is sticky, the event is `inventory_attested`; the legacy bridge remains retired.
6. Only after re-attestation may the new node acquire its serving admission lease.

To replace a process under an existing stable node ID, transition the old incarnation through `Draining` and `Drained`, then explicitly transition `Drained -> Enrolled` with the new incarnation. A Drained state is not automatically undone by reconciliation.

## Emergency actions

- Suspected node compromise: transition to `Quarantined` with a bounded reason code (the adapter preserves any outstanding DB lease expiry while denying all further renewals), block locally, revoke credentials/identity externally, and rotate the node incarnation only through retirement and re-enrollment policy.
- Database outage: do not issue local bypass leases. Existing nodes stop at their local lease deadlines.
- Incomplete or disputed inventory: do not seal or re-attest. Keep affected serving paths blocked and reconcile the external inventory first.
- Failed migration or uncertain commit: preserve the database, stop rollout, inspect migration state and append-only event histories, and use the migration recovery procedure. Do not manually edit fleet projections or event tables.
