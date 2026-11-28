-- KF06 CONT-05-04-01: durable governed operator-recovery requests, dual-control approvals,
-- and per-action append-only hash-chained audit. MySQL access remains explicitly scope-qualified.
CREATE TABLE platform_workflow_recovery_actions (
 scope_kind CHAR(1) NOT NULL,
 tenant_id BINARY(16) NULL,
 tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL,
 action_id BINARY(16) NOT NULL,
 idempotency_id BINARY(16) NOT NULL,
 operation_kind VARCHAR(32) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 expected_state VARCHAR(32) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 expected_instance_version BIGINT NOT NULL,
 expected_run_generation BIGINT NOT NULL,
 requested_by BINARY(16) NOT NULL,
 policy_version VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 required_approvals SMALLINT NOT NULL,
 approved_count SMALLINT NOT NULL DEFAULT 0,
 status VARCHAR(24) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 request_digest CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 expires_at DATETIME(6) NOT NULL,
 audit_sequence BIGINT NOT NULL DEFAULT 0,
 audit_head_hash CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 record_payload JSON NOT NULL,
 created_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
 updated_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
 PRIMARY KEY(scope_kind,tenant_scope_id,action_id),
 UNIQUE KEY uq_kf06_recovery_action_instance(scope_kind,tenant_scope_id,instance_id,action_id),
 UNIQUE KEY uq_kf06_recovery_action_idempotency(scope_kind,tenant_scope_id,instance_id,idempotency_id),
 KEY ix_kf06_recovery_action_expiry(scope_kind,tenant_scope_id,status,expires_at,instance_id,action_id),
 KEY ix_kf06_recovery_action_instance(scope_kind,tenant_scope_id,instance_id,created_at,action_id),
 CONSTRAINT ck_kf06_recovery_action_scope CHECK((scope_kind='P' AND tenant_id IS NULL AND tenant_scope_id=UNHEX(REPEAT('00',16))) OR (scope_kind='T' AND tenant_id IS NOT NULL AND tenant_scope_id=tenant_id)),
 CONSTRAINT ck_kf06_recovery_action_kind CHECK(operation_kind IN ('release_quarantine','replay_step','migrate_definition')),
 CONSTRAINT ck_kf06_recovery_action_versions CHECK(expected_instance_version>0 AND expected_run_generation>0),
 CONSTRAINT ck_kf06_recovery_action_quorum CHECK(required_approvals BETWEEN 2 AND 8 AND approved_count BETWEEN 0 AND required_approvals),
 CONSTRAINT ck_kf06_recovery_action_status CHECK(status IN ('awaiting_approval','approved','rejected','expired','stale')),
 CONSTRAINT ck_kf06_recovery_action_digest CHECK(request_digest REGEXP '^[0-9a-f]{64}$' AND audit_head_hash REGEXP '^[0-9a-f]{64}$'),
 CONSTRAINT fk_kf06_recovery_action_instance FOREIGN KEY(scope_kind,tenant_scope_id,instance_id) REFERENCES platform_workflow_instances(scope_kind,tenant_scope_id,instance_id) ON DELETE RESTRICT,
 CONSTRAINT fk_kf06_recovery_action_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT
) ENGINE=InnoDB;

CREATE TABLE platform_workflow_recovery_approvals (
 scope_kind CHAR(1) NOT NULL,
 tenant_id BINARY(16) NULL,
 tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL,
 action_id BINARY(16) NOT NULL,
 approval_id BINARY(16) NOT NULL,
 principal_id BINARY(16) NOT NULL,
 approved BOOLEAN NOT NULL,
 policy_version VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 decision_digest CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 record_payload JSON NOT NULL,
 committed_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
 PRIMARY KEY(scope_kind,tenant_scope_id,action_id,approval_id),
 UNIQUE KEY uq_kf06_recovery_approval_principal(scope_kind,tenant_scope_id,action_id,principal_id),
 CONSTRAINT ck_kf06_recovery_approval_scope CHECK((scope_kind='P' AND tenant_id IS NULL AND tenant_scope_id=UNHEX(REPEAT('00',16))) OR (scope_kind='T' AND tenant_id IS NOT NULL AND tenant_scope_id=tenant_id)),
 CONSTRAINT ck_kf06_recovery_approval_digest CHECK(decision_digest REGEXP '^[0-9a-f]{64}$'),
 CONSTRAINT fk_kf06_recovery_approval_action FOREIGN KEY(scope_kind,tenant_scope_id,instance_id,action_id) REFERENCES platform_workflow_recovery_actions(scope_kind,tenant_scope_id,instance_id,action_id) ON DELETE RESTRICT,
 CONSTRAINT fk_kf06_recovery_approval_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT
) ENGINE=InnoDB;

CREATE TABLE platform_workflow_recovery_audit (
 scope_kind CHAR(1) NOT NULL,
 tenant_id BINARY(16) NULL,
 tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL,
 action_id BINARY(16) NOT NULL,
 audit_sequence BIGINT NOT NULL,
 event_id BINARY(16) NOT NULL,
 event_kind VARCHAR(24) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 actor_id BINARY(16) NULL,
 entry_hash CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 record_payload JSON NOT NULL,
 occurred_at DATETIME(6) NOT NULL DEFAULT UTC_TIMESTAMP(6),
 PRIMARY KEY(scope_kind,tenant_scope_id,action_id,audit_sequence),
 UNIQUE KEY uq_kf06_recovery_audit_event(scope_kind,tenant_scope_id,event_id),
 CONSTRAINT ck_kf06_recovery_audit_scope CHECK((scope_kind='P' AND tenant_id IS NULL AND tenant_scope_id=UNHEX(REPEAT('00',16))) OR (scope_kind='T' AND tenant_id IS NOT NULL AND tenant_scope_id=tenant_id)),
 CONSTRAINT ck_kf06_recovery_audit_sequence CHECK(audit_sequence>0),
 CONSTRAINT ck_kf06_recovery_audit_kind CHECK(event_kind IN ('requested','approved','rejected','expired','stale')),
 CONSTRAINT ck_kf06_recovery_audit_hash CHECK(entry_hash REGEXP '^[0-9a-f]{64}$'),
 CONSTRAINT fk_kf06_recovery_audit_action FOREIGN KEY(scope_kind,tenant_scope_id,instance_id,action_id) REFERENCES platform_workflow_recovery_actions(scope_kind,tenant_scope_id,instance_id,action_id) ON DELETE RESTRICT,
 CONSTRAINT fk_kf06_recovery_audit_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT
) ENGINE=InnoDB;

DELIMITER $$
CREATE TRIGGER trg_kf06_recovery_approvals_no_update BEFORE UPDATE ON platform_workflow_recovery_approvals
FOR EACH ROW BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='workflow recovery approvals are append-only'; END$$
CREATE TRIGGER trg_kf06_recovery_approvals_no_delete BEFORE DELETE ON platform_workflow_recovery_approvals
FOR EACH ROW BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='workflow recovery approvals are append-only'; END$$
CREATE TRIGGER trg_kf06_recovery_audit_no_update BEFORE UPDATE ON platform_workflow_recovery_audit
FOR EACH ROW BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='workflow recovery audit is append-only'; END$$
CREATE TRIGGER trg_kf06_recovery_audit_no_delete BEFORE DELETE ON platform_workflow_recovery_audit
FOR EACH ROW BEGIN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT='workflow recovery audit is append-only'; END$$
DELIMITER ;
