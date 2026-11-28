# 8. Data, persistence and infrastructure adapters

## 8.1 Ports and adapters

Application and domain code should depend on data contracts, not directly on a particular database driver. The granular packages define contracts for models/entities, queries, transactions, storage, cache, search and events. `crates/adapters` groups the concrete infrastructure adapters behind feature flags.

The `keel` facade intentionally does not re-export a concrete PostgreSQL or MySQL engine. An application chooses the required adapter in its own composition root. This keeps the application-facing contract stable when the underlying infrastructure changes.

## 8.2 Adapter feature matrix

The current `crates/adapters/Cargo.toml` declares these principal features:

| Feature | Intended responsibility | Qualification requirement |
|---|---|---|
| `postgres` | PostgreSQL persistence and associated platform stores | PostgreSQL version, migrations, role grants, RLS, transaction/concurrency tests |
| `mysql` | MySQL persistence and associated platform stores | MySQL version, migration parity, tenant schema/principal routing and transaction tests |
| `redis` | Redis-backed messaging/cache/coordination integrations | Redis topology, persistence/failover, lease/fencing and outage tests |
| `identity` | Identity persistence adapters | Credential/session lifecycle and revocation tests |
| `kf23-key-agent-postgres` | KF23 key-agent PostgreSQL store/resolver paths | Dedicated role, TLS peer identity, SQL tests, replay/crash tests |
| `kf23-key-agent-mysql` | KF23 key-agent MySQL store/resolver paths | Dedicated DB principal and live MySQL qualification |

Feature names are manifest declarations. They do not imply that the feature is active in a consumer binary or that its external service has been qualified.

## 8.3 PostgreSQL roles and privilege planes

`database/roles.sql` separates database ownership and runtime identities. The current source creates:

- `kelson_owner`: owns schema objects and runs migrations; not the ordinary application runtime.
- `kelson_platform`: platform-plane runtime; no DDL, no `BYPASSRLS`.
- `kelson_trust_verifier`: isolated verifier-plane identity for KF20/KF23 attestation/grant operations.
- `kelson_key_agent`: narrower KF23 key-agent identity, `NOINHERIT`, `NOBYPASSRLS`, and explicitly not a member of the platform or verifier roles.
- `kelson_tenant`: non-login group role; per-tenant login principals are mapped separately.
- `kelson_report`: read-only reporting identity.

Do not share the key-agent or trust-verifier credential with the normal API or general platform runtime. Supply passwords using bootstrap variables/secret management, never by committing them to the repository. Run migration SQL using the owner/migration identity, not the application runtime identity.

## 8.4 PostgreSQL tenant enforcement

PostgreSQL uses RLS policies and the database principal/session state. The role model makes the principal authoritative and treats a context-setting variable only as a consistency hint. Verify the actual connection role and RLS behavior with negative tests: unset tenant, wrong tenant, wrong role, revoked role, direct table access and pooled-connection reuse.

A pooled connection must not carry one tenant's authority into the next borrow. The tenant binding must be set/reset within an appropriately controlled transaction or connection scope, and a failed binding must not return the connection to the pool as usable.

## 8.5 MySQL tenant enforcement

MySQL requires its own tenant isolation contract. The repository includes tenant schema/principal routing and a separately manifested tenant data-plane shipment. Do not assume a PostgreSQL RLS guarantee exists in MySQL. A MySQL tenant pool should be derived from verified context and the currently enrolled tenant mapping; a global shared pool must not become an escape hatch.

The root README documents incomplete consumer migrations for model/read-model/cache/storage/queue and tenant file transfer. It also documents that job execution stays disabled until the trusted worker broker is configured. See the current KF10 architecture/qualification notes.

## 8.6 Migrations and schema evolution

`database/migrations/` contains workspace migration SQL. `database/migrations-pairs/` holds paired PostgreSQL/MySQL forward and reverse migrations for selected newer subsystems, with a manifest. Treat migrations as versioned release artifacts.

A safe migration lifecycle:

1. Review ownership and plane (platform vs tenant vs reporting).
2. Define both dialects or explicitly declare a dialect unsupported.
3. Add forward and reverse migration pair where the paired inventory governs it.
4. Test clean install and upgrade from supported prior schema versions.
5. Test rollback semantics; not all data migrations are safely reversible.
6. Validate constraints, indexes, RLS grants/principals and tenant routing.
7. Deploy expand → dual-compatible code → backfill → verify → contract.
8. Keep database owner credentials isolated and use a migration job with audit evidence.

Do not edit schema manually in production to bypass migrations and durable state-machine constraints.

## 8.7 Cache

Cache ports include named domains such as identity, authorization, configuration, reference, query and edge. Tenant-aware cache keys must include the verified tenant namespace and, where needed, authorization/policy revisions. Avoid caching an authorization allow decision longer than its validity/epoch allows. Invalidation should be durable or reconstructible where stale data could disclose or corrupt tenant state.

Cache contents are optimization, not authority. On cache outage, the application must degrade safely: use an authoritative source or fail closed for security-sensitive decisions.

## 8.8 Object and artifact storage

Storage ports cover objects/documents/images/exports and artifact flows. Production object storage needs authentication, tenant namespace isolation, content-type and size constraints, immutable/conditional publication semantics for release artifacts, server-side encryption policy, retention/lifecycle, integrity digest verification and recovery tests.

The local compose file provides MinIO for development. It is not a production key-management or immutable-storage qualification.

## 8.9 Search and read models

Search contracts include text search, facets, vector and hybrid query shapes, with in-memory reference implementations. A production search adapter must enforce tenant filters server-side, honor data classification and deletion propagation, avoid embedding protected content into ungoverned external services, and define index freshness/consistency. Vector search does not replace relational authorization.

## 8.10 Messaging and notifications

Messaging and notification ports should carry durable event identity, tenant/context identifiers, delivery policy, retry budget and consent. Notifications require recipient preferences, consent status, rate limits, template safety and provider delivery receipt semantics. A successful enqueue is not proof of recipient delivery.

## 8.11 Adapter qualification checklist

- Correct service version and driver configuration.
- TLS and certificate verification in production.
- Dedicated non-privileged credentials and role checks.
- Connection pool isolation and rotation behavior.
- Transaction rollback/uncertain-commit behavior.
- Idempotency, lock ordering and concurrency tests.
- Tenant-bound read/write negative tests.
- Outage, failover, reconnect and backpressure tests.
- Metrics, traces, redaction and audit behavior.
- Backup, restore and disaster recovery test evidence.
