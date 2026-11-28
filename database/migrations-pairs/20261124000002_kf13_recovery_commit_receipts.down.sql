ALTER TABLE platform_workflow_recovery_audit DROP CONSTRAINT ck_kf06_recovery_audit_kind;
ALTER TABLE platform_workflow_recovery_audit ADD CONSTRAINT ck_kf06_recovery_audit_kind CHECK (
    event_kind IN ('requested','approved','rejected','expired','stale','execution_claimed','execution_completed',
                   'execution_retryable','execution_indeterminate','execution_failed')
);
DROP TABLE platform_workflow_recovery_operation_commits;
