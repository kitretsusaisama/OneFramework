-- KF06 CONT-05-04-01: durable governed operator-recovery requests, dual-control approvals,
-- and per-action append-only hash-chained audit. This migration does NOT create an executor.
CREATE TABLE platform_workflow_recovery_actions (
    scope_kind char(1) NOT NULL CHECK (scope_kind IN ('P','T')),
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    action_id uuid NOT NULL,
    idempotency_id uuid NOT NULL,
    operation_kind varchar(32) NOT NULL CHECK (operation_kind IN ('release_quarantine','replay_step','migrate_definition')),
    expected_state varchar(32) NOT NULL,
    expected_instance_version bigint NOT NULL CHECK (expected_instance_version > 0),
    expected_run_generation bigint NOT NULL CHECK (expected_run_generation > 0),
    requested_by uuid NOT NULL,
    policy_version varchar(128) NOT NULL,
    required_approvals smallint NOT NULL CHECK (required_approvals BETWEEN 2 AND 8),
    approved_count smallint NOT NULL DEFAULT 0 CHECK (approved_count BETWEEN 0 AND required_approvals),
    status varchar(24) NOT NULL CHECK (status IN ('awaiting_approval','approved','rejected','expired','stale')),
    request_digest char(64) NOT NULL CHECK (request_digest ~ '^[0-9a-f]{64}$'),
    expires_at timestamptz NOT NULL,
    audit_sequence bigint NOT NULL DEFAULT 0 CHECK (audit_sequence >= 0),
    audit_head_hash char(64) NOT NULL DEFAULT repeat('0',64) CHECK (audit_head_hash ~ '^[0-9a-f]{64}$'),
    record_payload jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind, tenant_scope_id, action_id),
    UNIQUE (scope_kind, tenant_scope_id, instance_id, action_id),
    UNIQUE (scope_kind, tenant_scope_id, instance_id, idempotency_id),
    FOREIGN KEY (scope_kind, tenant_scope_id, instance_id)
        REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE RESTRICT,
    CHECK (tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)
        AND ((scope_kind='P' AND tenant_id IS NULL) OR (scope_kind='T' AND tenant_id IS NOT NULL)))
);
CREATE INDEX ix_kf06_recovery_action_expiry
    ON platform_workflow_recovery_actions(scope_kind,tenant_scope_id,expires_at,instance_id,action_id)
    WHERE status='awaiting_approval';
CREATE INDEX ix_kf06_recovery_action_instance
    ON platform_workflow_recovery_actions(scope_kind,tenant_scope_id,instance_id,created_at,action_id);

CREATE TABLE platform_workflow_recovery_approvals (
    scope_kind char(1) NOT NULL CHECK (scope_kind IN ('P','T')),
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    action_id uuid NOT NULL,
    approval_id uuid NOT NULL,
    principal_id uuid NOT NULL,
    approved boolean NOT NULL,
    policy_version varchar(128) NOT NULL,
    decision_digest char(64) NOT NULL CHECK (decision_digest ~ '^[0-9a-f]{64}$'),
    record_payload jsonb NOT NULL,
    committed_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind,tenant_scope_id,action_id,approval_id),
    UNIQUE (scope_kind,tenant_scope_id,action_id,principal_id),
    FOREIGN KEY (scope_kind,tenant_scope_id,instance_id,action_id)
        REFERENCES platform_workflow_recovery_actions(scope_kind,tenant_scope_id,instance_id,action_id) ON DELETE RESTRICT,
    CHECK (tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)
        AND ((scope_kind='P' AND tenant_id IS NULL) OR (scope_kind='T' AND tenant_id IS NOT NULL)))
);

CREATE TABLE platform_workflow_recovery_audit (
    scope_kind char(1) NOT NULL CHECK (scope_kind IN ('P','T')),
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    action_id uuid NOT NULL,
    audit_sequence bigint NOT NULL CHECK (audit_sequence > 0),
    event_id uuid NOT NULL,
    event_kind varchar(24) NOT NULL CHECK (event_kind IN ('requested','approved','rejected','expired','stale')),
    actor_id uuid NULL,
    entry_hash char(64) NOT NULL CHECK (entry_hash ~ '^[0-9a-f]{64}$'),
    record_payload jsonb NOT NULL,
    occurred_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind,tenant_scope_id,action_id,audit_sequence),
    UNIQUE (scope_kind,tenant_scope_id,event_id),
    FOREIGN KEY (scope_kind,tenant_scope_id,instance_id,action_id)
        REFERENCES platform_workflow_recovery_actions(scope_kind,tenant_scope_id,instance_id,action_id) ON DELETE RESTRICT,
    CHECK (tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)
        AND ((scope_kind='P' AND tenant_id IS NULL) OR (scope_kind='T' AND tenant_id IS NOT NULL)))
);

ALTER TABLE platform_workflow_recovery_actions ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_workflow_recovery_actions ON platform_workflow_recovery_actions
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform')
    WITH CHECK (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');
ALTER TABLE platform_workflow_recovery_approvals ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_workflow_recovery_approvals ON platform_workflow_recovery_approvals
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform')
    WITH CHECK (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');
ALTER TABLE platform_workflow_recovery_audit ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_workflow_recovery_audit ON platform_workflow_recovery_audit
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform')
    WITH CHECK (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');

-- Runtime roles can move the current action projection, but cannot alter or delete votes/audit.
REVOKE ALL ON TABLE platform_workflow_recovery_actions, platform_workflow_recovery_approvals, platform_workflow_recovery_audit FROM kelson_platform, kelson_tenant;
GRANT SELECT, INSERT, UPDATE ON TABLE platform_workflow_recovery_actions TO kelson_platform, kelson_tenant;
GRANT SELECT, INSERT ON TABLE platform_workflow_recovery_approvals, platform_workflow_recovery_audit TO kelson_platform, kelson_tenant;
CREATE TRIGGER trg_kf06_recovery_approvals_append_only
    BEFORE UPDATE OR DELETE ON platform_workflow_recovery_approvals
    FOR EACH ROW EXECUTE FUNCTION kf06_reject_workflow_history_update();
CREATE TRIGGER trg_kf06_recovery_audit_append_only
    BEFORE UPDATE OR DELETE ON platform_workflow_recovery_audit
    FOR EACH ROW EXECUTE FUNCTION kf06_reject_workflow_history_update();
