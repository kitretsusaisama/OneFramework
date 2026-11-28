-- Roll back the CONT-05-04-02-01 execution projection. Preserve the expanded audit vocabulary:
-- execution audit entries are immutable history and must remain valid after the projection is removed.
DROP TABLE platform_workflow_recovery_execution_attempts;
DROP TABLE platform_workflow_recovery_executions;
