DROP TRIGGER IF EXISTS trg_kf06_recovery_audit_no_delete;
DROP TRIGGER IF EXISTS trg_kf06_recovery_audit_no_update;
DROP TRIGGER IF EXISTS trg_kf06_recovery_approvals_no_delete;
DROP TRIGGER IF EXISTS trg_kf06_recovery_approvals_no_update;
DROP TABLE IF EXISTS platform_workflow_recovery_audit;
DROP TABLE IF EXISTS platform_workflow_recovery_approvals;
DROP TABLE IF EXISTS platform_workflow_recovery_actions;
