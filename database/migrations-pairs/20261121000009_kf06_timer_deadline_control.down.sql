-- A rollback must not leave suspended rows that violate the old status constraint.
-- Convert them to pending and preserve their remaining delay against the database clock.
UPDATE platform_workflow_timers
SET status='pending',
    due_at=clock_timestamp()+(COALESCE(remaining_ms,0)*interval '1 millisecond'),
    remaining_ms=NULL
WHERE status='suspended';

DROP INDEX IF EXISTS ix_kf06_workflow_deadline_due;
ALTER TABLE platform_workflow_timers DROP CONSTRAINT IF EXISTS ck_kf06_workflow_timer_remaining;
ALTER TABLE platform_workflow_timers DROP CONSTRAINT IF EXISTS ck_kf06_workflow_timer_status_v2;
ALTER TABLE platform_workflow_timers DROP COLUMN IF EXISTS remaining_ms;
ALTER TABLE platform_workflow_timers ADD CONSTRAINT platform_workflow_timers_status_check
    CHECK (status IN ('pending','claimed','fired','cancelled'));
ALTER TABLE platform_workflow_instances DROP COLUMN IF EXISTS deadline_at;
