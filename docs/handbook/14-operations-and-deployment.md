# 14. Operations, deployment, scaling and recovery

## 14.1 Deployment topology

KELSON deployments commonly separate these roles even if a small development deployment runs them in one process:

- **API/serving host:** accepts HTTP/realtime traffic, authenticates requests, pins runtime generation and dispatches domain operations.
- **Worker host:** claims and executes durable jobs, outbox relays, workflow steps and compensation work.
- **Control-plane service:** records desired state, activation/rollout authority, fleet membership and trust policy.
- **Database cluster(s):** platform and tenant data, migrations, idempotency, inbox/outbox, workflow and fleet state.
- **Cache/message broker:** coordination, caching and event transport where enabled.
- **Object storage:** documents, exports, assets and immutable release artifacts.
- **Telemetry pipeline:** logs, metrics, traces, audit exports and incident routing.
- **Trust services:** KMS/HSM, identity provider, TPM provider broker, certificate authority and secret manager as required by the selected security profile.

The exact process split is a deployment decision. Security/privilege boundaries should not disappear just because two roles are colocated.

## 14.2 Development services

The repository compose file starts PostgreSQL 16, MySQL 8.4 and MinIO. Use separate databases/volumes for destructive integration tests. Avoid persistent test data leaking between runs. The development credentials are unsafe for production.

## 14.3 Configuration and secrets

Configuration loads defaults, file values and environment overlays, then freezes the resulting configuration. This reduces post-boot mutation and allows a process to reason about one configuration revision. Use a secret resolver/provider for secret material; config should store references or environment-injected values, not raw keys in source control.

Production setup should:

1. Create dedicated database roles and service identities.
2. Install secret material from the approved secret manager/HSM.
3. Validate trust roots and certificate chains.
4. Check environment-specific endpoints and TLS verification.
5. Assert required secrets and provider readiness during boot.
6. Freeze configuration and expose a safe redacted config view for diagnostics.
7. Rotate credentials without logging raw values or breaking in-flight leases.

## 14.4 Health, readiness and observability

Health endpoints should separate process liveness from dependency readiness. A process can be live but not ready to receive protected commands if its database, signer, trust root, module registry or worker claim authority is unavailable.

Sentinel-related packages provide telemetry envelope, classification, fingerprinting, policy pipeline, bounded buffers/WAL, exporter resilience, metrics, tracing and audit schema/retention primitives. Operators should monitor:

- HTTP availability, latency, status class and rejected request budgets;
- database pool saturation, query latency, transaction rollback and replication lag;
- auth/policy deny rate, stale revision and tenant binding failures;
- queue depth, oldest job age, claim renewal, lease loss, retry/dead-letter counts;
- outbox age, publish uncertainty, inbox duplicate/order conflict;
- workflow suspended/expired/recovery/compensation backlog;
- active runtime generation, nodes behind desired state, rollout/rollback status;
- certificate expiry, trust policy epoch, attestation age and key lifecycle;
- telemetry drops/WAL pressure, exporter breaker state and audit chain verification.

Do not put passwords, OTPs, JWTs, private keys, DEKs, secret request bodies or unnecessary personal data into logs/traces.

## 14.5 Worker operations

Before enabling a worker:

- configure worker authentication and the durable claim broker;
- verify DB principal and job tenant binding;
- run claim/lease renewal and crash-restart tests;
- confirm handler registry/version compatibility;
- set bounded concurrency and lease deadlines;
- configure graceful drain and SIGTERM behavior;
- ensure duplicate job delivery is safe;
- verify dead-letter inspection and governed replay.

The repository documents a current fail-closed condition: the production worker broker/authenticator bootstrap remains unfinished in the tenant worker path. Do not remove the fail-closed behavior to make a demo work.

## 14.6 Database operations

Apply migrations using the dedicated migration owner. Run current migration status, validate both PostgreSQL and MySQL schema parity where supported, and test rollback/forward repair procedures. Confirm RLS and tenant role behavior after deploy. Backups must be encrypted, access-controlled and periodically restored into an isolated environment; an untested backup is not a recovery capability.

## 14.7 Rollout and rollback

A rollout should progress through candidate validation, staging/canary, observation, promotion and fleet reconciliation. Rollback should choose a known-good compatible release and must not bypass database or trust epochs. If a schema migration is irreversible, the recovery strategy may be forward-fix or data restoration rather than code rollback.

Keep an audit trail for who requested, approved and executed rollout and rollback. Dual control may be required for production/security changes. Always compare desired generation against observed node state after a rollout.

## 14.8 Incident response

For a suspected compromise:

1. Preserve immutable logs/audit and artifact evidence.
2. Identify affected principal, tenant, host, generation, release digest and trust epoch.
3. Revoke credentials/certificates/keys through the supported lifecycle path.
4. Fence or quarantine affected nodes before they can commit additional writes.
5. Stop unsafe workers/dispatch paths and drain in-flight operations.
6. Determine whether transactions committed, whether outbox/inbox events were published and whether external effects occurred.
7. Recover via durable receipts/workflow/replay procedures—not manual blind re-execution.
8. Restore/rotate trust roots and protected secrets under controlled approval.
9. Reconcile desired and observed state and validate recovery evidence.
10. Preserve incident artifacts and document the root cause and prevention tests.

## 14.9 Key and certificate lifecycle

KF23 has a separate key-lifecycle runbook. Certificate and recipient key rotation/revocation must be serialized with active release operations and durable grant consumption. Operators need to know which identity epoch/key version is active, what predecessor material remains valid, how recovery is performed and how anti-rollback is enforced. A certificate rotation is not equivalent to replacing a file on disk.

## 14.10 Disaster recovery

Define RPO/RTO and ownership per data domain. Test database backups, object store retention, signing key recovery, trust root restoration, control-plane journal recovery, runtime generation reconstruction and queue/workflow replay. Do not restore an old database snapshot without checking monotonic epochs and anti-rollback state; stale trust/revocation state can re-enable a retired node or key.
