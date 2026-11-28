-- KF13.01: durable receipt for uncertain-commit recovery. The command digest binds every
-- approved mutation input, current execution claim, event identity and outbox idempotency key.
CREATE TABLE platform_workflow_recovery_operation_commits (
    scope_kind char(1) NOT NULL CHECK (scope_kind IN ('P','T')),
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    action_id uuid NOT NULL,
    execution_id uuid NOT NULL,
    command_digest char(64) NOT NULL CHECK (command_digest ~ '^[0-9a-f]{64}$'),
    event_id uuid NOT NULL,
    receipt_payload jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind,tenant_scope_id,execution_id),
    UNIQUE (scope_kind,tenant_scope_id,action_id),
    UNIQUE (scope_kind,tenant_scope_id,event_id),
    FOREIGN KEY (scope_kind,tenant_scope_id,instance_id,action_id)
        REFERENCES platform_workflow_recovery_actions(scope_kind,tenant_scope_id,instance_id,action_id) ON DELETE RESTRICT,
    FOREIGN KEY (scope_kind,tenant_scope_id,execution_id)
        REFERENCES platform_workflow_recovery_execution_attempts(scope_kind,tenant_scope_id,execution_id) ON DELETE RESTRICT,
    CHECK (tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)
        AND ((scope_kind='P' AND tenant_id IS NULL) OR (scope_kind='T' AND tenant_id IS NOT NULL)))
);
CREATE INDEX ix_kf13_recovery_operation_commit_action
    ON platform_workflow_recovery_operation_commits(scope_kind,tenant_scope_id,instance_id,action_id,created_at);
ALTER TABLE platform_workflow_recovery_operation_commits ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_workflow_recovery_operation_commits
    ON platform_workflow_recovery_operation_commits
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform')
    WITH CHECK (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');
REVOKE ALL ON TABLE platform_workflow_recovery_operation_commits FROM kelson_platform, kelson_tenant;
GRANT SELECT, INSERT ON TABLE platform_workflow_recovery_operation_commits TO kelson_platform, kelson_tenant;

ALTER TABLE platform_workflow_recovery_audit DROP CONSTRAINT ck_kf06_recovery_audit_kind;
ALTER TABLE platform_workflow_recovery_audit ADD CONSTRAINT ck_kf06_recovery_audit_kind CHECK (
    event_kind IN ('requested','approved','rejected','expired','stale','execution_claimed','execution_completed',
                   'execution_retryable','execution_indeterminate','execution_failed','operation_committed')
);
