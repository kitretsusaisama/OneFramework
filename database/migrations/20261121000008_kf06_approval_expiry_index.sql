-- KF06 CONT-05-03-01: bounded, scoped approval-expiry sweeps.
CREATE INDEX ix_kf06_approval_expiry_due
    ON platform_workflow_approval_gates(scope_kind, tenant_scope_id, expires_at, instance_id, gate_id)
    WHERE resolved_at IS NULL;
