-- KF06 CONT-05-04-02-01: durable recovery execution claim projection.
-- Business-resource mutations remain in CONT-05-04-02-02 and require their own KF05 resource lock.

CREATE TABLE platform_workflow_recovery_executions (
    scope_kind char(1) NOT NULL CHECK (scope_kind IN ('P','T')),
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    action_id uuid NOT NULL,
    execution_id uuid NOT NULL,
    worker_principal_id uuid NOT NULL,
    worker_id varchar(128) NOT NULL,
    policy_version varchar(128) NOT NULL,
    attempt_number smallint NOT NULL CHECK (attempt_number BETWEEN 1 AND 5),
    claim_token uuid NOT NULL,
    fence_epoch bigint NOT NULL CHECK (fence_epoch > 0),
    status varchar(24) NOT NULL CHECK (status IN ('claimed','retryable','completed','indeterminate','failed')),
    lease_expires_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    claimed_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    finished_at timestamptz NULL,
    record_payload jsonb NOT NULL,
    PRIMARY KEY (scope_kind,tenant_scope_id,instance_id,action_id),
    UNIQUE (scope_kind,tenant_scope_id,execution_id),
    UNIQUE (scope_kind,tenant_scope_id,claim_token),
    FOREIGN KEY (scope_kind,tenant_scope_id,instance_id,action_id)
        REFERENCES platform_workflow_recovery_actions(scope_kind,tenant_scope_id,instance_id,action_id) ON DELETE RESTRICT,
    CHECK (tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)
        AND ((scope_kind='P' AND tenant_id IS NULL) OR (scope_kind='T' AND tenant_id IS NOT NULL))),
    CHECK ((status='claimed' AND finished_at IS NULL) OR (status<>'claimed' AND finished_at IS NOT NULL))
);

CREATE INDEX ix_kf06_recovery_execution_expiry
    ON platform_workflow_recovery_executions(scope_kind,tenant_scope_id,status,lease_expires_at,instance_id,action_id);
CREATE INDEX ix_kf06_recovery_execution_worker
    ON platform_workflow_recovery_executions(scope_kind,tenant_scope_id,worker_id,status,updated_at);

ALTER TABLE platform_workflow_recovery_executions ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_workflow_recovery_executions ON platform_workflow_recovery_executions
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform')
    WITH CHECK (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');

REVOKE ALL ON TABLE platform_workflow_recovery_executions FROM kelson_platform, kelson_tenant;
GRANT SELECT, INSERT, UPDATE ON TABLE platform_workflow_recovery_executions TO kelson_platform, kelson_tenant;

ALTER TABLE platform_workflow_recovery_audit
    DROP CONSTRAINT platform_workflow_recovery_audit_event_kind_check;
ALTER TABLE platform_workflow_recovery_audit
    ADD CONSTRAINT ck_kf06_recovery_audit_kind CHECK (
        event_kind IN ('requested','approved','rejected','expired','stale',
                       'execution_claimed','execution_completed','execution_retryable',
                       'execution_indeterminate','execution_failed')
    );


-- One row per host-supplied execution request. This preserves idempotency identities
-- and claim-token history when the current-action projection advances to a later retry.
CREATE TABLE platform_workflow_recovery_execution_attempts (
    scope_kind char(1) NOT NULL CHECK (scope_kind IN ('P','T')),
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    action_id uuid NOT NULL,
    execution_id uuid NOT NULL,
    worker_principal_id uuid NOT NULL,
    worker_id varchar(128) NOT NULL,
    policy_version varchar(128) NOT NULL,
    attempt_number smallint NOT NULL CHECK (attempt_number BETWEEN 1 AND 5),
    claim_token uuid NOT NULL,
    fence_epoch bigint NOT NULL CHECK (fence_epoch > 0),
    status varchar(24) NOT NULL CHECK (status IN ('claimed','retryable','completed','indeterminate','failed')),
    lease_expires_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    claimed_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    finished_at timestamptz NULL,
    record_payload jsonb NOT NULL,
    PRIMARY KEY (scope_kind,tenant_scope_id,execution_id),
    UNIQUE (scope_kind,tenant_scope_id,instance_id,action_id,attempt_number),
    UNIQUE (scope_kind,tenant_scope_id,claim_token),
    FOREIGN KEY (scope_kind,tenant_scope_id,instance_id,action_id)
        REFERENCES platform_workflow_recovery_actions(scope_kind,tenant_scope_id,instance_id,action_id) ON DELETE RESTRICT,
    CHECK (tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)
        AND ((scope_kind='P' AND tenant_id IS NULL) OR (scope_kind='T' AND tenant_id IS NOT NULL))),
    CHECK ((status='claimed' AND finished_at IS NULL) OR (status<>'claimed' AND finished_at IS NOT NULL))
);
CREATE INDEX ix_kf06_recovery_attempt_action
    ON platform_workflow_recovery_execution_attempts(scope_kind,tenant_scope_id,instance_id,action_id,attempt_number);
CREATE INDEX ix_kf06_recovery_attempt_expiry
    ON platform_workflow_recovery_execution_attempts(scope_kind,tenant_scope_id,status,lease_expires_at);
ALTER TABLE platform_workflow_recovery_execution_attempts ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_workflow_recovery_execution_attempts ON platform_workflow_recovery_execution_attempts
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform')
    WITH CHECK (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');
REVOKE ALL ON TABLE platform_workflow_recovery_execution_attempts FROM kelson_platform, kelson_tenant;
GRANT SELECT, INSERT, UPDATE ON TABLE platform_workflow_recovery_execution_attempts TO kelson_platform, kelson_tenant;
