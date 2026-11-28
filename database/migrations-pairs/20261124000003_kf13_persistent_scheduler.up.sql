-- KF13.04: durable schedule definitions and uniquely identified occurrences.
CREATE TABLE platform_scheduler_schedules (
    scope_kind char(1) NOT NULL CHECK (scope_kind IN ('P','T')),
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    tenant_scope_id uuid NOT NULL,
    schedule_key text NOT NULL,
    schedule_version bigint NOT NULL CHECK (schedule_version > 0),
    definition_digest char(64) NOT NULL CHECK (definition_digest ~ '^[0-9a-f]{64}$'),
    item_payload jsonb NOT NULL,
    next_fire_at_epoch_ms bigint NULL,
    enabled boolean NOT NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind,tenant_scope_id,schedule_key),
    CHECK (tenant_scope_id = COALESCE(tenant_id,'00000000-0000-0000-0000-000000000000'::uuid)
       AND ((scope_kind='P' AND tenant_id IS NULL) OR (scope_kind='T' AND tenant_id IS NOT NULL))),
    CHECK (length(btrim(schedule_key)) BETWEEN 1 AND 512),
    CHECK (next_fire_at_epoch_ms IS NULL OR next_fire_at_epoch_ms >= 0)
);
CREATE INDEX ix_platform_scheduler_schedules_due
    ON platform_scheduler_schedules(enabled,next_fire_at_epoch_ms,scope_kind,tenant_scope_id);

CREATE TABLE platform_scheduler_occurrences (
    scope_kind char(1) NOT NULL CHECK (scope_kind IN ('P','T')),
    tenant_id uuid NULL REFERENCES tenants(id) ON DELETE RESTRICT,
    tenant_scope_id uuid NOT NULL,
    occurrence_id uuid NOT NULL,
    job_id uuid NOT NULL,
    schedule_key text NOT NULL,
    schedule_version bigint NOT NULL CHECK (schedule_version > 0),
    definition_digest char(64) NOT NULL CHECK (definition_digest ~ '^[0-9a-f]{64}$'),
    scheduled_for_epoch_ms bigint NOT NULL CHECK (scheduled_for_epoch_ms >= 0),
    item_payload jsonb NOT NULL,
    status varchar(16) NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','claimed','retrying','published')),
    attempt_count integer NOT NULL DEFAULT 0 CHECK (attempt_count >= 0),
    available_at_epoch_ms bigint NOT NULL,
    claimed_by varchar(128) NULL,
    claim_token uuid NULL,
    fence_epoch bigint NOT NULL DEFAULT 0 CHECK (fence_epoch >= 0),
    lease_expires_at_epoch_ms bigint NULL,
    last_error text NULL,
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (scope_kind,tenant_scope_id,occurrence_id),
    UNIQUE (scope_kind,tenant_scope_id,schedule_key,schedule_version,scheduled_for_epoch_ms),
    UNIQUE (scope_kind,tenant_scope_id,job_id),
    CHECK (tenant_scope_id = COALESCE(tenant_id,'00000000-0000-0000-0000-000000000000'::uuid)
       AND ((scope_kind='P' AND tenant_id IS NULL) OR (scope_kind='T' AND tenant_id IS NOT NULL))),
    CHECK ((status='claimed' AND claimed_by IS NOT NULL AND claim_token IS NOT NULL AND lease_expires_at_epoch_ms IS NOT NULL)
        OR (status<>'claimed' AND claimed_by IS NULL AND claim_token IS NULL AND lease_expires_at_epoch_ms IS NULL))
);
CREATE INDEX ix_platform_scheduler_occurrences_claim
    ON platform_scheduler_occurrences(status,available_at_epoch_ms,lease_expires_at_epoch_ms,scheduled_for_epoch_ms);
CREATE INDEX ix_platform_scheduler_occurrences_schedule
    ON platform_scheduler_occurrences(scope_kind,tenant_scope_id,schedule_key,schedule_version,scheduled_for_epoch_ms);

ALTER TABLE platform_scheduler_schedules ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_scheduler_schedules ON platform_scheduler_schedules
    USING (tenant_id=kelson_current_tenant() OR current_user='kelson_platform')
    WITH CHECK (tenant_id=kelson_current_tenant() OR current_user='kelson_platform');
ALTER TABLE platform_scheduler_occurrences ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_scheduler_occurrences ON platform_scheduler_occurrences
    USING (tenant_id=kelson_current_tenant() OR current_user='kelson_platform')
    WITH CHECK (tenant_id=kelson_current_tenant() OR current_user='kelson_platform');
REVOKE ALL ON TABLE platform_scheduler_schedules,platform_scheduler_occurrences FROM kelson_platform,kelson_tenant;
GRANT SELECT,INSERT,UPDATE,DELETE ON TABLE platform_scheduler_schedules,platform_scheduler_occurrences TO kelson_platform;
GRANT SELECT,INSERT,UPDATE ON TABLE platform_scheduler_schedules,platform_scheduler_occurrences TO kelson_tenant;
