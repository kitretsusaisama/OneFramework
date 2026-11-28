-- Ensure every instance has a lockable lease row before deadline workers run.
INSERT IGNORE INTO platform_workflow_execution_leases(scope_kind,tenant_id,tenant_scope_id,instance_id)
SELECT scope_kind,tenant_id,tenant_scope_id,instance_id FROM platform_workflow_instances;

-- MySQL has no native RLS; fixed WorkflowAccessScope predicates remain mandatory.
-- The absolute deadline is derived from the immutable definition version at creation.
ALTER TABLE platform_workflow_instances ADD COLUMN deadline_at DATETIME(6) NULL;
UPDATE platform_workflow_instances i
JOIN platform_workflow_definitions d
  ON d.scope_kind=i.scope_kind AND d.tenant_scope_id=i.tenant_scope_id
 AND d.workflow_id=i.workflow_id AND d.definition_version=i.definition_version
SET i.deadline_at=DATE_ADD(
    i.created_at,
    INTERVAL (
      CASE
        WHEN JSON_TYPE(JSON_EXTRACT(d.manifest,'$.max_runtime_ms'))='INTEGER'
        THEN CASE
          WHEN CAST(JSON_UNQUOTE(JSON_EXTRACT(d.manifest,'$.max_runtime_ms')) AS DECIMAL(20,0)) BETWEEN 1 AND 2592000000
          THEN CAST(JSON_UNQUOTE(JSON_EXTRACT(d.manifest,'$.max_runtime_ms')) AS UNSIGNED)
          ELSE 2592000000
        END
        ELSE 2592000000
      END * 1000
    ) MICROSECOND
);
UPDATE platform_workflow_instances SET deadline_at=DATE_ADD(created_at,INTERVAL 30 DAY) WHERE deadline_at IS NULL;
ALTER TABLE platform_workflow_instances MODIFY COLUMN deadline_at DATETIME(6) NOT NULL;
CREATE INDEX ix_kf06_workflow_deadline_due
    ON platform_workflow_instances(scope_kind,tenant_scope_id,deadline_at,instance_id);

ALTER TABLE platform_workflow_timers ADD COLUMN remaining_ms BIGINT NULL;
ALTER TABLE platform_workflow_timers DROP CHECK ck_kf06_timer_status;
ALTER TABLE platform_workflow_timers ADD CONSTRAINT ck_kf06_timer_status_v2
    CHECK(status IN ('pending','claimed','fired','cancelled','suspended'));
ALTER TABLE platform_workflow_timers ADD CONSTRAINT ck_kf06_timer_remaining
    CHECK((status='suspended' AND remaining_ms IS NOT NULL AND remaining_ms>=0)
       OR (status<>'suspended' AND remaining_ms IS NULL));
