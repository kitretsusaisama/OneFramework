-- KF-06 CONT-03 durable workflow storage foundation. MySQL has no native RLS;
-- every adapter operation must use its fixed WorkflowAccessScope predicate.
CREATE TABLE platform_workflow_definitions (
 scope_kind CHAR(1) NOT NULL,
 tenant_id BINARY(16) NULL,
 tenant_scope_id BINARY(16) NOT NULL,
 workflow_id VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
 definition_version BIGINT NOT NULL,
 definition_digest CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 manifest JSON NOT NULL,
 created_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
 PRIMARY KEY(scope_kind, tenant_scope_id, workflow_id, definition_version),
 CONSTRAINT ck_kf06_definition_scope CHECK ((scope_kind='P' AND tenant_id IS NULL AND tenant_scope_id=UNHEX(REPEAT('00',16))) OR (scope_kind='T' AND tenant_id IS NOT NULL AND tenant_scope_id=tenant_id)),
 CONSTRAINT ck_kf06_definition_version CHECK(definition_version > 0),
 CONSTRAINT ck_kf06_definition_digest CHECK(definition_digest REGEXP '^[0-9a-f]{64}$'),
 CONSTRAINT fk_kf06_definition_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE platform_workflow_instances (
 scope_kind CHAR(1) NOT NULL, tenant_id BINARY(16) NULL, tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL, workflow_id VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
 definition_version BIGINT NOT NULL, definition_digest CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 state VARCHAR(32) NOT NULL, run_generation BIGINT NOT NULL, instance_version BIGINT NOT NULL,
 current_step_id VARCHAR(128) NULL, record_payload JSON NOT NULL,
 created_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6), updated_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
 PRIMARY KEY(scope_kind, tenant_scope_id, instance_id),
 KEY ix_kf06_workflow_instances_state(scope_kind, tenant_scope_id, state, updated_at, instance_id),
 CONSTRAINT ck_kf06_instance_scope CHECK ((scope_kind='P' AND tenant_id IS NULL AND tenant_scope_id=UNHEX(REPEAT('00',16))) OR (scope_kind='T' AND tenant_id IS NOT NULL AND tenant_scope_id=tenant_id)),
 CONSTRAINT ck_kf06_instance_generations CHECK(run_generation > 0 AND instance_version > 0),
 CONSTRAINT fk_kf06_instance_definition FOREIGN KEY(scope_kind, tenant_scope_id, workflow_id, definition_version) REFERENCES platform_workflow_definitions(scope_kind, tenant_scope_id, workflow_id, definition_version),
 CONSTRAINT fk_kf06_instance_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE platform_workflow_events (
 scope_kind CHAR(1) NOT NULL, tenant_id BINARY(16) NULL, tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL, event_sequence BIGINT NOT NULL, event_id BINARY(16) NOT NULL,
 event_payload JSON NOT NULL, occurred_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
 PRIMARY KEY(scope_kind, tenant_scope_id, instance_id, event_sequence),
 UNIQUE KEY uq_kf06_workflow_event_id(scope_kind, tenant_scope_id, event_id),
 CONSTRAINT ck_kf06_event_sequence CHECK(event_sequence > 0),
 CONSTRAINT fk_kf06_event_instance FOREIGN KEY(scope_kind, tenant_scope_id, instance_id) REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
 CONSTRAINT fk_kf06_event_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE platform_workflow_wakeups (
 scope_kind CHAR(1) NOT NULL, tenant_id BINARY(16) NULL, tenant_scope_id BINARY(16) NOT NULL,
 event_id BINARY(16) NOT NULL, instance_id BINARY(16) NOT NULL, reason VARCHAR(128) NOT NULL,
 status VARCHAR(16) NOT NULL DEFAULT 'pending', available_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
 created_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
 PRIMARY KEY(scope_kind, tenant_scope_id, event_id), KEY ix_kf06_workflow_wakeups_due(status, available_at, created_at),
 CONSTRAINT ck_kf06_wakeup_status CHECK(status IN ('pending','claimed','consumed','dead_letter')),
 CONSTRAINT fk_kf06_wakeup_instance FOREIGN KEY(scope_kind, tenant_scope_id, instance_id) REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
 CONSTRAINT fk_kf06_wakeup_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE platform_workflow_execution_leases (
 scope_kind CHAR(1) NOT NULL, tenant_id BINARY(16) NULL, tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL, lease_id BINARY(16) NULL, owner_id VARCHAR(128) NULL,
 fence_generation BIGINT NOT NULL DEFAULT 0, lease_expires_at DATETIME(6) NULL,
 updated_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6), PRIMARY KEY(scope_kind, tenant_scope_id, instance_id),
 KEY ix_kf06_workflow_lease_expiry(lease_expires_at, tenant_scope_id, instance_id),
 CONSTRAINT ck_kf06_lease_shape CHECK((lease_id IS NULL AND owner_id IS NULL AND lease_expires_at IS NULL) OR (lease_id IS NOT NULL AND owner_id IS NOT NULL AND lease_expires_at IS NOT NULL)),
 CONSTRAINT fk_kf06_lease_instance FOREIGN KEY(scope_kind, tenant_scope_id, instance_id) REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
 CONSTRAINT fk_kf06_lease_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE platform_workflow_step_attempts (
 scope_kind CHAR(1) NOT NULL, tenant_id BINARY(16) NULL, tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL, attempt_id BINARY(16) NOT NULL, run_generation BIGINT NOT NULL,
 step_id VARCHAR(128) NOT NULL, attempt_number SMALLINT NOT NULL, effect_id BINARY(16) NOT NULL,
 request_digest CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL, state VARCHAR(32) NOT NULL,
 record_payload JSON NOT NULL, started_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6), finished_at DATETIME(6) NULL,
 PRIMARY KEY(scope_kind, tenant_scope_id, attempt_id), UNIQUE KEY uq_kf06_step_effect_attempt(scope_kind, tenant_scope_id, effect_id, attempt_number),
 KEY ix_kf06_step_attempts_instance(scope_kind, tenant_scope_id, instance_id, run_generation, step_id, attempt_number),
 CONSTRAINT ck_kf06_step_attempt_digest CHECK(request_digest REGEXP '^[0-9a-f]{64}$'),
 CONSTRAINT fk_kf06_attempt_instance FOREIGN KEY(scope_kind, tenant_scope_id, instance_id) REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
 CONSTRAINT fk_kf06_attempt_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE platform_workflow_checkpoints (
 scope_kind CHAR(1) NOT NULL, tenant_id BINARY(16) NULL, tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL, run_generation BIGINT NOT NULL, step_id VARCHAR(128) NOT NULL,
 attempt_id BINARY(16) NOT NULL, effect_id BINARY(16) NOT NULL, output_payload JSON NOT NULL,
 output_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL, record_payload JSON NOT NULL, completed_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
 PRIMARY KEY(scope_kind, tenant_scope_id, instance_id, run_generation, step_id), UNIQUE KEY uq_kf06_checkpoint_effect(scope_kind, tenant_scope_id, effect_id),
 CONSTRAINT ck_kf06_checkpoint_digest CHECK(output_sha256 REGEXP '^[0-9a-f]{64}$'),
 CONSTRAINT fk_kf06_checkpoint_instance FOREIGN KEY(scope_kind, tenant_scope_id, instance_id) REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
 CONSTRAINT fk_kf06_checkpoint_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE platform_workflow_compensations (
 scope_kind CHAR(1) NOT NULL, tenant_id BINARY(16) NULL, tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL, run_generation BIGINT NOT NULL, compensation_step_id VARCHAR(128) NOT NULL,
 reverse_ordinal SMALLINT NOT NULL, effect_id BINARY(16) NOT NULL, state VARCHAR(32) NOT NULL,
 record_payload JSON NOT NULL, updated_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
 PRIMARY KEY(scope_kind, tenant_scope_id, instance_id, run_generation, compensation_step_id), UNIQUE KEY uq_kf06_comp_effect(scope_kind, tenant_scope_id, effect_id),
 KEY ix_kf06_compensation_pending(scope_kind, tenant_scope_id, instance_id, run_generation, state, reverse_ordinal),
 CONSTRAINT fk_kf06_comp_instance FOREIGN KEY(scope_kind, tenant_scope_id, instance_id) REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
 CONSTRAINT fk_kf06_comp_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE platform_workflow_approval_gates (
 scope_kind CHAR(1) NOT NULL, tenant_id BINARY(16) NULL, tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL, gate_id VARCHAR(128) NOT NULL, policy_version VARCHAR(128) NOT NULL,
 required_approvals SMALLINT NOT NULL, require_distinct_approvers BOOLEAN NOT NULL, dual_control BOOLEAN NOT NULL,
 expires_at DATETIME(6) NOT NULL, resolved_at DATETIME(6) NULL, record_payload JSON NOT NULL,
 PRIMARY KEY(scope_kind, tenant_scope_id, instance_id, gate_id),
 CONSTRAINT ck_kf06_approval_gate_policy CHECK(required_approvals BETWEEN 1 AND 8 AND (dual_control=FALSE OR (required_approvals >= 2 AND require_distinct_approvers=TRUE))),
 CONSTRAINT fk_kf06_approval_gate_instance FOREIGN KEY(scope_kind, tenant_scope_id, instance_id) REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
 CONSTRAINT fk_kf06_approval_gate_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE platform_workflow_approvals (
 scope_kind CHAR(1) NOT NULL, tenant_id BINARY(16) NULL, tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL, gate_id VARCHAR(128) NOT NULL, idempotency_id BINARY(16) NOT NULL,
 principal_id BINARY(16) NOT NULL, policy_version VARCHAR(128) NOT NULL, approved BOOLEAN NOT NULL,
 record_payload JSON NOT NULL, committed_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
 PRIMARY KEY(scope_kind, tenant_scope_id, instance_id, gate_id, idempotency_id),
 KEY ix_kf06_approval_tally(scope_kind, tenant_scope_id, instance_id, gate_id, principal_id),
 CONSTRAINT fk_kf06_approval_instance FOREIGN KEY(scope_kind, tenant_scope_id, instance_id) REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
 CONSTRAINT fk_kf06_approval_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE CASCADE
) ENGINE=InnoDB;

CREATE TABLE platform_workflow_timers (
 scope_kind CHAR(1) NOT NULL, tenant_id BINARY(16) NULL, tenant_scope_id BINARY(16) NOT NULL,
 timer_id BINARY(16) NOT NULL, instance_id BINARY(16) NOT NULL, due_at DATETIME(6) NOT NULL,
 run_generation BIGINT NOT NULL, kind VARCHAR(128) NOT NULL, status VARCHAR(16) NOT NULL DEFAULT 'pending',
 lease_id BINARY(16) NULL, owner_id VARCHAR(128) NULL, fence_generation BIGINT NOT NULL DEFAULT 0,
 lease_expires_at DATETIME(6) NULL, fired_event_id BINARY(16) NULL, record_payload JSON NOT NULL,
 PRIMARY KEY(scope_kind, tenant_scope_id, timer_id), KEY ix_kf06_workflow_timers_due(status, due_at, tenant_scope_id, timer_id),
 CONSTRAINT ck_kf06_timer_status CHECK(status IN ('pending','claimed','fired','cancelled')),
 CONSTRAINT ck_kf06_timer_lease CHECK((status='claimed' AND lease_id IS NOT NULL AND owner_id IS NOT NULL AND lease_expires_at IS NOT NULL) OR (status<>'claimed' AND lease_id IS NULL AND owner_id IS NULL AND lease_expires_at IS NULL)),
 CONSTRAINT ck_kf06_timer_fired_event CHECK((status='fired' AND fired_event_id IS NOT NULL) OR (status<>'fired' AND fired_event_id IS NULL)),
 CONSTRAINT fk_kf06_timer_instance FOREIGN KEY(scope_kind, tenant_scope_id, instance_id) REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
 CONSTRAINT fk_kf06_timer_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE CASCADE
) ENGINE=InnoDB;

-- Enforce immutable definition versions and append-only event history for direct SQL writes.
-- InnoDB foreign-key cascades remain the controlled tenant/instance purge path.
CREATE TRIGGER trg_kf06_workflow_definitions_no_update BEFORE UPDATE ON platform_workflow_definitions
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'workflow definition versions are immutable';
CREATE TRIGGER trg_kf06_workflow_definitions_no_delete BEFORE DELETE ON platform_workflow_definitions
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'workflow definition versions are immutable';
CREATE TRIGGER trg_kf06_workflow_events_no_update BEFORE UPDATE ON platform_workflow_events
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'workflow event history is append-only';
CREATE TRIGGER trg_kf06_workflow_events_no_delete BEFORE DELETE ON platform_workflow_events
FOR EACH ROW SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'workflow event history is append-only';
