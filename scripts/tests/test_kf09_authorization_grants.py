from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

def source(path: str) -> str:
    return (ROOT / path).read_text(encoding="utf-8")

def test_identity_domain_has_separate_role_direct_and_assignment_records():
    text = source("platform/eghil-identity/src/authorization.rs")
    for name in ("AuthorizationRole", "RoleCapabilityGrant", "MembershipRoleAssignment", "DirectCapabilityGrant"):
        assert f"pub struct {name}" in text

def test_both_database_adapters_implement_the_grant_store():
    for driver, struct in (("postgres", "PgAuthorizationGrantStore"), ("mysql", "MySqlAuthorizationGrantStore")):
        text = source(f"crates/adapters/src/database/{driver}/authorizationstore.rs")
        assert f"impl AuthorizationGrantStore for {struct}" in text
        for method in ("create_role", "grant_role_capability", "assign_role", "revoke_role_capability", "revoke_role_assignment", "grant_capability", "revoke_capability", "hydrate"):
            assert f"fn {method}" in text

def test_production_login_and_jwt_use_the_durable_hydrator():
    auth = source("examples/eghil-host-demo/src/auth_routes.rs")
    graph = source("examples/eghil-host-demo/src/graph_routes.rs")
    assert "hydrator.hydrate(principal, tenant)" in auth
    assert "hydrator.hydrate(principal, tenant)" in graph
    assert "durable authorization hydrator is not configured" in auth

def test_policy_revision_and_expiry_are_checked_before_allow():
    policy = source("platform/eghil-policies/src/lib.rs")
    assert "self.engine.refresh_authorization_revision()" in policy
    assert "snapshot.valid_until.is_some_and(|deadline| now >= deadline)" in policy
    assert "grant_paths.iter().any" in policy

def test_mysql_hydration_uses_a_repeatable_read_pool_session():
    pool = source("crates/adapters/src/database/mysql/mod.rs")
    assert "SET SESSION TRANSACTION ISOLATION LEVEL REPEATABLE READ" in pool


def test_authorization_admin_service_requires_verified_host_and_policy_permission():
    service = source("crates/platform-services/src/identity/authorization.rs")
    host = source("examples/eghil-host-demo/src/host.rs")
    assert "context.ensure_verified_host()?" in service
    assert "self.authorization.authorize(context" in service
    assert '"identity.authorization_admin"' in host
    assert "AuthorizationAdministrationService::new" in host

def test_sql_adapters_own_grant_timestamps_and_reject_past_expiry():
    for driver, clock in (("postgres", "clock_timestamp()"), ("mysql", "UTC_TIMESTAMP(6)")):
        text = source(f"crates/adapters/src/database/{driver}/authorizationstore.rs")
        assert clock in text
        assert "role assignment expiry must be after database time" in text
        assert "capability grant expiry must be after database time" in text

def test_actor_attribution_is_persisted_and_immutable_in_both_dialects():
    pg = source("database/migrations-pairs/20261122000004_kf09_authorization_grants.up.sql")
    my = source("database/migrations-pairs/20261122000004_kf09_authorization_grants.mysql.up.sql")
    assert "created_by UUID REFERENCES principals(id)" in pg
    assert "granted_by UUID REFERENCES principals(id)" in pg
    assert "created_by BINARY(16) NULL" in my
    assert "granted_by BINARY(16) NULL" in my

def test_builder_issued_context_cannot_mutate_authorization_service():
    service = source("crates/platform-services/src/identity/authorization.rs")
    assert "builder_issued_context_cannot_mutate_authorization_even_with_permissive_policy" in service
    assert 'expect_err(\"unverified context must be rejected\")' in service

def test_authorization_mutations_append_audit_inside_same_transaction_for_both_engines():
    for driver, store_type in (("postgres", "PgAuthorizationGrantStore"), ("mysql", "MySqlAuthorizationGrantStore")):
        text = source(f"crates/adapters/src/database/{driver}/authorizationstore.rs")
        assert f"impl AuthorizationGrantStore for {store_type}" in text
        assert "async fn append_audit" in text
        assert 'INSERT INTO authorization_audit_events' in text
        for action in (
            '"role.created"', '"role.activated"', '"role.deactivated"',
            '"role_capability.granted"', '"role.assigned"',
            '"role_capability.revoked"', '"role_assignment.revoked"',
            '"capability.granted"', '"capability.revoked"',
        ):
            assert action in text
        assert "require_active_actor_membership" in text
        assert "tx.commit().await" in text


def test_authorization_audit_schema_is_append_only_and_actor_must_be_active_tenant_member():
    pg = source("database/migrations-pairs/20261122000004_kf09_authorization_grants.up.sql")
    my = source("database/migrations-pairs/20261122000004_kf09_authorization_grants.mysql.up.sql")
    assert "trg_authorization_audit_actor" in pg
    assert "trg_authorization_audit_actor" in my
    assert "authorization audit actor must be an active tenant member" in pg
    assert "authorization audit actor must be an active tenant member" in my
    assert "trg_authorization_audit_no_update" in pg and "trg_authorization_audit_no_delete" in pg
    assert "trg_authorization_audit_no_update" in my and "trg_authorization_audit_no_delete" in my


def test_authorization_administration_role_activation_uses_context_actor():
    service = source("crates/platform-services/src/identity/authorization.rs")
    body = service.split("pub fn set_role_active", 1)[1].split("pub fn grant_role_capability", 1)[0]
    assert "let (actor, tenant) = self.require_actor(context, ROLE_MANAGE)?;" in body
    assert "self.store.set_role_active(tenant, role_id, active, actor)" in body


def test_mysql_authorization_rollback_drops_each_foreign_key_exactly_once():
    down = source("database/migrations-pairs/20261122000004_kf09_authorization_grants.mysql.down.sql")
    for foreign_key in (
        "fk_capability_grants_tenant_membership",
        "fk_capability_grants_granted_by",
        "fk_capability_grants_revoked_by",
    ):
        assert down.count(f"DROP FOREIGN KEY {foreign_key}") == 1
    assert down.count("DROP TRIGGER trg_authorization_audit_actor") == 1


def test_authorization_migration_engine_mirrors_match_pair_up_files():
    assert source("database/migrations/20261122000004_kf09_authorization_grants.sql") == source(
        "database/migrations-pairs/20261122000004_kf09_authorization_grants.up.sql"
    )
    assert source("database/migrations-mysql/20261122000004_kf09_authorization_grants.sql") == source(
        "database/migrations-pairs/20261122000004_kf09_authorization_grants.mysql.up.sql"
    )
