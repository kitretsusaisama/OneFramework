-- Ensure every instance has a lockable lease row before deadline workers run.
-- This allows deadline sweeps to preserve the global lease -> instance lock order.
INSERT INTO platform_workflow_execution_leases(scope_kind,tenant_id,tenant_scope_id,instance_id)
SELECT scope_kind,tenant_id,tenant_scope_id,instance_id FROM platform_workflow_instances
ON CONFLICT DO NOTHING;

-- KF06 CONT-05-03-02-01: immutable workflow deadline and pause/resume timer state.
-- The definition's max_runtime_ms establishes one absolute deadline at instance creation.
ALTER TABLE platform_workflow_instances ADD COLUMN deadline_at timestamptz;
UPDATE platform_workflow_instances i
SET deadline_at = i.created_at + (
    CASE
      WHEN jsonb_typeof(d.manifest->'max_runtime_ms') = 'number'
      THEN CASE
        WHEN (d.manifest->>'max_runtime_ms')::numeric BETWEEN 1 AND 2592000000
         AND trunc((d.manifest->>'max_runtime_ms')::numeric) = (d.manifest->>'max_runtime_ms')::numeric
        THEN (d.manifest->>'max_runtime_ms')::bigint
        ELSE 2592000000
      END
      ELSE 2592000000
    END * interval '1 millisecond'
)
FROM platform_workflow_definitions d
WHERE d.scope_kind=i.scope_kind AND d.tenant_scope_id=i.tenant_scope_id
  AND d.workflow_id=i.workflow_id AND d.definition_version=i.definition_version;
UPDATE platform_workflow_instances SET deadline_at=created_at + interval '30 days' WHERE deadline_at IS NULL;
ALTER TABLE platform_workflow_instances ALTER COLUMN deadline_at SET NOT NULL;
CREATE INDEX ix_kf06_workflow_deadline_due
    ON platform_workflow_instances(scope_kind,tenant_scope_id,deadline_at,instance_id)
    WHERE state NOT IN ('completed','failed','cancelled','quarantined');

ALTER TABLE platform_workflow_timers ADD COLUMN remaining_ms bigint NULL;
ALTER TABLE platform_workflow_timers DROP CONSTRAINT IF EXISTS platform_workflow_timers_status_check;
ALTER TABLE platform_workflow_timers ADD CONSTRAINT ck_kf06_workflow_timer_status_v2
    CHECK (status IN ('pending','claimed','fired','cancelled','suspended'));
ALTER TABLE platform_workflow_timers ADD CONSTRAINT ck_kf06_workflow_timer_remaining
    CHECK ((status='suspended' AND remaining_ms IS NOT NULL AND remaining_ms >= 0)
        OR (status<>'suspended' AND remaining_ms IS NULL));
