-- KF06 CONT-05-04-02-01: durable recovery execution claim projection.
-- MySQL uses fixed adapter scope predicates; a shared credential is not an RLS boundary.
CREATE TABLE platform_workflow_recovery_executions (
 scope_kind CHAR(1) NOT NULL,
 tenant_id BINARY(16) NULL,
 tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL,
 action_id BINARY(16) NOT NULL,
 execution_id BINARY(16) NOT NULL,
 worker_principal_id BINARY(16) NOT NULL,
 worker_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 policy_version VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 attempt_number SMALLINT NOT NULL,
 claim_token BINARY(16) NOT NULL,
 fence_epoch BIGINT UNSIGNED NOT NULL,
 status VARCHAR(24) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 lease_expires_at DATETIME(6) NOT NULL,
 created_at DATETIME(6) NOT NULL,
 claimed_at DATETIME(6) NOT NULL,
 updated_at DATETIME(6) NOT NULL,
 finished_at DATETIME(6) NULL,
 record_payload JSON NOT NULL,
 PRIMARY KEY(scope_kind,tenant_scope_id,instance_id,action_id),
 UNIQUE KEY uq_kf06_recovery_execution_id(scope_kind,tenant_scope_id,execution_id),
 UNIQUE KEY uq_kf06_recovery_execution_claim(scope_kind,tenant_scope_id,claim_token),
 KEY ix_kf06_recovery_execution_expiry(scope_kind,tenant_scope_id,status,lease_expires_at,instance_id,action_id),
 KEY ix_kf06_recovery_execution_worker(scope_kind,tenant_scope_id,worker_id,status,updated_at),
 CONSTRAINT ck_kf06_recovery_execution_scope CHECK((scope_kind='P' AND tenant_id IS NULL AND tenant_scope_id=UNHEX(REPEAT('00',16))) OR (scope_kind='T' AND tenant_id IS NOT NULL AND tenant_scope_id=tenant_id)),
 CONSTRAINT ck_kf06_recovery_execution_attempt CHECK(attempt_number BETWEEN 1 AND 5),
 CONSTRAINT ck_kf06_recovery_execution_fence CHECK(fence_epoch>0),
 CONSTRAINT ck_kf06_recovery_execution_status CHECK(status IN ('claimed','retryable','completed','indeterminate','failed')),
 CONSTRAINT ck_kf06_recovery_execution_terminal CHECK((status='claimed' AND finished_at IS NULL) OR (status<>'claimed' AND finished_at IS NOT NULL)),
 CONSTRAINT fk_kf06_recovery_execution_action FOREIGN KEY(scope_kind,tenant_scope_id,instance_id,action_id)
   REFERENCES platform_workflow_recovery_actions(scope_kind,tenant_scope_id,instance_id,action_id) ON DELETE RESTRICT,
 CONSTRAINT fk_kf06_recovery_execution_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT
) ENGINE=InnoDB;

ALTER TABLE platform_workflow_recovery_audit
 DROP CHECK ck_kf06_recovery_audit_kind;
ALTER TABLE platform_workflow_recovery_audit
 ADD CONSTRAINT ck_kf06_recovery_audit_kind CHECK(event_kind IN (
   'requested','approved','rejected','expired','stale','execution_claimed','execution_completed',
   'execution_retryable','execution_indeterminate','execution_failed'
 ));


-- One row per host-supplied execution request. Keep prior attempt identities across retries.
CREATE TABLE platform_workflow_recovery_execution_attempts (
 scope_kind CHAR(1) NOT NULL,
 tenant_id BINARY(16) NULL,
 tenant_scope_id BINARY(16) NOT NULL,
 instance_id BINARY(16) NOT NULL,
 action_id BINARY(16) NOT NULL,
 execution_id BINARY(16) NOT NULL,
 worker_principal_id BINARY(16) NOT NULL,
 worker_id VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 policy_version VARCHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 attempt_number SMALLINT NOT NULL,
 claim_token BINARY(16) NOT NULL,
 fence_epoch BIGINT UNSIGNED NOT NULL,
 status VARCHAR(24) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 lease_expires_at DATETIME(6) NOT NULL,
 created_at DATETIME(6) NOT NULL,
 claimed_at DATETIME(6) NOT NULL,
 updated_at DATETIME(6) NOT NULL,
 finished_at DATETIME(6) NULL,
 record_payload JSON NOT NULL,
 PRIMARY KEY(scope_kind,tenant_scope_id,execution_id),
 UNIQUE KEY uq_kf06_recovery_attempt_number(scope_kind,tenant_scope_id,instance_id,action_id,attempt_number),
 UNIQUE KEY uq_kf06_recovery_attempt_claim(scope_kind,tenant_scope_id,claim_token),
 KEY ix_kf06_recovery_attempt_action(scope_kind,tenant_scope_id,instance_id,action_id,attempt_number),
 KEY ix_kf06_recovery_attempt_expiry(scope_kind,tenant_scope_id,status,lease_expires_at),
 CONSTRAINT ck_kf06_recovery_attempt_scope CHECK((scope_kind='P' AND tenant_id IS NULL AND tenant_scope_id=UNHEX(REPEAT('00',16))) OR (scope_kind='T' AND tenant_id IS NOT NULL AND tenant_scope_id=tenant_id)),
 CONSTRAINT ck_kf06_recovery_attempt_number CHECK(attempt_number BETWEEN 1 AND 5),
 CONSTRAINT ck_kf06_recovery_attempt_fence CHECK(fence_epoch>0),
 CONSTRAINT ck_kf06_recovery_attempt_status CHECK(status IN ('claimed','retryable','completed','indeterminate','failed')),
 CONSTRAINT ck_kf06_recovery_attempt_terminal CHECK((status='claimed' AND finished_at IS NULL) OR (status<>'claimed' AND finished_at IS NOT NULL)),
 CONSTRAINT fk_kf06_recovery_attempt_action FOREIGN KEY(scope_kind,tenant_scope_id,instance_id,action_id)
   REFERENCES platform_workflow_recovery_actions(scope_kind,tenant_scope_id,instance_id,action_id) ON DELETE RESTRICT,
 CONSTRAINT fk_kf06_recovery_attempt_tenant FOREIGN KEY(tenant_id) REFERENCES tenants(id) ON DELETE RESTRICT
) ENGINE=InnoDB;
