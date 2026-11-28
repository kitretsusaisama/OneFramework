-- KF13.01: durable receipt for uncertain-commit recovery (MySQL 8).
CREATE TABLE platform_workflow_recovery_operation_commits (
    scope_kind CHAR(1) NOT NULL,
    tenant_id BINARY(16) NULL,
    tenant_scope_id BINARY(16) NOT NULL,
    instance_id BINARY(16) NOT NULL,
    action_id BINARY(16) NOT NULL,
    execution_id BINARY(16) NOT NULL,
    command_digest CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    event_id BINARY(16) NOT NULL,
    receipt_payload JSON NOT NULL,
    created_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
    PRIMARY KEY(scope_kind,tenant_scope_id,execution_id),
    UNIQUE KEY uq_kf13_recovery_commit_action(scope_kind,tenant_scope_id,action_id),
    UNIQUE KEY uq_kf13_recovery_commit_event(scope_kind,tenant_scope_id,event_id),
    KEY ix_kf13_recovery_commit_action(scope_kind,tenant_scope_id,instance_id,action_id,created_at),
    CONSTRAINT ck_kf13_recovery_commit_scope CHECK ((scope_kind='P' AND tenant_id IS NULL AND tenant_scope_id=UNHEX(REPEAT('00',16))) OR (scope_kind='T' AND tenant_id IS NOT NULL AND tenant_scope_id=tenant_id)),
    CONSTRAINT ck_kf13_recovery_commit_digest CHECK(command_digest REGEXP '^[0-9a-f]{64}$'),
    CONSTRAINT fk_kf13_recovery_commit_action FOREIGN KEY(scope_kind,tenant_scope_id,instance_id,action_id)
        REFERENCES platform_workflow_recovery_actions(scope_kind,tenant_scope_id,instance_id,action_id) ON DELETE RESTRICT,
    CONSTRAINT fk_kf13_recovery_commit_execution FOREIGN KEY(scope_kind,tenant_scope_id,execution_id)
        REFERENCES platform_workflow_recovery_execution_attempts(scope_kind,tenant_scope_id,execution_id) ON DELETE RESTRICT,
    CONSTRAINT fk_kf13_recovery_commit_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT
) ENGINE=InnoDB;

ALTER TABLE platform_workflow_recovery_audit DROP CHECK ck_kf06_recovery_audit_kind;
ALTER TABLE platform_workflow_recovery_audit ADD CONSTRAINT ck_kf06_recovery_audit_kind CHECK(event_kind IN (
 'requested','approved','rejected','expired','stale','execution_claimed','execution_completed',
 'execution_retryable','execution_indeterminate','execution_failed','operation_committed'
));
