#!/usr/bin/env python3
"""Source-level KF09 security guard; not a substitute for Rust/DB execution."""
from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CHECKS: list[tuple[str, bool]] = []


def read(rel: str) -> str:
    path = ROOT / rel
    if not path.is_file():
        raise SystemExit(f"required source missing: {rel}")
    return path.read_text(encoding="utf-8")


def check(name: str, condition: bool) -> None:
    CHECKS.append((name, bool(condition)))

jwt = read("platform/eghil-http/src/jwt.rs")
tokens = read("platform/eghil-tokens/src/jwt_revocation.rs")
pg = read("crates/adapters/src/database/postgres/jwt_revocation_store.rs")
my = read("crates/adapters/src/database/mysql/jwt_revocation_store.rs")
boot = read("examples/eghil-host-demo/src/lib.rs")
graph = read("examples/eghil-host-demo/src/graph_routes.rs")
auth = read("examples/eghil-host-demo/src/auth_routes.rs")
routes = read("examples/eghil-host-demo/src/routes.rs")
federation = read("crates/platform-services/src/identity/federation.rs")
manifest = read("database/migrations-pairs/manifest.toml")
authorization_domain = read("platform/eghil-identity/src/authorization.rs")
authorization_policy = read("platform/eghil-policies/src/lib.rs")
pg_authorization = read("crates/adapters/src/database/postgres/authorizationstore.rs")
my_authorization = read("crates/adapters/src/database/mysql/authorizationstore.rs")
identity_host = read("examples/eghil-host-demo/src/host.rs")
authorization_admin_service = read("crates/platform-services/src/identity/authorization.rs")
pg_auth_migration = read("database/migrations-pairs/20261122000004_kf09_authorization_grants.up.sql")
my_auth_migration = read("database/migrations-pairs/20261122000004_kf09_authorization_grants.mysql.up.sql")
identity_graph = read("examples/eghil-host-demo/src/graph_routes.rs")
mysql_pool = read("crates/adapters/src/database/mysql/mod.rs")
authorization_migration = read("database/migrations-pairs/20261122000004_kf09_authorization_grants.up.sql")

check("JWT requires HS256 and rejects critical/unsupported header extensions",
      '!= Some("HS256")' in jwt and 'header.get("crit").is_some()' in jwt)
check("JWT keyring enforces >=256-bit HMAC keys and bounded KID set",
      "MIN_HMAC_KEY_BYTES: usize = 32" in jwt and "keys.len() > 16" in jwt)
check("JWT validates issuer and audience policy", "expected_issuer" in jwt and "expected_audience" in jwt)
check("JWT enforces issued-at, expiry, nbf, jti and bounded lifetime",
      all(x in jwt for x in ["claims.iat", "claims.exp", "claims.nbf", "claims.jti", "max_lifetime_seconds"]))
check("JWT rejects future iat", "|| iat > now" in jwt)
check("JWT verifier performs JTI and subject revocation lookups",
      "is_revoked(issuer, jti, now)" in jwt and "is_subject_revoked" in jwt)
check("JWT revocation store is fail-closed on storage errors",
      "map_err(pg)" in pg and "map_err(my)" in my and "?" in jwt[jwt.find("is_revoked(issuer, jti, now)"):jwt.find("Ok(claims)")])
check("JWT explicit revocation is issuer/JTI scoped",
      "PRIMARY KEY (issuer, jti)" in read("database/migrations-pairs/20261122000001_jwt_token_revocations.up.sql"))
check("JWT subject revocation uses issuer/subject cutoff",
      "is_subject_revoked" in tokens and "revoke_subject" in tokens
      and "PRIMARY KEY (issuer, subject)" in read("database/migrations-pairs/20261122000002_jwt_subject_revocations.up.sql"))
check("PostgreSQL durable revocation adapter implements both revocation forms",
      "impl JwtRevocationStore for PgJwtRevocationStore" in pg and "fn revoke_subject" in pg)
check("MySQL durable revocation adapter implements both revocation forms",
      "impl JwtRevocationStore for MySqlJwtRevocationStore" in my and "fn revoke_subject" in my)
check("Production host refuses process-local JWT revocation store",
      "None if matches!(env, Environment::Dev | Environment::Test)" in boot
      and "durable database-backed JWT revocation store outside dev/test" in boot)
check("Migration manifest registers both JWT revocation migrations and dialect files",
      all(name in manifest for name in ["20261122000001_jwt_token_revocations", "20261122000002_jwt_subject_revocations"]))
check("Password reset revokes subject JWTs as well as PAT/session credentials",
      "jwt.revoke_subject(&principal.to_string())?" in auth and "delete_principal_sessions" in auth)
check("Logout propagates token/session revocation failures",
      "failure.get_or_insert(error)" in auth and "session logout could not revoke server-side session" in auth)
check("Shared identity resolver rechecks active principal and membership",
      ".by_id(resolved.principal_id)?" in graph and "active_for(resolved.principal_id, tenant)?.is_none()" in graph)
check("Direct session-consuming routes are protected by a pre-handler live-session layer",
      "live_session_authority" in routes and "routes::live_session_authority" in boot)
check("Stale session authority is removed and cookie cleared",
      "extensions_mut().remove::<ResolvedSession>()" in routes and "middleware.clear_cookie()" in routes)
check("Malformed present JWT tenant claim is rejected, not defaulted",
      "Some(raw) => Some(TenantId::from_uuid(uuid::Uuid::parse_str(raw).ok()?))" in graph)
check("Malformed tenant PAT labels are rejected",
      "fn tenant_from_label(" in graph and "map_err(|_| eghil_foundation::AppError::unauthenticated())?" in graph)
check("PAT/JWT resolver checks principal validity",
      "if !principal.is_valid()" in graph)
check("Production/Staging self-service registration cannot create arbitrary tenant membership",
      "fn resolve_registration_tenant(" in auth
      and "public self-service registration cannot grant tenant membership outside dev/test" in auth
      and "resolve_registration_tenant(" in auth[auth.find("\nasync fn register("):auth.find("\nasync fn login(")])
check("Authentication route documentation reflects optional inbound JWT verification",
      "Optional inbound HS256 JWT interoperability" in auth and "JWT stays out of scope" not in auth)
check("Production/staging authorization snapshots fail closed without per-principal grants",
      "production/staging capability snapshots are empty" in boot
      and "if matches!(env, Environment::Dev | Environment::Test)" in boot
      and "Vec::new()" in boot[boot.find("production/staging capability snapshots are empty")-300:boot.find("let route_inventory")])
check("Durable staging/production sessions require a stable >=256-bit session secret",
      "EGHIL_SESSION_SECRET is required when sessions are enabled in staging/production" in boot
      and "raw.as_bytes().len() < 32" in boot
      and "session_secret(&env, sessions_enabled)" in boot)
check("Session-secret boot policy has environment-specific Rust tests",
      "durable_session_secret_is_mandatory_outside_dev_test" in boot
      and "ephemeral_session_secret_is_limited_to_dev_test_or_disabled_sessions" in boot)
check("Scope graph tenant boundary guards remain in source",
      "p.tenant_id != tenant_id" in read("platform/eghil-scopes/src/lib.rs"))
check("Federation verifier performs real Ed25519 JWS signature verification",
      "UnparsedPublicKey::new(&ED25519" in federation and "verify(signing_input.as_bytes(), &signature)" in federation)
check("Federation claims cannot be caller-forged through a signature_valid boolean",
      "pub struct VerifiedFederatedClaims" in federation and "signature_valid: bool" not in federation
      and "VerifiedFederatedClaims" in federation)
check("Federation bounds algorithms, token size, key count, group rules and claim lifetimes",
      all(value in federation for value in ["MAX_FEDERATED_TOKEN_BYTES", "MAX_JWKS_KEYS", "MAX_GROUP_MAPPING_RULES", "MAX_TOKEN_LIFETIME_SECONDS", "AlgorithmNotAllowed"])
      and "duplicate federation group mapping rule" in federation)
check("Federation has real Ed25519 signed-token, tamper and expiry tests",
      all(value in federation for value in ["Ed25519KeyPair::generate_pkcs8", "SignatureInvalid", "wrong_aud", "expired_wrong_audience_and_oversized_mapping_rules"]))
check("Stale session revocation failure rejects the request", 
      "stale identity session could not be revoked; request rejected" in routes and "return response;" in routes)
check("Delegation child cannot outlive parent and execution binds tenant/agent",
      "ChildExpiryExceedsParent" in read("crates/kernel/src/agent/delegation.rs")
      and "self.grant.target_agent != self.agent_id || self.grant.tenant_id != self.tenant_id" in read("crates/runtime/src/agent/execution.rs"))
delegation_service = read("crates/platform-services/src/identity/delegation.rs")
delegation_kernel = read("crates/kernel/src/agent/delegation.rs")
check("Delegation execution resolves authoritative grant before every protected tool boundary",
      "resolve_live_grant" in read("crates/runtime/src/agent/execution.rs")
      and read("crates/runtime/src/agent/execution.rs").count("self.validate_delegation_context(resolver)") >= 3
      and "now: time::OffsetDateTime" not in read("crates/runtime/src/agent/execution.rs"))
check("Delegation service validates complete persisted parent chain and tombstone revocation",
      "fn resolve_chain" in delegation_service and "parent_record.revoked_at.is_some()" in delegation_service
      and "current_depth" in delegation_service)
check("Delegation child immutably records delegating parent agent identity",
      "delegated_by_agent: Some(self.target_agent)" in delegation_kernel
      and "child.delegated_by_agent != Some(parent.target_agent)" in delegation_service)
check("Delegation service does not trust caller-provided authorization time",
      "OffsetDateTime::now_utc()" in delegation_service
      and "now: OffsetDateTime" not in delegation_service[delegation_service.find("pub fn issue_root"):delegation_service.find("pub fn validate_root_grant")]
      and "now: time::OffsetDateTime" not in read("crates/runtime/src/agent/execution.rs"))
check("Agent tool steps require the Running state; Created/Authorized cannot execute tools",
      "if self.state != AgentExecutionState::Running" in read("crates/runtime/src/agent/execution.rs")
      and "AgentExecutionState::AwaitingTool { tool_name: tool_name.to_string() }" in read("crates/runtime/src/agent/execution.rs"))
check("Session idle and absolute expiry are inclusive at exact deadline",
      ">= duration_from_secs_saturating(policy.idle_secs)" in read("platform/eghil-sessions/src/lib.rs")
      and ">= duration_from_secs_saturating(policy.absolute_secs)" in read("platform/eghil-sessions/src/lib.rs")
      and "idle_and_absolute_expiry_are_inclusive_at_the_deadline" in read("platform/eghil-sessions/src/lib.rs"))
check("Agent execution cannot complete before Running or accept unbounded control summaries",
      "if self.state != AgentExecutionState::Running" in read("crates/runtime/src/agent/execution.rs")
      and "summary.len() > 4_096" in read("crates/runtime/src/agent/execution.rs")
      and "InvalidSummary" in read("crates/runtime/src/agent/execution.rs")
      and "execution_cannot_complete_before_it_is_running" in read("crates/runtime/tests/agent_execution_tests.rs")
      and "completion_rejects_unbounded_or_control_character_summary" in read("crates/runtime/tests/agent_execution_tests.rs"))
check("Delegation mutation API is not publicly callable without host-verified actor integration",
      "pub(crate) fn issue_root" in delegation_service
      and "pub(crate) fn delegate" in delegation_service
      and "pub(crate) fn revoke" in delegation_service
      and "raw principal UUID or" in delegation_service)
check("Delegation grants are tenant-bound with composite parent foreign key on both SQL engines",
      "FOREIGN KEY (tenant_id, parent_grant_id)" in read("database/migrations-pairs/20261122000003_delegation_grants.up.sql")
      and "FOREIGN KEY (tenant_id, parent_grant_id)" in read("database/migrations-pairs/20261122000003_delegation_grants.mysql.up.sql"))
check("PostgreSQL delegation grants enforce RLS tenant context",
      "ENABLE ROW LEVEL SECURITY" in read("database/migrations-pairs/20261122000003_delegation_grants.up.sql")
      and "set_config('eghil.tenant_id', $1, true)" in read("crates/adapters/src/database/postgres/delegationstore.rs"))
check("Delegation child issuance locks full ancestor chain against concurrent revocation",
      all("FOR UPDATE" in read(f"crates/adapters/src/database/{driver}/delegationstore.rs") for driver in ("postgres", "mysql"))
      and "validate_child_grant(&parent.grant, &child, created_at)" in read("crates/adapters/src/database/postgres/delegationstore.rs")
      and "validate_child_grant(&parent.grant, &child, created_at)" in read("crates/adapters/src/database/mysql/delegationstore.rs"))
check("Delegation DB rows are immutable except for one-way revocation tombstone",
      "kf09_guard_delegation_grant_mutation" in read("database/migrations-pairs/20261122000003_delegation_grants.up.sql")
      and "OLD.revoked_at IS NOT NULL" in read("database/migrations-pairs/20261122000003_delegation_grants.up.sql")
      and "trg_delegation_grants_no_delete" in read("database/migrations-pairs/20261122000003_delegation_grants.mysql.up.sql"))
check("Host registers durable DelegationAuthorityService and refuses production memory fallback",
      "DelegationAuthorityProvider" in read("examples/eghil-host-demo/src/lib.rs")
      and "identity.delegation_authority" in read("examples/eghil-host-demo/src/host.rs")
      and "production delegated authority requires a durable" in read("examples/eghil-host-demo/src/host.rs"))
check("Delegation persistence uses immutable payload digest and retained revocation tombstone",
      "grant_digest" in read("crates/adapters/src/database/postgres/delegationstore.rs")
      and "grant_digest" in read("crates/adapters/src/database/mysql/delegationstore.rs")
      and "SET revoked_at" in read("crates/adapters/src/database/postgres/delegationstore.rs"))
check("Federation identity guard only claims a verified EdDSA JWS subset",
      "EdDSA/Ed25519" in federation and "OIDC discovery" in federation)


check("Authorization domain separates membership from direct and role-derived grants",
      all(token in authorization_domain for token in ["AuthorizationRole", "RoleCapabilityGrant", "MembershipRoleAssignment", "DirectCapabilityGrant", "EffectiveAuthorization"]))
check("Authorization grants are validated with bounded canonical capability and ABAC fields",
      "MAX_GRANT_CONDITIONS_BYTES" in authorization_domain
      and "resource.operation form" in authorization_domain
      and '"eq" | "in" | "lte" | "gte"' in authorization_domain)
check("Authorization store port exposes role, direct-grant, revoke and hydrate operations",
      all(f"fn {name}" in authorization_domain for name in ["create_role", "grant_role_capability", "assign_role", "revoke_role_capability", "revoke_role_assignment", "grant_capability", "revoke_capability", "hydrate"]))
check("PostgreSQL authorization store uses RLS tenant context and DB-clock grant filtering",
      "set_config('eghil.tenant_id', $1, true)" in pg_authorization
      and "clock_timestamp()" in pg_authorization
      and "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ" in pg_authorization)
check("MySQL authorization store predicates every grant read/write by tenant and uses DB clock",
      all("tenant_id" in my_authorization.split("fn " + method, 1)[1].split("\n    fn ", 1)[0] for method in ["create_role", "grant_role_capability", "assign_role", "revoke_role_capability", "revoke_role_assignment", "grant_capability", "revoke_capability", "hydrate"])
      and my_authorization.count("tenant_id = ?") >= 8
      and "UTC_TIMESTAMP(6)" in my_authorization
      and "SET SESSION TRANSACTION ISOLATION LEVEL REPEATABLE READ" in mysql_pool)
check("Both SQL adapters reject new grants that already carry revocation tombstones",
      "new role capability grant cannot start revoked" in pg_authorization
      and "new role capability grant cannot start revoked" in my_authorization
      and "new direct capability grant cannot start revoked" in pg_authorization
      and "new direct capability grant cannot start revoked" in my_authorization)
check("Authorization grant schema has tenant-composite foreign keys, tombstones, RLS and revision triggers",
      "FOREIGN KEY (tenant_id, membership_id)" in authorization_migration
      and "authorization_roles_tenant_isolation" in authorization_migration
      and "kf09_bump_authorization_revision" in authorization_migration
      and "RETURN NULL;" in authorization_migration)
check("Authorization migration is registered with both PostgreSQL and MySQL variants",
      "20261122000004_kf09_authorization_grants" in manifest
      and (ROOT / "database/migrations-pairs/20261122000004_kf09_authorization_grants.mysql.up.sql").is_file()
      and (ROOT / "database/migrations-pairs/20261122000004_kf09_authorization_grants.down.sql").is_file())
check("Policy decision evaluates OR-of-AND grant conditions and fails closed on missing attributes",
      "grant_paths.iter().any" in authorization_policy
      and "condition_holds(condition, input.attributes)" in authorization_policy
      and "policy.grant-condition" in authorization_policy)
check("Authorization revision is read from the authoritative store for every policy authorization decision",
      "self.engine.refresh_authorization_revision()" in authorization_policy
      and "reader.current_revision()?" in authorization_policy)
check("Durable authorization snapshot hydrator pins membership, grants, conditions, scope and expiry",
      "pub struct AuthorizationSnapshotHydrator" in authorization_policy
      and "memberships.active_for(principal, tenant)?" in authorization_policy
      and "self.grants.hydrate(tenant, membership.id)?" in authorization_policy
      and "capability_condition_sets: condition_sets" in authorization_policy
      and "valid_until: effective.next_expiry" in authorization_policy)
check("Identity provider selects durable grants and registers hydrator on both SQL engines",
      "PgAuthorizationGrantStore::new(pool.clone())" in identity_host
      and "MySqlAuthorizationGrantStore::new(pool.clone())" in identity_host
      and '"identity.authorization_hydrator"' in identity_host)
check("Production login and JWT bearer paths hydrate only durable principal grants",
      "durable authorization hydrator is not configured" in read("examples/eghil-host-demo/src/auth_routes.rs")
      and "hydrator.hydrate(principal, tenant)" in read("examples/eghil-host-demo/src/auth_routes.rs")
      and "hydrator.hydrate(principal, tenant)" in identity_graph
      and "self.env, eghil_config::Environment::Dev | eghil_config::Environment::Test" in identity_graph)
check("In-memory authorization fixture allows capability regrant only after old grant tombstoned",
      "row.revoked_at.is_none()" in authorization_domain
      and "revoked_role_capability_does_not_block_regrant" in authorization_domain)
check("PostgreSQL and MySQL authorization revision conversion rejects negative values",
      "u64::try_from(revision)" in pg_authorization
      and "u64::try_from(revision)" in my_authorization)
check("Authorization mutations are exposed only through a verified-host, policy-authorized administration service",
      "context.ensure_verified_host()?" in authorization_admin_service
      and "self.authorization.authorize(context" in authorization_admin_service
      and '"identity.authorization_admin"' in identity_host
      and "AuthorizationAdministrationService::new" in identity_host)
check("Authorization administration derives actors from verified context, not caller-supplied actor IDs",
      "role.created_by = Some(actor)" in authorization_admin_service
      and "grant.granted_by = Some(actor)" in authorization_admin_service
      and "assignment.assigned_by = Some(actor)" in authorization_admin_service)
check("Authorization SQL adapters use database time for immutable grant creation and enforce future expiry",
      "SELECT clock_timestamp()" in pg_authorization
      and "SELECT UTC_TIMESTAMP(6)" in my_authorization
      and "role assignment expiry must be after database time" in pg_authorization
      and "capability grant expiry must be after database time" in my_authorization)
check("Authorization schema persists creator/granter identity and immutably protects the audit attribution",
      "created_by UUID REFERENCES principals(id)" in pg_auth_migration
      and "granted_by UUID REFERENCES principals(id)" in pg_auth_migration
      and "ROW(NEW.tenant_id, NEW.id, NEW.role_key, NEW.display_name, NEW.created_by, NEW.created_at)" in pg_auth_migration
      and "NEW.granted_by" in pg_auth_migration
      and "created_by BINARY(16) NULL" in my_auth_migration
      and "granted_by BINARY(16) NULL" in my_auth_migration)

check("Authorization mutations append attributed audit events in the same SQL transaction",
      all(token in pg_authorization for token in ["async fn append_audit", "authorization_audit_events", "require_active_actor_membership", '"capability.revoked"'])
      and all(token in my_authorization for token in ["async fn append_audit", "authorization_audit_events", "require_active_actor_membership", '"capability.revoked"']))
check("Authorization audit database triggers require active tenant actors and prohibit update/delete",
      all(token in pg_auth_migration for token in ["trg_authorization_audit_actor", "trg_authorization_audit_no_update", "trg_authorization_audit_no_delete", "authorization audit actor must be an active tenant member"])
      and all(token in my_auth_migration for token in ["trg_authorization_audit_actor", "trg_authorization_audit_no_update", "trg_authorization_audit_no_delete", "authorization audit actor must be an active tenant member"]))
check("Authorization role activation passes the actor derived from verified host context",
      "let (actor, tenant) = self.require_actor(context, ROLE_MANAGE)?;" in authorization_admin_service
      and "self.store.set_role_active(tenant, role_id, active, actor)" in authorization_admin_service)
check("MySQL authorization rollback drops distinct foreign keys exactly once",
      read("database/migrations-pairs/20261122000004_kf09_authorization_grants.mysql.down.sql").count("DROP FOREIGN KEY fk_capability_grants_granted_by") == 1)


limiter_port = read("platform/eghil-core/src/secret.rs")
redis_limiter = read("crates/adapters/src/coordination/rate_limit.rs")
http_middleware = read("platform/eghil-http/src/middleware.rs")
http_catalog = read("platform/eghil-http/src/middleware_catalog.rs")
credential_routes = read("examples/eghil-host-demo/src/auth_routes.rs")
check("Rate-limit port is async and distinguishes quota denial from backend failure",
      "BoxFuture<'a, Result<bool, AppError>>" in limiter_port)
check("Redis rate limiter uses one atomic Lua operation and Redis server time",
      "redis.call('TIME')" in redis_limiter and 'redis::cmd("EVAL")' in redis_limiter
      and "redis.call('HSET'" in redis_limiter and "redis.call('PEXPIRE'" in redis_limiter)
check("Redis rate-limit identifiers are SHA-256 hashed and namespaced under a hash tag",
      "Sha256::digest(raw.as_bytes())" in redis_limiter and 'format!("{prefix}{{{encoded}}}:bucket")' in redis_limiter)
check("Redis limiter refuses eviction-prone or unbounded memory configurations",
      "validate_redis_memory_policy(&info)?" in redis_limiter
      and 'policy != "noeviction"' in redis_limiter and "maxmemory == 0" in redis_limiter)
check("Redis limiter has bounded connect, probe and command deadlines",
      "REDIS_CONNECT_TIMEOUT" in redis_limiter and "REDIS_COMMAND_TIMEOUT" in redis_limiter
      and "Redis rate-limit operation timed out" in redis_limiter)
check("Redis bucket retention outlives a full refill window and resists clock rollback",
      "refill_window_ms" in redis_limiter and "math.max(now_ms, updated_ms)" in redis_limiter)
check("Redis adapter includes an explicit ignored live multi-connection atomicity test",
      "redis_enforces_shared_atomic_bucket_across_connections" in redis_limiter
      and "requires a dedicated live Redis instance" in redis_limiter)
check("Admission and named route throttles use the same peer-aware client identity",
      "client_key_with_peer(req.headers(), &state.trusted, peer)" in http_middleware
      and "client_key_with_peer(req.headers(), &rt.trusted_proxies, peer)" in http_catalog)
check("Client-controlled forwarded identity is ignored without a verified socket peer",
      "let Some(peer) = peer else" in http_middleware and "if !trusted.contains(&peer_text)" in http_middleware
      and 'get(header::HeaderName::from_static("x-rate-key"))' not in http_middleware)
client_key_impl = http_middleware[http_middleware.find("pub fn client_key_with_peer("):http_middleware.find("#[derive(Clone)]\npub(crate) struct RateLimitState")]
check("Caller-selected bearer token text cannot rotate source-IP rate-limit buckets",
      "header::AUTHORIZATION" not in client_key_impl and "peer:{peer_text}" in client_key_impl)
check("Credential throttling applies independent hashed identity, source and pair buckets",
      'format!(\"auth:identity:v1:{}\"' in credential_routes and 'format!(\"auth:source:v1:{}\"' in credential_routes
      and 'format!(\"auth:pair:v2:{}\"' in credential_routes
      and "state.throttle_store.take(&key, capacity, refill_per_sec).await" in credential_routes
      and "sha256_hex(&normalized_identifier)" in credential_routes
      and "sha256_hex(source_identity)" in credential_routes
      and "sha256_hex(&pair_material)" in credential_routes
      and "credential_throttle_dimensions_are_independent_and_privacy_preserving" in credential_routes)
check("Credential throttle backend failures are exposed as 503, distinct from quota exhaustion",
      "StatusCode::SERVICE_UNAVAILABLE" in credential_routes
      and "rate-limit service is temporarily unavailable" in credential_routes
      and "too many login attempts" in credential_routes)
check("Password-reset and verification requests remain enumeration-safe when quota is exhausted",
      credential_routes.count("let allowed = match credential_throttle_allowed") == 2
      and "if allowed {" in credential_routes)
check("Production/Staging boot requires the shared Redis rate-limit backend",
      "Staging/Prod requires EGHIL_RATE_LIMIT_REDIS_URL or REDIS_URL" in boot
      and "adapters::RedisRateLimitStore::new(&url).await" in boot)
check("Admission, named middleware and credential routes share the exact same store Arc",
      "let throttle_store = rate_limit_store.clone();" in boot
      and "rate_limit_store: Some(rate_limit_store.clone())" in boot
      and "throttle_store: throttle_store.clone()" in boot)
check("Host binds actual TCP peer identity into every request before trusting proxy headers",
      "stream.peer_addr().ok()" in read("examples/eghil-host-demo/src/lib.rs")
      and "extensions_mut().insert(axum::extract::ConnectInfo(peer))" in read("examples/eghil-host-demo/src/lib.rs"))

failed = [name for name, ok in CHECKS if not ok]
for name, ok in CHECKS:
    print(f"{'PASS' if ok else 'FAIL'} {name}")
print(f"KF09 source guard: {len(CHECKS)-len(failed)}/{len(CHECKS)} checks passed")
if failed:
    sys.exit(1)
