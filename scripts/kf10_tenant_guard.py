#!/usr/bin/env python3
"""KF10 source-contract guard. This is static inspection, not Rust/SQL proof."""
from __future__ import annotations

import argparse
import json
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def read(rel: str) -> str:
    return (ROOT / rel).read_text(encoding="utf-8")


def run_checks() -> dict:
    ownership = read("platform/eghil-ownership/src/lib.rs")
    scopes = read("platform/eghil-scopes/src/lib.rs")
    context = read("platform/eghil-context/src/lib.rs")
    tenancy = read("platform/eghil-tenancy/src/lib.rs")
    lifecycle = read("crates/platform-services/src/tenancy/lifecycle.rs")
    lifecycle_admin = read("crates/platform-services/src/tenancy/lifecycle_admin.rs")
    elevation_admin = read("crates/platform-services/src/tenancy/elevation_admin.rs")
    platform_services_manifest = read("crates/platform-services/Cargo.toml")
    tenant_authority_composition = read("crates/adapters/src/database/tenant_authority.rs")
    adapter_database_mod = read("crates/adapters/src/database/mod.rs")
    platform_policy = read("platform/eghil-policies/src/lib.rs")
    host = read("examples/eghil-host-demo/src/host.rs")
    host_lib = read("examples/eghil-host-demo/src/lib.rs")
    pg_lifecycle_repo = read("crates/adapters/src/database/postgres/tenant_lifecycle.rs")
    mysql_lifecycle_repo = read("crates/adapters/src/database/mysql/tenant_lifecycle.rs")
    pg_elevation_repo = read("crates/adapters/src/database/postgres/elevationstore.rs")
    mysql_elevation_repo = read("crates/adapters/src/database/mysql/elevationstore.rs")
    elevation_contract = read("platform/eghil-elevation/src/lib.rs")
    common_lifecycle_codec = read("crates/adapters/src/database/tenant_lifecycle.rs")
    pg_tx = read("crates/adapters/src/database/postgres/tx.rs")
    pg_pool = read("crates/adapters/src/database/postgres/mod.rs")
    mysql_pool = read("crates/adapters/src/database/mysql/tenant_pool.rs")
    mysql_tenant_store = read("crates/adapters/src/database/mysql/tenant_store.rs")
    mysql_plane_store = read("crates/adapters/src/database/mysql/plane_store.rs")
    mysql_tenant_jobstore = read("crates/adapters/src/database/mysql/tenant_jobstore.rs")
    tenant_cache = read("crates/adapters/src/cache/verified_tenant.rs")
    tenant_storage = read("crates/adapters/src/storage/verified_tenant.rs")
    graph_routes = read("examples/eghil-host-demo/src/graph_routes.rs")
    upload_routes = read("examples/eghil-host-demo/src/upload_routes.rs")
    http_lib = read("platform/eghil-http/src/lib.rs")
    adapters_manifest = tomllib.loads(read("crates/adapters/Cargo.toml"))
    mysql_jobstore = read("crates/adapters/src/database/mysql/jobstore.rs")
    mysql_tenant_migrations = read("crates/adapters/src/database/mysql/tenant_migrations.rs")
    mysql_tenant_shipment = read("database/tenant-migrations-mysql/0001_tenant_execution_core.sql")
    mysql_tenant_business_shipment = read("database/tenant-migrations-mysql/0002_tenant_business_domains.sql")
    mysql_tenant_manifest = tomllib.loads(read("database/tenant-migrations-mysql/manifest.toml"))
    mysql_mod = read("crates/adapters/src/database/mysql/mod.rs")
    mysql_tx = read("crates/adapters/src/database/mysql/tx.rs")
    roles = read("database/roles.sql")
    pg_up = read("database/migrations-pairs/20261122000005_kf10_tenant_authority_isolation.up.sql")
    pg_down = read("database/migrations-pairs/20261122000005_kf10_tenant_authority_isolation.down.sql")
    mysql_up = read("database/migrations-pairs/20261122000005_kf10_tenant_authority_isolation.mysql.up.sql")
    mysql_down = read("database/migrations-pairs/20261122000005_kf10_tenant_authority_isolation.mysql.down.sql")
    pg_provision = read("database/provisioning/postgres_tenant_principal.psql")
    mysql_provision = read("database/provisioning/mysql_tenant_schema.sql")
    manifest = tomllib.loads(read("database/migrations-pairs/manifest.toml"))
    deps_policy = tomllib.loads(read("deps-policy.toml"))

    checks: list[tuple[str, bool, str]] = []

    def add(name: str, passed: bool, evidence: str) -> None:
        checks.append((name, bool(passed), evidence))

    add("ownership_lookup_is_tenant_qualified",
        "pub fn owner_of(" in ownership and "tenant_id: TenantId" in ownership and "r.tenant_id == tenant_id" in ownership,
        "owner lookup includes tenant identity")
    add("ownership_declaration_rejects_duplicates_and_bad_paths",
        "resource ownership is already declared" in ownership and "valid_scope_path" in ownership,
        "declaration checks canonical path and duplicate tenant/resource tuple")
    add("scope_membership_and_lookup_are_tenant_qualified",
        "pub fn contains_path(&self, tenant_id: TenantId" in scopes and "pub fn by_path(&self, tenant_id: TenantId" in scopes and "set.tenant_id" in scopes,
        "scope membership, lookup and effective set carry tenant")
    add("scope_rejects_mixed_tenant_grants",
        "one effective scope snapshot cannot combine grants from multiple tenants" in scopes,
        "effective scope refuses multi-tenant grant sets")
    add("execution_context_scope_is_tenant_bound",
        "pub tenant_id: Option<TenantId>" in context and "tenant scope snapshot is unbound, cross-tenant or contains malformed/duplicate nodes" in context,
        "non-empty scope snapshot requires matching tenant binding")
    add("execution_context_requires_verified_host_tenant",
        "pub fn ensure_verified_tenant(&self)" in context and "self.ensure_verified_host()?" in context and "ensure_verified_tenant_is" in context,
        "tenant routing accessor verifies host attestation and tenant plane")
    add("tenant_metadata_upsert_cannot_rewrite_identity_or_state",
        "status changes require the governed lifecycle path" in tenancy.lower() and "prev.status != record.status" in tenancy,
        "tenant service preserves identity and lifecycle fields in metadata update")
    add("lifecycle_has_quarantine_export_delete_restore_states",
        all(f"{state} {{" in lifecycle for state in ("Quarantined", "Exporting", "Deleting", "Deleted", "Restoring")),
        "state machine models quarantine, export, deletion and restore")
    add("lifecycle_quota_uses_checked_arithmetic_and_rpm",
        "checked_add" in lifecycle and '"requests_per_minute"' in lifecycle and "InvalidResource" in lifecycle,
        "quota math is checked and RPM is no longer an unhandled quota field")
    add("lifecycle_rejects_duplicate_tenant_creation",
        "AlreadyExists" in lifecycle and "lock.contains_key(&tenant_id)" in lifecycle,
        "duplicate tenant IDs are refused")
    add("lifecycle_state_payloads_validate_reason_region_and_clock",
        "validate_and_stamp_lifecycle_state" in lifecycle
        and "quarantine reason must be 8..2048 printable characters" in lifecycle
        and "reason.trim().chars().count() >= 8" in lifecycle
        and "release_reason.trim().chars().count() < 8" in lifecycle
        and "reason.trim().chars().count() < 8" in lifecycle
        and "invalid tenant migration target region" in lifecycle
        and "export target must be 1..512 printable characters" in lifecycle
        and "new tenants must start with zero resource usage" in pg_lifecycle_repo
        and "new tenants must start with zero resource usage" in mysql_lifecycle_repo,
        "caller-controlled state fields are validated, timestamps use trusted time and new tenant usage starts at zero")
    add("postgres_session_user_is_authority_not_mutable_guc",
        "SECURITY DEFINER" in pg_up and "session_user::name" in pg_up and "AS RESTRICTIVE" in pg_up and "kelson_session_tenant" in pg_tx,
        "DB identity resolves from authenticated session_user with restrictive RLS")
    add("postgres_force_rls_and_tenant_registry_guard",
        "FORCE ROW LEVEL SECURITY" in pg_up and "kf10_tenant_registry_identity_guard" in pg_up and "REVOKE ALL PRIVILEGES ON ALL TABLES" in pg_up,
        "RLS forced, tenant registry constrained and default tenant table grants reduced")
    add("postgres_role_is_no_login_and_future_defaults_platform_only",
        "ALTER ROLE eghil_tenant NOLOGIN" in roles and "REVOKE ALL ON TABLES FROM eghil_tenant" in roles and "GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO eghil_platform" in roles,
        "tenant group cannot authenticate directly; new table grants are deny-by-default")
    add("postgres_runtime_requires_tenant_principal_mapping",
        "kelson_session_tenant()" in pg_pool and "ensure_verified_tenant" in pg_pool and "session_user" in pg_up,
        "guarded pool binds verified execution tenant to database principal")
    add("postgres_principal_provisioning_derives_role_name",
        "kelson_t_" in pg_provision and "GRANT eghil_tenant TO" in pg_provision and "tenant_password" in pg_provision,
        "login name is derived from canonical tenant ID")
    add("mysql_principal_schema_registry_checks_identity_and_grants",
        "CURRENT_USER()" in mysql_pool and "DATABASE()" in mysql_pool and "SHOW GRANTS" in mysql_pool and "WITH GRANT OPTION" in mysql_pool,
        "registration checks identity, schema and effective privileges")
    add("mysql_connection_rejects_wildcard_host_accounts",
        "principal.split_once('@')" in mysql_pool and "matched_host.contains('%')" in mysql_pool and "matched_host.contains('_')" in mysql_pool,
        "checkout validates the matched MySQL account host rather than stripping it")
    add("mysql_pool_binding_pins_exact_account_host",
        "expected_account_host: String" in mysql_pool
        and "validate_account_host(expected_account_host)?" in mysql_pool
        and "!matched_host.eq_ignore_ascii_case(expected_account_host)" in mysql_pool
        and "&binding.expected_account_host" in mysql_pool,
        "tenant pool registration and every checkout pin the exact non-wildcard MySQL account host")
    add("mysql_ready_enrollment_uses_tenant_secret_ref_and_schema_digest",
        "credential_secret_provider" in mysql_up
        and "credential_secret_name" in mysql_up
        and "p_secret_provider" in mysql_provision
        and "p_secret_name" in mysql_provision
        and "SecretRef::new(provider_id, secret_name).with_tenant(tenant_id)" in mysql_pool
        and 'state != "ready"' in mysql_pool
        and "super::tenant_migrations::assert_current(&pool, migration_root, tenant_id).await?" in mysql_pool
        and "schema_digest != schema_version.as_deref().unwrap_or_default()" in mysql_pool
        and 'lifecycle_state != "active"' in mysql_pool
        and "ensure_binding_active(&binding.control_pool, tenant_id).await?" in mysql_pool
        and "async fn register(" in mysql_pool
        and "pub async fn register(" not in mysql_pool,
        "only the ready-binding enrollment path can register a pool; it resolves tenant-scoped credentials, checks lifecycle/schema digest and checkout rechecks control-plane state")
    add("quarantine_cannot_be_downgraded_to_reactivate",
        "Quarantined { .. }, TenantLifecycleState::Suspended" not in lifecycle and "explicit, independently audited quarantine-release workflow" in lifecycle,
        "generic suspended-to-active transition cannot bypass quarantine review")
    add("mysql_tenant_backend_has_no_shared_pool_fallback",
        "with_tenant_pools" in mysql_tx and "shared pool fallback is disabled" in mysql_tx and "registry.acquire_for_execution(ctx)" in mysql_tx,
        "tenant plane requires dedicated verified pool; old constructor is platform only")
    add("mysql_provisioning_restricts_schema_and_host",
        "REQUIRE SSL" in mysql_provision and "GRANT SELECT, INSERT, UPDATE, DELETE, EXECUTE, SHOW VIEW" in mysql_provision and "wildcard/escape characters are forbidden" in mysql_provision,
        "tenant-specific account receives one schema and exact host binding")
    add("mysql_runtime_and_migration_principals_are_separate",
        "migration_principal_name" in mysql_up
        and "migration_secret_provider" in mysql_up
        and "migration_secret_name" in mysql_up
        and "kelson_m_" in mysql_provision
        and "GRANT SELECT, INSERT, UPDATE, DELETE, EXECUTE, SHOW VIEW ON" in mysql_provision
        and "GRANT SELECT, INSERT, UPDATE, DELETE, CREATE, ALTER, DROP" in mysql_provision
        and "migration_principal" in mysql_provision
        and "CREATE, ALTER, DROP" not in mysql_provision.split("GRANT SELECT, INSERT, UPDATE, DELETE, EXECUTE, SHOW VIEW ON", 1)[1].split(";", 1)[0],
        "runtime principal has schema-local DML only; separate tenant-scoped migrator receives schema-local DDL")
    add("mysql_schema_fanout_uses_authenticated_tenant_ddl_principal",
        "pub struct MySqlTenantSchemaCoordinator" in mysql_pool
        and ".username(&migration_principal)" in mysql_pool
        and "verify_effective_migration_grants(&migration_pool, &expected_schema)" in mysql_pool
        and "super::tenant_migrations::run_migrations(" in mysql_pool
        and "super::tenant_migrations::assert_current(" in mysql_pool
        and "super::run_migrations(&migration_pool" not in mysql_pool
        and "tenant_migrations" in mysql_mod
        and "workspace_shipment_root(&root)" in host_lib,
        "per-tenant migration fan-out uses the dedicated manifest-allowlisted tenant shipment; workspace/control-plane migrator is forbidden")
    add("mysql_binding_ready_commit_is_revision_fenced_and_audited",
        "binding_revision = ?" in mysql_pool
        and "tenant_db_binding_events" in mysql_pool
        and "tenant_binding_request_hash" in mysql_pool
        and "tenant_binding_event_hash" in mysql_pool
        and "actor_principal_id" in mysql_pool
        and "schema_migration_completed" in mysql_pool
        and "UTC_TIMESTAMP(6)" in mysql_pool,
        "ready state, checked revision, DB timestamp and immutable actor-attributed idempotency event commit in one control transaction")
    add("mysql_migration_retry_replays_receipt_without_ddl",
        mysql_pool.index("FROM tenant_db_binding_events WHERE tenant_id = ? AND operation_key = ?") < mysql_pool.index("super::tenant_migrations::run_migrations(")
        and "return Ok(prior_version);" in mysql_pool,
        "committed operation replay validates actor/payload hash and returns stored result before opening a DDL session")
    add("mysql_binding_event_chain_matches_binding_revision",
        "let previous_head: Option<(i64, Vec<u8>)>" in mysql_pool
        and "head_revision == expected_revision" in mysql_pool
        and "tenant DB binding event chain does not match the binding revision" in mysql_pool,
        "new readiness event refuses a missing, truncated or revision-divergent prior hash-chain head")
    add("mysql_pool_drain_is_lifecycle_fenced_and_waits_for_inflight_connections",
        "unregister_after_lifecycle_fence" in mysql_pool
        and '"migrating" | "suspended" | "quarantined" | "deleting" | "deleted" | "terminated"' in mysql_pool
        and "binding.pool.close().await" in mysql_pool
        and "tenant application pool must be lifecycle-fenced and drained before schema migration" in host
        and "pub async fn unregister_tenant" in host,
        "pool routing is removed only after a durable drainable state, close waits for checked-out connections, and DDL refuses a registered runtime pool")
    add("mysql_host_orchestrator_requires_platform_capabilities",
        "context.ensure_verified_host()?" in host
        and "context.plane != SecurityPlane::Platform || context.tenant.is_some()" in host
        and '"tenant.database.migrate"' in host
        and '"tenant.database.enroll"' in host
        and '"tenant.database.drain"' in host
        and "self.authorization.authorize(context, &AuthzRequest" in host,
        "migration, enrollment and drain operations require verified tenantless Platform context and explicit target-tenant authorization")
    add("mysql_staging_production_secret_provider_has_no_environment_fallback",
        "Environment::Staging | Environment::Prod" in host_lib
        and 'CompositeProvider::new().register("file"' in host_lib
        and "EGHIL_SECRETS_DIR" in host_lib
        and "Environment::Dev | Environment::Test" in host_lib,
        "Staging/Production accept mounted-file secrets only; environment-backed secrets are limited to Dev/Test")
    add("mysql_control_plane_binding_returns_actual_state",
        "v_binding_state VARCHAR(16)" in mysql_provision
        and "MAX(binding_state), MAX(binding_revision)" in mysql_provision
        and "v_binding_state AS binding_state" in mysql_provision,
        "provisioning reports persisted binding state/revision rather than a hard-coded provisioning label")
    add("durable_lifecycle_repository_contract_exists",
        "DurableTenantLifecycleRepository" in lifecycle and "RevisionConflict" in lifecycle
        and "IdempotencyConflict" in lifecycle and "validate_lifecycle_operation" in lifecycle,
        "lifecycle writes carry actor, operation key, expected revision and typed conflict results")
    add("lifecycle_action_is_derived_and_migration_updates_region",
        "pub fn tenant_lifecycle_action" in lifecycle
        and "validate_lifecycle_state_reason" in lifecycle
        and "pub action: String" not in lifecycle
        and "self.region = target_region.clone()" in lifecycle
        and "tenant migration target region must differ from its current region" in lifecycle
        and "Migrating { .. }, TenantLifecycleState::Suspended" not in lifecycle
        and "let action = tenant_lifecycle_action(&command.target_state)" in pg_lifecycle_repo
        and "let action = tenant_lifecycle_action(&command.target_state)" in mysql_lifecycle_repo
        and "validate_lifecycle_state_reason(&command.target_state, &command.reason)?" in pg_lifecycle_repo
        and "validate_lifecycle_state_reason(&command.target_state, &command.reason)?" in mysql_lifecycle_repo,
        "audit action is derived by both drivers, embedded reason matches the event, and completed migration commits destination")
    add("quarantine_release_is_dual_control_and_persistently_attributed",
        "ReleaseTenantQuarantineCommand" in lifecycle
        and "release_quarantine_durable" in lifecycle
        and "pub fn release_quarantine" in lifecycle
        and "QUARANTINE_RELEASE_REQUEST" in lifecycle_admin
        and "QUARANTINE_RELEASE_APPROVE" in lifecycle_admin
        and "actor == approver" in lifecycle_admin
        and "approver_principal_id" in pg_up and "approver_principal_id" in mysql_up
        and "command.approver.as_uuid()" in pg_lifecycle_repo
        and "command.approver.as_uuid()" in mysql_lifecycle_repo
        and "event_hash_with_approver" in pg_lifecycle_repo
        and "event_hash_with_approver" in mysql_lifecycle_repo
        and "approver_principal_id" in pg_lifecycle_repo
        and "approver_principal_id" in mysql_lifecycle_repo
        and "action = 'quarantine_release' AND approver_principal_id IS NOT NULL" in pg_up
        and "action = 'quarantine_release' AND approver_principal_id IS NOT NULL" in mysql_up
        and "approver_principal_id <> actor_principal_id" in pg_up
        and "approver_principal_id <> actor_principal_id" in mysql_up,
        "quarantine release requires two distinct platform approvals, persisted principals and database-enforced attribution")
    add("quarantine_release_hashes_approver_without_rewriting_legacy_events",
        "pub fn event_hash_with_approver" in common_lifecycle_codec
        and "pub fn event_hash(" in common_lifecycle_codec
        and "approver_principal_id: Uuid" in common_lifecycle_codec
        and "event_hash_with_approver(" in pg_lifecycle_repo
        and "event_hash_with_approver(" in mysql_lifecycle_repo,
        "dual-control events bind approver identity into their digest while ordinary event digest serialization stays unchanged")
    add("lifecycle_application_boundary_requires_verified_platform_actor_and_target_scope",
        "context.ensure_verified_host()?" in lifecycle_admin
        and "SecurityPlane::Platform" in lifecycle_admin
        and "context.principal.id" in lifecycle_admin
        and '"target_tenant": target_tenant' in lifecycle_admin
        and "self.authorization.authorize(context" in lifecycle_admin
        and "self.repository.release_resource_durable" in lifecycle_admin
        and "self.repository.release_quarantine_durable" in lifecycle_admin
        and "self.repository.allocate_resource_durable" in lifecycle_admin
        and "InMemoryTenantLifecycleService" not in lifecycle_admin
        and "eghil-foundation = { workspace = true }" in platform_services_manifest,
        "application lifecycle service derives actor from verified platform context and authorizes an explicit target tenant")
    add("elevation_application_boundary_requires_dual_verified_approval",
        "context.ensure_verified_host()?" in elevation_admin
        and "SecurityPlane::Platform" in elevation_admin
        and "ELEVATION_REQUEST" in elevation_admin and "ELEVATION_APPROVE" in elevation_admin
        and "operator == approver" in elevation_admin
        and "self.repository.grant_durable" in elevation_admin
        and "self.repository.revoke_durable" in elevation_admin
        and "KF05 fence" in elevation_admin
        and "InMemory" not in elevation_admin,
        "platform elevation uses independent operator/approver contexts and a durable repository; effect fencing remains explicit")
    add("postgres_lifecycle_mutations_are_atomic_and_serialized",
        "FOR UPDATE" in pg_lifecycle_repo and "clock_timestamp()" in pg_lifecycle_repo
        and "tenant_lifecycle_events" in pg_lifecycle_repo and "tenant_lifecycle_idempotency" in pg_lifecycle_repo
        and "event_hash" in pg_lifecycle_repo and "tx.commit()" in pg_lifecycle_repo,
        "PostgreSQL row-locks per tenant and commits state/event/idempotency together")
    add("mysql_lifecycle_mutations_are_atomic_and_serialized",
        "FOR UPDATE" in mysql_lifecycle_repo and "UTC_TIMESTAMP(6)" in mysql_lifecycle_repo
        and "tenant_lifecycle_events" in mysql_lifecycle_repo and "tenant_lifecycle_idempotency" in mysql_lifecycle_repo
        and "event_hash" in mysql_lifecycle_repo and "tx.commit()" in mysql_lifecycle_repo,
        "MySQL InnoDB row-locks per tenant and commits state/event/idempotency together")
    add("durable_quota_allocation_is_atomic_and_idempotent",
        "AllocateTenantResourceCommand" in lifecycle and "allocate_resource_durable" in lifecycle
        and "allocate_resource_durable" in pg_lifecycle_repo and "allocate_resource_durable" in mysql_lifecycle_repo
        and "profile.allocate_resource(&command.resource, command.amount, now)?" in pg_lifecycle_repo
        and "profile.allocate_resource(&command.resource, command.amount, now)?" in mysql_lifecycle_repo
        and "resource_allocate" in pg_lifecycle_repo and "resource_allocate" in mysql_lifecycle_repo,
        "both SQL engines serialize checked quota updates with revision, event and idempotency receipt")
    add("durable_quota_release_is_atomic_and_idempotent",
        "ReleaseTenantResourceCommand" in lifecycle and "release_resource_durable" in lifecycle
        and "release_resource_durable" in pg_lifecycle_repo and "release_resource_durable" in mysql_lifecycle_repo
        and "profile.release_resource(&command.resource, command.amount, now)?" in pg_lifecycle_repo
        and "profile.release_resource(&command.resource, command.amount, now)?" in mysql_lifecycle_repo
        and "resource_release" in pg_lifecycle_repo and "resource_release" in mysql_lifecycle_repo,
        "both SQL engines serialize cleanup releases with underflow protection, revision, event and receipt")
    add("resource_release_never_refunds_request_rate_metering",
        '"requests_per_minute" => return Err' in lifecycle
        and "ResourceUnderflow" in lifecycle and "release_resource" in lifecycle,
        "resource releases are cleanup-safe and cannot reverse time-window request metering")
    add("lifecycle_persists_full_state_payload",
        "state_data" in pg_up and "jsonb_typeof(state_data) IN ('object','string')" in pg_up
        and "state_data" in mysql_up and "state_data         JSON NOT NULL CHECK (JSON_TYPE(state_data) IN ('OBJECT','STRING'))" in mysql_up
        and "apply_database_time" in common_lifecycle_codec,
        "both drivers persist the complete serialized state and stamp transitions from database time")
    add("lifecycle_database_state_and_payload_cannot_diverge",
        "ck_tenant_lifecycle_state_payload" in pg_up and "state_data = jsonb_build_object('Quarantined', state_data -> 'Quarantined')" in pg_up
        and "ck_tenant_lifecycle_state_payload" in mysql_up and "JSON_LENGTH(state_data) = 1" in mysql_up
        and "JSON_CONTAINS_PATH(state_data, 'one', '$.Quarantined')" in mysql_up,
        "database CHECK constraints bind the state discriminator to exactly one matching serde payload variant")
    add("elevation_resource_authorization_checks_scope_and_database_time",
        "lease.authorize_resource(resource_path, is_write, db_now)?" in pg_elevation_repo
        and "lease.authorize_resource(resource_path, is_write, db_now)?" in mysql_elevation_repo
        and "clock_timestamp() AS db_now" in pg_elevation_repo and "UTC_TIMESTAMP(6) AS db_now" in mysql_elevation_repo,
        "both stores enforce resource path, read-only and expiry constraints using database time")
    add("elevation_durable_repository_contract_exists",
        "trait DurableElevationRepository" in elevation_contract
        and "GrantElevationCommand" in elevation_contract and "RevokeElevationCommand" in elevation_contract,
        "elevation has actor-attributed durable grant/lookup/revoke port")
    add("postgres_elevation_store_is_transactional_and_idempotent",
        "FOR UPDATE" in pg_elevation_repo and "clock_timestamp()" in pg_elevation_repo
        and "request_hash" in pg_elevation_repo and "elevation_lease_events" in pg_elevation_repo
        and "revoked_by" in pg_elevation_repo,
        "PostgreSQL elevation grant/revoke writes use DB time, row locks, event receipts and attribution")
    add("mysql_elevation_store_is_transactional_and_idempotent",
        "FOR UPDATE" in mysql_elevation_repo and "UTC_TIMESTAMP(6)" in mysql_elevation_repo
        and "request_hash" in mysql_elevation_repo and "elevation_lease_events" in mysql_elevation_repo
        and "revoked_by" in mysql_elevation_repo,
        "MySQL elevation grant/revoke writes use DB time, row locks, event receipts and attribution")
    add("elevation_event_operations_have_unique_idempotency_receipts",
        "UNIQUE (lease_id, operation_key)" in pg_up and "uq_elevation_event_operation" in mysql_up
        and "request_hash" in pg_up and "request_hash" in mysql_up,
        "both database engines constrain operation-key replay and persist 32-byte request digests")
    add("governance_receipts_are_append_only",
        "trg_tenant_lifecycle_idempotency_immutable" in pg_up
        and "trg_tenant_lifecycle_idempotency_no_update" in mysql_up
        and "trg_tenant_lifecycle_idempotency_no_delete" in mysql_up
        and "trg_tenant_lifecycle_idempotency_immutable" in pg_down,
        "lifecycle idempotency receipts cannot be rewritten or deleted in either dialect")
    add("postgres_elevation_grant_fields_are_immutable",
        "kf10_guard_elevation_lease_update" in pg_up and "trg_elevation_lease_revocation_guard" in pg_up
        and "NEW.expires_at IS DISTINCT FROM OLD.expires_at" in pg_up
        and "DROP FUNCTION IF EXISTS kf10_guard_elevation_lease_update()" in pg_down
        and "trg_elevation_lease_revocation_guard" in mysql_up,
        "PostgreSQL and MySQL preserve immutable grant fields and irreversible revocation tombstones")
    adapter_policy = deps_policy.get("allow", {}).get("adapters", {})
    add("adapter_dependency_policy_covers_kf10_storage_dependencies",
        "eghil-elevation" in adapter_policy.get("platform", [])
        and "sha2" in adapter_policy.get("externals", []),
        "new elevation-port and SHA-256 adapter dependencies are declared in the architecture allowlist")
    add("database_repositories_are_registered_in_driver_modules",
        "pub mod tenant_lifecycle" in pg_pool and "pub mod tenant_lifecycle" in mysql_mod
        and "pub mod elevationstore" in pg_pool and "pub mod elevationstore" in mysql_mod
        and "PgTenantLifecycleRepository" in pg_pool and "MySqlTenantLifecycleRepository" in mysql_mod
        and "PgElevationRepository" in pg_pool and "MySqlElevationRepository" in mysql_mod,
        "both drivers publish the durable tenant lifecycle and elevation repositories")
    add("platform_authorization_is_separate_and_system_anchor_scoped",
        "pub struct PlatformPolicyAuthz" in platform_policy
        and "ctx.plane != SecurityPlane::Platform || ctx.tenant.is_some()" in platform_policy
        and "let authority_tenant = TenantId::system()" in platform_policy
        and "credential_abilities: ctx.credential_abilities.as_deref()" in platform_policy,
        "platform operators are authorized from the reserved system-tenant snapshot without manufacturing customer tenant context")
    add("kernel_host_composes_durable_tenant_authority_services",
        "TenantAuthorityServiceBackend::Postgres" in host
        and "TenantAuthorityServiceBackend::MySql" in host
        and "PgTenantAuthorityServices::new" in host
        and "MySqlTenantAuthorityServices::new" in host
        and "PlatformPolicyAuthz" in host
        and 'r.insert("tenant.authority"' in host
        and "env: cfg.app().env.clone()" in host_lib,
        "the serving host publishes SQL-backed lifecycle/elevation façades per selected database driver and denies volatile staging/production composition")
    add("reserved_system_tenant_anchor_is_migration_owned_and_no_root_is_fabricated",
        "eghil-system" in pg_up and "Eghil Platform Authority Anchor" in pg_up
        and "ck_kelson_system_tenant_reserved" in pg_up
        and "eghil-system" in mysql_up and "Eghil Platform Authority Anchor" in mysql_up
        and "ck_kelson_system_tenant_reserved" in mysql_up
        and "first-operator" in pg_up and "first-operator" in mysql_up,
        "both dialects create and constrain a reserved system authority anchor while leaving operator, membership and grants to controlled bootstrap")
    add("database_tenant_authority_services_have_sql_only_composition",
        "PgTenantAuthorityServices" in tenant_authority_composition
        and "MySqlTenantAuthorityServices" in tenant_authority_composition
        and "PgTenantLifecycleRepository::new" in tenant_authority_composition
        and "MySqlTenantLifecycleRepository::new" in tenant_authority_composition
        and "PgElevationRepository::new" in tenant_authority_composition
        and "MySqlElevationRepository::new" in tenant_authority_composition
        and "TenantLifecycleAdministrationService::new" in tenant_authority_composition
        and "TenantElevationAdministrationService::new" in tenant_authority_composition
        and '#[cfg(any(feature = "postgres", feature = "mysql"))]' in adapter_database_mod,
        "adapter offers explicit PostgreSQL/MySQL SQL-backed service bundles; module is absent in no-driver builds")
    add("migration_pair_registered_and_complete",
        any(m.get("name") == "20261122000005_kf10_tenant_authority_isolation" for m in manifest.get("migration", []))
        and all((ROOT / "database/migrations-pairs" / name).is_file() and (ROOT / "database/migrations-pairs" / name).stat().st_size > 0
                for name in ("20261122000005_kf10_tenant_authority_isolation.up.sql", "20261122000005_kf10_tenant_authority_isolation.down.sql", "20261122000005_kf10_tenant_authority_isolation.mysql.up.sql", "20261122000005_kf10_tenant_authority_isolation.mysql.down.sql")),
        "both dialects have non-empty up/down pair referenced by the manifest")
    add("rollback_restores_rls_flags",
        "kf10_rls_force_state" in pg_up and "was_forced" in pg_down and "was_enabled" in pg_down,
        "PostgreSQL rollback restores pre-migration ENABLE/FORCE flags")
    add("mysql_rollback_removes_kf10_objects",
        "DROP TABLE IF EXISTS tenant_lifecycle_records" in mysql_down and "DROP TABLE IF EXISTS tenant_db_bindings" in mysql_down,
        "MySQL rollback drops lifecycle and tenant binding objects")

    add("mysql_tenant_shipment_is_closed_and_versioned",
        mysql_tenant_manifest.get("schema_version") == 1
        and mysql_tenant_manifest.get("profile") == "eghil-tenant-data-plane-v2"
        and len(mysql_tenant_manifest.get("migration", [])) == 3
        and mysql_tenant_manifest["migration"][1].get("name") == "tenant_business_domains"
        and mysql_tenant_manifest["migration"][2].get("name") == "kf11_transactional_idempotency"
        and mysql_tenant_manifest["migration"][2].get("version") == 3
        and mysql_tenant_manifest["migration"][2].get("file") == "0003_kf11_idempotency.sql"
        and all(name in mysql_tenant_migrations for name in ("appointments", "appointments_daily", "consents", "orders", "order_lines", "invoices"))
        and all(name in mysql_tenant_business_shipment for name in ("CREATE TABLE appointments", "CREATE TABLE appointments_daily", "CREATE TABLE consents", "CREATE TABLE orders", "CREATE TABLE order_lines", "CREATE TABLE invoices"))
        and "FOREIGN KEY (tenant_id, order_id)" in mysql_tenant_business_shipment
        and "REFERENCES orders(tenant_id, id)" in mysql_tenant_business_shipment
        and "opaque identity reference" in mysql_tenant_business_shipment
        and "pub async fn run_migrations(" in mysql_tenant_migrations
        and "unlisted tenant migration SQL file" in mysql_tenant_migrations
        and "tenant migration checksum mismatch" in mysql_tenant_migrations
        and "ALLOWED_TENANT_TABLES" in mysql_tenant_migrations
        and "reject_unknown_relations" in mysql_tenant_migrations
        and "checked_in_tenant_data_plane_shipment_is_valid" in mysql_tenant_migrations
        and "system_tenant_cannot_resolve_application_schema" in mysql_tenant_migrations,
        "tenant DDL is a closed manifest allowlist with checksum and path validation; v3 adds tenant-local KF11 idempotency receipts without copying platform identity tables")
    add("mysql_tenant_shipment_rejects_workspace_or_global_ddl",
        "reject_legacy_global_ledger" in mysql_tenant_migrations
        and "keel_migrations" in mysql_tenant_migrations
        and "CREATE DATABASE" in mysql_tenant_migrations
        and "GRANT " in mysql_tenant_migrations
        and "tenant-only migration contains forbidden server/account operation" in mysql_tenant_migrations,
        "tenant shipment refuses legacy workspace ledgers and server/account-level operations")
    add("mysql_tenant_migration_attempts_are_reconciled_with_ledger",
        "eghil_tenant_migration_attempts" in mysql_tenant_migrations
        and "attempted_versions.len() != applied.len()" in mysql_tenant_migrations
        and "ambiguous or inconsistent migration attempt" in mysql_tenant_migrations
        and "GET_LOCK" in mysql_tenant_migrations
        and "RELEASE_LOCK" in mysql_tenant_migrations,
        "DDL attempts and completed ledger receipts are one-to-one; schema lock serializes fan-out")
    add("mysql_local_tenant_anchor_matches_control_plane",
        "ensure_local_tenant_anchor" in mysql_pool
        and "INSERT IGNORE INTO tenants" in mysql_pool
        and "tenant-local anchor is absent or differs" in mysql_pool
        and "REFERENCES tenants(id)" in mysql_tenant_shipment,
        "data-plane foreign keys have an exact tenant-local anchor copied from authoritative control metadata")
    add("mysql_tenant_pool_capability_is_context_minted",
        "pub async fn pool_for_execution(" in mysql_pool
        and "execution: Arc<ExecutionContext>" in mysql_pool
        and "execution.ensure_verified_tenant()?" in mysql_pool
        and "execution.ensure_verified_tenant_is(tenant_id)?" in mysql_pool
        and "ensure_binding_active(&binding.control_pool, tenant_id).await?" in mysql_pool
        and "verify_connection_binding(" in mysql_pool
        and "verify_effective_grants(&binding.pool, &expected_schema).await?" in mysql_pool
        and "MySqlTenantPoolHandle::from_verified_pool(" in mysql_pool
        and "pool: MySqlPool" in mysql_tenant_store
        and "pub(super) fn from_verified_pool" in mysql_tenant_store
        and "pub fn raw_pool" not in mysql_tenant_store
        and "pub fn pool(" not in mysql_tenant_store
        and "pub async fn resolve_for_execution(" in host
        and "self.0.pool_for_execution(execution).await" in host
        and "execution: Arc<ExecutionContext>" in host
        and '"database.mysql_tenant_pools"' in host,
        "the host publishes a typed resolver that mints a handle only from verified ExecutionContext; the handle never exposes a raw pool")
    add("mysql_tenant_pool_revalidates_each_connection",
        ".after_connect(move |conn, _meta|" in mysql_pool
        and ".before_acquire(move |conn, _meta|" in mysql_pool
        and "connection_identity_matches(conn" in mysql_pool
        and "connection_grants_are_tenant_scoped(conn" in mysql_pool
        and "tenant_binding_is_active(&control_pool" in mysql_pool
        and "CURRENT_USER()" in mysql_pool
        and "DATABASE()" in mysql_pool
        and "SHOW GRANTS" in mysql_pool,
        "new and idle connections are rechecked for account host, schema, effective grants and active control-plane lifecycle")
    add("mysql_tenant_model_store_enforces_scope_on_every_port",
        all(name in mysql_tenant_store for name in (
            "impl ModelStore for MySqlTenantModelStore",
            "fn list(", "fn find(", "fn insert(", "fn update(", "fn delete(",
            "fn query_raw(", "fn upsert(", "fn aggregate(", "fn exists(",
            "fn find_by(", "fn find_for_update(", "fn insert_or_ignore(",
            "fn update_filtered(", "fn delete_filtered(", "fn force_delete(",
            "fn truncate(", "fn increment(", "fn restore(",
        ))
        and "requested_tenant != Some(tenant_id)" in mysql_tenant_store
        and "record tenant_id does not match" in mysql_tenant_store
        and "tenant_id is immutable" in mysql_tenant_store
        and 'key.eq_ignore_ascii_case("tenant_id")' in mysql_tenant_store
        and 'field.eq_ignore_ascii_case("tenant_id")' in mysql_tenant_store
        and "does not expose table-wide TRUNCATE" in mysql_tenant_store
        and "self.inner.list(model, Some(self.tenant_id)" in mysql_tenant_store,
        "tenant model store pins every ModelStore operation, rejects platform models and tenant rewrites, and denies table-wide truncation")
    add("mysql_tenant_transaction_is_tenant_bound",
        "pub struct MySqlTenantModelTransaction" in mysql_tenant_store
        and "inner: MySqlModelTransaction" in mysql_tenant_store
        and "pub async fn begin_model_transaction(&self) -> Result<MySqlTenantModelTransaction" in mysql_tenant_store
        and "fn validate_model_scope(tenant_id: TenantId, model: &ModelDef)" in mysql_tenant_store
        and "Self::validate_model_scope(self.tenant_id, model)?" in mysql_tenant_store
        and "validate_change_tenant(self.tenant_id, model, changes)?" in mysql_tenant_store
        and "pub async fn commit(self)" in mysql_tenant_store
        and "pub async fn rollback(self)" in mysql_tenant_store
        and "execution: Arc<ExecutionContext>" in mysql_tenant_store
        and "self.execution.ensure_verified_tenant_is(self.tenant_id)" in mysql_tenant_store
        and "MySqlModelTransaction>" not in mysql_tenant_store,
        "tenant transaction façade hides the low-level transaction and has no caller-selectable tenant argument")
    add("mysql_tenant_read_model_store_blocks_global_refresh",
        "impl ReadModelStore for MySqlTenantReadModelStore" in mysql_tenant_store
        and "requested_tenant != Some(tenant_id)" in mysql_tenant_store
        and "read_model.tenant_scoped" in mysql_tenant_store
        and "tenant-bound MySQL read-model store cannot refresh all tenants" in mysql_tenant_store
        and "self.inner.refresh(read_model, Some(tenant_id))" in mysql_tenant_store
        and "self.inner.query(read_model, Some(tenant_id), filters, opts)" in mysql_tenant_store
        and "self.inner.staleness(read_model, Some(tenant_id))" in mysql_tenant_store
        and "self.inner.find(read_model, id, Some(tenant_id))" in mysql_tenant_store
        and "execution.ensure_verified_tenant_is(tenant_id)?" in mysql_tenant_store,
        "read-model refresh/query/staleness/find are pinned to one tenant; global refresh is denied")

    add("mysql_shared_control_model_store_is_platform_only",
        "impl ModelStore for MySqlControlPlaneModelStore" in mysql_plane_store
        and "model.tenant_scoped" in mysql_plane_store
        and "tenant.is_some()" in mysql_plane_store
        and 'field.name.eq_ignore_ascii_case("tenant_id")' in mysql_plane_store
        and "shared MySQL control-plane store refuses tenant-bearing records" in mysql_plane_store
        and "shared MySQL control-plane store refuses tenant identity mutation" in mysql_plane_store
        and "MySqlControlPlaneModelStore::new(pool.clone())" in host,
        "host-global MySQL model store rejects tenant models, tenant ids and tenant-key mutations before SQL")
    add("mysql_shared_control_readmodel_store_is_platform_only",
        "impl ReadModelStore for MySqlControlPlaneReadModelStore" in mysql_plane_store
        and "shared MySQL control-plane read-model store has no approved platform-wide projection" in mysql_plane_store
        and "fn validate_scope(" in mysql_plane_store
        and "MySqlControlPlaneReadModelStore::new(p.clone())" in host_lib,
        "shared MySQL read-model adapter denies all current projections until an explicit platform-wide allowlist is reviewed")
    add("mysql_tenant_job_store_is_minted_from_verified_execution",
        "pub struct MySqlTenantJobStoreResolver" in mysql_tenant_jobstore
        and "execution.ensure_verified_tenant()?" in mysql_tenant_jobstore
        and "execution: Arc<ExecutionContext>" in mysql_tenant_jobstore
        and "self.execution.ensure_verified_tenant_is(self.tenant_id)" in mysql_tenant_jobstore
        and 'self.require_capability("jobs.tenant.enqueue")?' in mysql_tenant_jobstore
        and 'self.require_capability("jobs.tenant.worker")?' in mysql_tenant_jobstore
        and "self.authorization.authorize(" in mysql_tenant_jobstore
        and "pub fn resolve_for_execution(" in mysql_tenant_jobstore
        and "database.mysql_tenant_jobs" in host
        and "MySqlTenantJobStoreResolver::new(" in host,
        "shared control-plane queue facade retains a live host-attested context and reauthorizes enqueue and worker effects separately")
    add("mysql_tenant_job_store_pins_all_claim_and_mutation_operations",
        all(name in mysql_tenant_jobstore for name in (
            "pub fn enqueue(", "pub fn claim(&self)", "pub fn renew_claim(",
            "pub fn complete_claim(", "pub fn fail_claim(",
        ))
        and "self.inner.enqueue_for(self.tenant_id, job)" in mysql_tenant_jobstore
        and "self.inner.claim_for(self.tenant_id, &worker_id)" in mysql_tenant_jobstore
        and "tenant worker attestation expired while acquiring a job claim" in mysql_tenant_jobstore
        and "self.inner.defer_claim(" in mysql_tenant_jobstore
        and "self.inner.renew_claim_for(" in mysql_tenant_jobstore
        and "self.inner.complete_claim_for(" in mysql_tenant_jobstore
        and "self.inner.fail_claim_for(" in mysql_tenant_jobstore
        and "job.claimed_by.as_deref() == Some(worker_id.as_str())" in mysql_tenant_jobstore
        and "claimed.claimed_by.as_deref() != Some(self.worker_id().as_str())" in mysql_tenant_jobstore,
        "tenant queue facade derives worker identity from verified principal, exposes no caller worker/tenant selector, and preserves the SQL claim fence")
    add("verified_tenant_cache_handle_is_context_minted",
        "pub struct VerifiedTenantCacheResolver" in tenant_cache
        and "pub struct VerifiedTenantCacheHandle" in tenant_cache
        and "execution: Arc<ExecutionContext>" in tenant_cache
        and "execution.ensure_verified_tenant()?" in tenant_cache
        and "self.execution.ensure_verified_tenant_is(self.tenant_id)" in tenant_cache
        and "Arc<dyn TenantCachePort>" in tenant_cache
        and "TenantCacheShard::new(platform_cache)" in tenant_cache
        and all(f"pub fn {method}" in tenant_cache for method in (
            "get(", "put(", "delete(", "invalidate_prefix(", "put_if_absent(", "delete_if_equals(",
        ))
        and "Self::validate_invalidation_prefix(prefix)?" in tenant_cache
        and '"cache.tenant_resolver"' in host
        and "VerifiedTenantCacheResolver::new(port)" in host
        and "dep:eghil-caching" in adapters_manifest["features"]["mysql"]
        and "dep:eghil-caching" in adapters_manifest["features"]["postgres"],
        "tenant cache API has no caller-supplied tenant selector, retains verified context and is published by the host")
    add("verified_tenant_storage_handle_is_context_minted",
        "pub struct VerifiedTenantStorageResolver" in tenant_storage
        and "pub struct VerifiedTenantStorageHandle" in tenant_storage
        and "execution: Arc<ExecutionContext>" in tenant_storage
        and "execution.ensure_verified_tenant()?" in tenant_storage
        and "self.execution.ensure_verified_tenant_is(self.tenant_id)" in tenant_storage
        and "Arc<dyn TenantStoragePort>" in tenant_storage
        and "TenantStorageShard::new(platform_storage)" in tenant_storage
        and all(f"pub fn {method}" in tenant_storage for method in (
            "put(", "get(", "get_capped(", "delete(", "presigned_url(", "list(", "make_dir(", "delete_dir(",
        ))
        and "Self::validate_delete_prefix(prefix)?" in tenant_storage
        and '"storage.tenant_resolver"' in host
        and "VerifiedTenantStorageResolver::new(port.clone())" in host
        and "dep:eghil-storage" in adapters_manifest["features"]["mysql"]
        and "dep:eghil-storage" in adapters_manifest["features"]["postgres"],
        "tenant storage API has no caller-supplied tenant selector, rewrites object keys under tenant namespace and is published by the host")
    add("tenant_graph_download_fails_closed_without_verified_storage",
        "ResponseKind::Download => Ok((download_response(state, dispatch.plane, result)?, None))" in graph_routes
        and "if plane == SecurityPlane::Tenant" in graph_routes
        and "tenant downloads require a verified tenant storage context" in graph_routes
        and "let bytes = state.storage.get(&object)?;" in graph_routes
        and "download_serves_a_stored_object_as_an_attachment" in graph_routes
        and "tenant_download_refuses_unscoped_physical_storage" in graph_routes,
        "tenant download cannot dereference the platform StoragePort; platform-only download remains available")
    add("tenant_upload_route_has_no_physical_disk_fallback",
        "tenant uploads require a verified tenant storage context" in upload_routes
        and "physical disk access is disabled" in upload_routes
        and "ingest_multipart(" not in upload_routes
        and "entry.port" not in upload_routes
        and "state.disks.resolve" not in upload_routes,
        "upload route authenticates and then fails closed; it cannot write or roll back through a raw disk port")
    tenant_multipart_guard = graph_routes.find("if dispatch.plane == SecurityPlane::Tenant && is_multipart")
    graph_body_buffer = graph_routes.find("axum::body::to_bytes(req.into_body(), state.body_limit)")
    graph_raw_multipart = graph_routes.find("keel_http::ingest_multipart_mixed(")
    add("tenant_graph_multipart_refuses_before_body_buffer_and_storage",
        tenant_multipart_guard >= 0
        and graph_body_buffer > tenant_multipart_guard
        and graph_raw_multipart > graph_body_buffer
        and "tenant multipart intake requires a verified tenant storage context" in graph_routes,
        "tenant graph multipart is rejected before body buffering; the legacy physical-port multipart path is platform-plane only")
    add("http_not_implemented_maps_to_501",
        "err.code == keel_foundation::codes::NOT_IMPLEMENTED" in http_lib
        and "return StatusCode::NOT_IMPLEMENTED;" in http_lib,
        "unavailable tenant data-plane routes use HTTP 501 rather than a misleading generic 500")

    blockers = [
        "The host composes and publishes the SQL-backed lifecycle/elevation façades and a MySQL database orchestrator, but authenticated HTTP/worker ingress, first-operator bootstrap and externally reachable governed routes are not yet wired. The graph command path still constructs a local ExecutionContext and calls deprecated raw CommandBus::dispatch rather than dispatch_verified/dispatch_attested.",
        "MySQL tenant schema fan-out and enrollment now exist as source-level host services, and the v2 shipment includes execution-core, appointments/read-model, consent and orders/invoicing relations; 53 migration-derived relations remain outside the shipment pending ownership/dependency review, and authenticated ingress, secret rotation and live migration/reconciliation have not been exercised against MySQL.",
        "Context-minted MySQL model/read-model/transaction and queue capabilities plus verified-context cache and object-storage resolvers now exist. The shared host-global MySQL model/read-model stores fail closed for tenant access. Tenant graph downloads and upload intake now fail closed instead of touching the raw platform StoragePort/DiskRegistry. Other model/cache consumers have not adopted the resolvers; event/outbox, idempotency, search, read-replica, audit/analytics and administrative resource paths remain unqualified; Staging/Production boot is intentionally refused.",
        "Durable lifecycle orchestration for export, tenant migration across regions, deletion/erasure, restore reconciliation and provider side-effect idempotency is not complete; resource allocation/release repositories exist.",
        "Elevation root issuance and parent-delegation attenuation are not connected to the broader approval engine; authorization must be revalidated atomically inside each protected effect transaction with KF05 fencing.",
        "Full tenant resource inventory and live PostgreSQL/MySQL adversarial conformance have not been completed.",
        "Native Rust qualification and live DB execution were unavailable in this environment.",
        "Tenant upload and download HTTP routes currently fail closed (501) pending trusted context issuance/verification and context-bound storage integration; this includes the graph multipart endpoint, which rejects tenant multipart before body buffering. Functional tenant file transfer is therefore intentionally unavailable.",
    ]
    return {
        "schema": "eghil.kf10.static-guard.v1",
        "passed": sum(1 for _, passed, _ in checks if passed),
        "failed": sum(1 for _, passed, _ in checks if not passed),
        "total": len(checks),
        "checks": [{"name": name, "result": "PASS" if passed else "FAIL", "evidence": evidence}
                   for name, passed, evidence in checks],
        "acceptance_blockers": blockers,
        "interpretation": "Static source inspection only; not Rust compilation, SQL execution, DB behavior, or production acceptance.",
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--report", type=Path)
    args = parser.parse_args()
    result = run_checks()
    rendered = json.dumps(result, indent=2)
    if args.report:
        path = args.report if args.report.is_absolute() else ROOT / args.report
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(rendered + "\n", encoding="utf-8")
    print(f"KF10 static guard: {result['passed']}/{result['total']} passed, {result['failed']} failed")
    for check in result["checks"]:
        print(f"[{check['result']}] {check['name']}: {check['evidence']}")
    print(f"Acceptance blockers: {len(result['acceptance_blockers'])}")
    return 0 if result["failed"] == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
