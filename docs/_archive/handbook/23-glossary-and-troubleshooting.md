# 23. Glossary and troubleshooting

## 23.1 Glossary

| Term | Meaning in KELSON |
|---|---|
| Adapter | Concrete provider for an application/platform port, such as PostgreSQL or Redis |
| Activation fence | Monotonic authority token preventing stale hosts/controllers from committing after newer activation |
| Actor | Entity performing an operation; may be a user, service or delegated agent |
| AAD | Authenticated Additional Data bound to AEAD ciphertext but not encrypted itself |
| ApplicationPlan | Compiled plan derived from a validated platform graph/middleware catalog |
| Artifact | Versioned executable or data package identified by digest and release metadata |
| Capability | Named permission required to invoke an operation |
| Control plane | Durable desired-state, activation, trust and rollout authority |
| Data plane | Serving/runtime path that executes admitted work |
| DEK | Data-encryption key used to encrypt artifact content |
| ExecutionContext | Trusted, request/job-scoped identity, tenant, revision and correlation context |
| Fence/fencing token | Monotonic value used to reject work from stale lease owners |
| Generation | Immutable runtime snapshot pinned by in-flight requests/jobs |
| HPKE | Hybrid Public Key Encryption; protocol used for envelope-encrypting a small DEK to a recipient public key |
| Inbox | Durable consumer-side deduplication and ordering ledger |
| KELSA | Encrypted artifact format/implementation name in the KF23 source |
| KF | KELSON engineering milestone/workstream identifier |
| Manifest | Declarative package/module/release metadata used for validation and composition |
| Membership | Durable association between a principal and a tenant/organization with a status |
| mTLS | Mutual TLS: both sides authenticate using certificates |
| No-rebuild | Host activates a new verified runtime/module generation without rebuilding the host binary; requires full integration and proof |
| Outbox | Durable event intent committed with business data mutation |
| Principal | Authenticated identity represented by the security system |
| Provider | Lifecycle component that initializes and publishes typed services |
| RLS | Database Row-Level Security policies enforcing row access at the database boundary |
| Scope | Allowed region/path of a resource hierarchy |
| Sentinel | KELSON observability/telemetry pipeline family |
| Tenant | Logical customer/workspace boundary for data and operations |
| TCB | Trusted Computing Base; code whose correctness is security-critical |
| WASM | WebAssembly execution format used for constrained module/plugin execution |

## 23.2 Common troubleshooting

### KF-00 audit says a manifest or package is missing

Run the audit and inspect the exact finding path. Do not remove a workspace member or lockfile entry to silence it. Restore the correct source package or deliberately retire it through a reviewed migration, update consumers and policy, regenerate lock/evidence and rerun KF-00.

### KF-01 architecture guard is blocked

Inspect `target/kf01/architecture-report.json`, `deps-policy.toml`, package ownership and exception registers. Each unreviewed dependency edge requires an explicit policy decision. Warnings for unassigned owner or canonicality do not become acceptable merely because there is no dependency cycle.

### Application boots but a module is not loaded

Check the host composition path, `packages.toml`, package/module path resolution from the configured application root, artifact existence, manifest sidecar equality, ABI/feature flags and graph validation. The P0 fix wires the public builder's `discover_modules(application_root)` into `prepare()`; if modules are still absent, inspect the configured root and the discovery/graph error rather than assuming an empty graph is intentional.

### Request receives 401 for tenant route

Check that authentication middleware actually inserts a trusted `TenantId` before tenant resolution. A client-supplied tenant header is not proof. Do not “fix” the failure by parsing the header directly.

### Request receives 403 for a tenant header

Compare the header hint with the tenant bound to the verified credential and membership. Confirm the user's active membership; do not widen the role or bypass middleware to suppress the rejection.

### Database connection works but RLS blocks query

Verify database role, tenant binding lifecycle, grants, policy for the table and whether the connection was returned to the pool with cleared state. Check the actual session principal; never grant `BYPASSRLS` to make an application query work.

### Worker does not claim jobs

Confirm worker authenticator, job claim broker, DB role, lease configuration and queue registration. The current worker path intentionally fails closed where trusted bootstrap is absent; do not enable a process-local claim fallback in production.

### Outbox event repeats

Inspect publisher acknowledgement uncertainty, lease expiry, delivery identity and consumer inbox dedupe. A repeat can be expected after uncertain publish. The consumer effect must be idempotent and the inbox cursor must preserve aggregate ordering.

### Workflow is stuck in waiting/recovery

Use the workflow/operator recovery runbooks. Inspect durable timer/event-wait, job claim, compensation and approval state. Do not manually mutate workflow rows or replay steps without the governed recovery path.

### Release activation refuses candidate

Inspect release signature, digest, trust-root role, revocation list, manifest/schema compatibility, required evidence receipts, policy epoch, generation and current fencing token. A valid signature alone does not override an incompatible migration or failed attestation.

### KF23 key-agent refuses key release

Check the current signed grant, challenge/evidence binding, certificate fingerprint mapping, host identity epoch, tenant/authority/node scope, recipient key digest, grant expiry/replay state, activation fence and policy epoch. Do not bypass the peer resolver or retry a consumed grant with a different envelope.

### Docs claim a feature exists but a live path fails

Locate whether the claim comes from a trait, in-memory fake, feature-gated module, static source test, live integration test or production run. Record the evidence level and update the handbook/status. Do not patch around an unresolved authority or qualification boundary.

## 23.3 Escalation data to collect

For an incident or failed gate, collect:

- source archive digest and commit (if Git metadata exists);
- package/version/feature and runtime generation;
- environment, region, host/node and service identity;
- command, timestamp and exit status;
- redacted config revision and relevant provider versions;
- request/operation/correlation ID;
- principal/tenant identifiers only in approved protected incident channels;
- relevant grant/challenge/fence/policy epoch identifiers (never secrets or raw key material);
- raw logs/reports and their digests;
- whether the issue reproduced after restart or on another node.

Never attach unredacted passwords, OTPs, bearer tokens, private keys, DEKs, HSM PINs or patient/customer data to an ordinary ticket.
