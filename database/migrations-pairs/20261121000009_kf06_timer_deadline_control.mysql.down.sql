-- Preserve paused timer delays while restoring the legacy timer status constraint.
UPDATE platform_workflow_timers
SET status='pending',
    due_at=DATE_ADD(UTC_TIMESTAMP(6), INTERVAL (COALESCE(remaining_ms,0)*1000) MICROSECOND),
    remaining_ms=NULL
WHERE status='suspended';

DROP INDEX ix_kf06_workflow_deadline_due ON platform_workflow_instances;
ALTER TABLE platform_workflow_timers DROP CHECK ck_kf06_timer_remaining;
ALTER TABLE platform_workflow_timers DROP CHECK ck_kf06_timer_status_v2;
ALTER TABLE platform_workflow_timers DROP COLUMN remaining_ms;
ALTER TABLE platform_workflow_timers ADD CONSTRAINT ck_kf06_timer_status
    CHECK(status IN ('pending','claimed','fired','cancelled'));
ALTER TABLE platform_workflow_instances DROP COLUMN deadline_at;
