-- KF-06 CONT-03: durable workflow runtime storage foundation.
-- JSON documents preserve the canonical contract; indexed columns support scoped
-- uniqueness, optimistic concurrency, leases and bounded queue scans.
CREATE TABLE platform_workflow_definitions (
    scope_kind char(1) NOT NULL CHECK (scope_kind IN ('P','T')),
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    workflow_id varchar(128) NOT NULL,
    definition_version bigint NOT NULL CHECK (definition_version > 0),
    definition_digest char(64) NOT NULL,
    manifest jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind, tenant_scope_id, workflow_id, definition_version),
    CONSTRAINT ck_kf06_definition_scope CHECK (
        tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)
        AND ((scope_kind = 'P' AND tenant_id IS NULL) OR (scope_kind = 'T' AND tenant_id IS NOT NULL))
    ),
    CONSTRAINT ck_kf06_definition_digest CHECK (definition_digest ~ '^[0-9a-f]{64}$')
);

CREATE TABLE platform_workflow_instances (
    scope_kind char(1) NOT NULL CHECK (scope_kind IN ('P','T')),
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    workflow_id varchar(128) NOT NULL,
    definition_version bigint NOT NULL,
    definition_digest char(64) NOT NULL,
    state varchar(32) NOT NULL,
    run_generation bigint NOT NULL CHECK (run_generation > 0),
    instance_version bigint NOT NULL CHECK (instance_version > 0),
    current_step_id varchar(128) NULL,
    record_payload jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind, tenant_scope_id, instance_id),
    CONSTRAINT fk_kf06_instance_definition FOREIGN KEY (scope_kind, tenant_scope_id, workflow_id, definition_version)
        REFERENCES platform_workflow_definitions(scope_kind, tenant_scope_id, workflow_id, definition_version),
    CONSTRAINT ck_kf06_instance_scope CHECK (
        tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)
        AND ((scope_kind = 'P' AND tenant_id IS NULL) OR (scope_kind = 'T' AND tenant_id IS NOT NULL))
    )
);
CREATE INDEX ix_kf06_workflow_instances_state ON platform_workflow_instances(scope_kind, tenant_scope_id, state, updated_at, instance_id);

CREATE TABLE platform_workflow_events (
    scope_kind char(1) NOT NULL,
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    event_sequence bigint NOT NULL CHECK (event_sequence > 0),
    event_id uuid NOT NULL,
    event_payload jsonb NOT NULL,
    occurred_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind, tenant_scope_id, instance_id, event_sequence),
    UNIQUE (scope_kind, tenant_scope_id, event_id),
    FOREIGN KEY (scope_kind, tenant_scope_id, instance_id)
        REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE
);
CREATE INDEX ix_kf06_workflow_events_time ON platform_workflow_events(scope_kind, tenant_scope_id, instance_id, occurred_at, event_sequence);

CREATE TABLE platform_workflow_wakeups (
    scope_kind char(1) NOT NULL,
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    event_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    reason varchar(128) NOT NULL,
    status varchar(16) NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','claimed','consumed','dead_letter')),
    available_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind, tenant_scope_id, event_id),
    FOREIGN KEY (scope_kind, tenant_scope_id, instance_id)
        REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE
);
CREATE INDEX ix_kf06_workflow_wakeups_due ON platform_workflow_wakeups(status, available_at, created_at);

CREATE TABLE platform_workflow_execution_leases (
    scope_kind char(1) NOT NULL,
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    lease_id uuid NULL,
    owner_id varchar(128) NULL,
    fence_generation bigint NOT NULL DEFAULT 0 CHECK (fence_generation >= 0),
    lease_expires_at timestamptz NULL,
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind, tenant_scope_id, instance_id),
    FOREIGN KEY (scope_kind, tenant_scope_id, instance_id)
        REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
    CHECK ((lease_id IS NULL AND owner_id IS NULL AND lease_expires_at IS NULL)
        OR (lease_id IS NOT NULL AND owner_id IS NOT NULL AND lease_expires_at IS NOT NULL))
);
CREATE INDEX ix_kf06_workflow_lease_expiry ON platform_workflow_execution_leases(lease_expires_at, tenant_scope_id, instance_id);

CREATE TABLE platform_workflow_step_attempts (
    scope_kind char(1) NOT NULL,
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    attempt_id uuid NOT NULL,
    run_generation bigint NOT NULL,
    step_id varchar(128) NOT NULL,
    attempt_number smallint NOT NULL CHECK (attempt_number > 0),
    effect_id uuid NOT NULL,
    request_digest char(64) NOT NULL,
    state varchar(32) NOT NULL,
    record_payload jsonb NOT NULL,
    started_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    finished_at timestamptz NULL,
    PRIMARY KEY (scope_kind, tenant_scope_id, attempt_id),
    UNIQUE (scope_kind, tenant_scope_id, effect_id, attempt_number),
    FOREIGN KEY (scope_kind, tenant_scope_id, instance_id)
        REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
    CHECK (request_digest ~ '^[0-9a-f]{64}$')
);
CREATE INDEX ix_kf06_step_attempts_instance ON platform_workflow_step_attempts(scope_kind, tenant_scope_id, instance_id, run_generation, step_id, attempt_number);

CREATE TABLE platform_workflow_checkpoints (
    scope_kind char(1) NOT NULL,
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    run_generation bigint NOT NULL,
    step_id varchar(128) NOT NULL,
    attempt_id uuid NOT NULL,
    effect_id uuid NOT NULL,
    output_payload jsonb NOT NULL,
    output_sha256 char(64) NOT NULL,
    record_payload jsonb NOT NULL,
    completed_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind, tenant_scope_id, instance_id, run_generation, step_id),
    UNIQUE (scope_kind, tenant_scope_id, effect_id),
    FOREIGN KEY (scope_kind, tenant_scope_id, instance_id)
        REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
    CHECK (output_sha256 ~ '^[0-9a-f]{64}$')
);

CREATE TABLE platform_workflow_compensations (
    scope_kind char(1) NOT NULL,
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    run_generation bigint NOT NULL,
    compensation_step_id varchar(128) NOT NULL,
    reverse_ordinal smallint NOT NULL CHECK (reverse_ordinal >= 0),
    effect_id uuid NOT NULL,
    state varchar(32) NOT NULL,
    record_payload jsonb NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind, tenant_scope_id, instance_id, run_generation, compensation_step_id),
    UNIQUE (scope_kind, tenant_scope_id, effect_id),
    FOREIGN KEY (scope_kind, tenant_scope_id, instance_id)
        REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE
);
CREATE INDEX ix_kf06_compensation_pending ON platform_workflow_compensations(scope_kind, tenant_scope_id, instance_id, run_generation, state, reverse_ordinal);

CREATE TABLE platform_workflow_approval_gates (
    scope_kind char(1) NOT NULL,
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    gate_id varchar(128) NOT NULL,
    policy_version varchar(128) NOT NULL,
    required_approvals smallint NOT NULL CHECK (required_approvals BETWEEN 1 AND 8),
    require_distinct_approvers boolean NOT NULL,
    dual_control boolean NOT NULL,
    expires_at timestamptz NOT NULL,
    resolved_at timestamptz NULL,
    record_payload jsonb NOT NULL,
    PRIMARY KEY (scope_kind, tenant_scope_id, instance_id, gate_id),
    FOREIGN KEY (scope_kind, tenant_scope_id, instance_id)
        REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
    CHECK (NOT dual_control OR (required_approvals >= 2 AND require_distinct_approvers))
);

CREATE TABLE platform_workflow_approvals (
    scope_kind char(1) NOT NULL,
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    gate_id varchar(128) NOT NULL,
    idempotency_id uuid NOT NULL,
    principal_id uuid NOT NULL,
    policy_version varchar(128) NOT NULL,
    approved boolean NOT NULL,
    record_payload jsonb NOT NULL,
    committed_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind, tenant_scope_id, instance_id, gate_id, idempotency_id),
    FOREIGN KEY (scope_kind, tenant_scope_id, instance_id)
        REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE
);
CREATE INDEX ix_kf06_approval_tally ON platform_workflow_approvals(scope_kind, tenant_scope_id, instance_id, gate_id, principal_id);

CREATE TABLE platform_workflow_timers (
    scope_kind char(1) NOT NULL,
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id uuid NOT NULL,
    timer_id uuid NOT NULL,
    instance_id uuid NOT NULL,
    due_at timestamptz NOT NULL,
    run_generation bigint NOT NULL,
    kind varchar(128) NOT NULL,
    status varchar(16) NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','claimed','fired','cancelled')),
    lease_id uuid NULL,
    owner_id varchar(128) NULL,
    fence_generation bigint NOT NULL DEFAULT 0,
    lease_expires_at timestamptz NULL,
    fired_event_id uuid NULL,
    record_payload jsonb NOT NULL,
    PRIMARY KEY (scope_kind, tenant_scope_id, timer_id),
    FOREIGN KEY (scope_kind, tenant_scope_id, instance_id)
        REFERENCES platform_workflow_instances(scope_kind, tenant_scope_id, instance_id) ON DELETE CASCADE,
    CHECK ((status = 'claimed' AND lease_id IS NOT NULL AND owner_id IS NOT NULL AND lease_expires_at IS NOT NULL)
        OR (status <> 'claimed' AND lease_id IS NULL AND owner_id IS NULL AND lease_expires_at IS NULL)),
    CHECK ((status = 'fired' AND fired_event_id IS NOT NULL) OR (status <> 'fired' AND fired_event_id IS NULL))
);
CREATE INDEX ix_kf06_workflow_timers_due ON platform_workflow_timers(status, due_at, tenant_scope_id, timer_id);

-- Enforce immutable definition versions and append-only event history at the database boundary.
-- Runtime roles are not table owners and may only SELECT/INSERT these ledgers.
CREATE OR REPLACE FUNCTION kf06_reject_workflow_history_update() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'workflow history table % is immutable', TG_TABLE_NAME USING ERRCODE = '55000';
END;
$$;
CREATE TRIGGER trg_kf06_workflow_definitions_immutable
    BEFORE UPDATE ON platform_workflow_definitions
    FOR EACH ROW EXECUTE FUNCTION kf06_reject_workflow_history_update();
CREATE TRIGGER trg_kf06_workflow_events_append_only
    BEFORE UPDATE ON platform_workflow_events
    FOR EACH ROW EXECUTE FUNCTION kf06_reject_workflow_history_update();
REVOKE UPDATE, DELETE ON TABLE platform_workflow_definitions, platform_workflow_events FROM kelson_platform, kelson_tenant;
GRANT SELECT, INSERT ON TABLE platform_workflow_definitions, platform_workflow_events TO kelson_platform, kelson_tenant;

-- Tenant roles only see their own tenant rows. Platform runtime roles may operate
-- across tenant/platform scope; table ownership remains with the migration owner.
DO $$
DECLARE t text;
BEGIN
  FOREACH t IN ARRAY ARRAY['platform_workflow_definitions','platform_workflow_instances','platform_workflow_events',
    'platform_workflow_wakeups','platform_workflow_execution_leases','platform_workflow_step_attempts',
    'platform_workflow_checkpoints','platform_workflow_compensations','platform_workflow_approval_gates','platform_workflow_approvals','platform_workflow_timers']
  LOOP
    EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY', t);
    EXECUTE format('CREATE POLICY tenant_isolation_%I ON %I USING (tenant_id = kelson_current_tenant() OR current_user = ''kelson_platform'') WITH CHECK (tenant_id = kelson_current_tenant() OR current_user = ''kelson_platform'')', t, t);
  END LOOP;
END $$;
