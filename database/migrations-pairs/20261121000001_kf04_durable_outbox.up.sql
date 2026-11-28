-- KF-04 CONT-03: a separate durable contract for platform_services::events::OutboxStorage.
-- The legacy `outbox` table and keel_event::OutboxStore remain unchanged.
CREATE TABLE platform_outbox (
    id                         uuid PRIMARY KEY,
    tenant_id                  uuid NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id            uuid NOT NULL,
    idempotency_key            text NOT NULL,
    event_type                 varchar(255) NOT NULL,
    aggregate_type              varchar(128) NULL,
    aggregate_id                varchar(128) NULL,
    aggregate_version           bigint NULL,
    event_sequence              bigint NULL,
    payload                     jsonb NOT NULL,
    delivery_status             text NOT NULL DEFAULT 'pending',
    attempt_count               bigint NOT NULL DEFAULT 0,
    lease_owner                 varchar(255) NULL,
    lease_token                 uuid NULL,
    lease_expires_at_epoch_ms   bigint NULL,
    published_at_epoch_ms       bigint NULL,
    available_at_epoch_ms       bigint NOT NULL,
    created_at_epoch_ms         bigint NOT NULL,
    indeterminate_reason        text NULL,
    CONSTRAINT ck_platform_outbox_tenant_scope
        CHECK (tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)),
    CONSTRAINT ck_platform_outbox_status
        CHECK (delivery_status IN ('pending', 'leased', 'published', 'retrying', 'dead_letter', 'indeterminate')),
    CONSTRAINT ck_platform_outbox_attempt_count CHECK (attempt_count >= 0),
    CONSTRAINT ck_platform_outbox_aggregate_identity CHECK (
        (aggregate_type IS NULL AND aggregate_id IS NULL AND aggregate_version IS NULL AND event_sequence IS NULL)
        OR
        (aggregate_type IS NOT NULL AND length(btrim(aggregate_type)) > 0
         AND aggregate_id IS NOT NULL AND length(btrim(aggregate_id)) > 0
         AND aggregate_version IS NOT NULL AND aggregate_version >= 0
         AND event_sequence IS NOT NULL AND event_sequence >= 0)
    ),
    CONSTRAINT ck_platform_outbox_lease_shape CHECK (
        (delivery_status IN ('leased', 'indeterminate')
         AND lease_owner IS NOT NULL AND length(btrim(lease_owner)) > 0
         AND lease_token IS NOT NULL AND lease_expires_at_epoch_ms IS NOT NULL)
        OR
        (delivery_status NOT IN ('leased', 'indeterminate')
         AND lease_owner IS NULL AND lease_token IS NULL AND lease_expires_at_epoch_ms IS NULL)
    ),
    CONSTRAINT ck_platform_outbox_published_at CHECK (
        (delivery_status = 'published' AND published_at_epoch_ms IS NOT NULL)
        OR (delivery_status <> 'published' AND published_at_epoch_ms IS NULL)
    ),
    CONSTRAINT uq_platform_outbox_stream_sequence
        UNIQUE (tenant_scope_id, aggregate_type, aggregate_id, event_sequence)
);

CREATE UNIQUE INDEX uq_platform_outbox_idempotency
    ON platform_outbox (tenant_scope_id, idempotency_key);
CREATE INDEX ix_platform_outbox_due
    ON platform_outbox (delivery_status, available_at_epoch_ms, created_at_epoch_ms, id);
CREATE INDEX ix_platform_outbox_expired_lease
    ON platform_outbox (delivery_status, lease_expires_at_epoch_ms, created_at_epoch_ms, id);
CREATE INDEX ix_platform_outbox_stream_head
    ON platform_outbox (tenant_scope_id, aggregate_type, aggregate_id, event_sequence, delivery_status);
CREATE INDEX ix_platform_outbox_tenant_created
    ON platform_outbox (tenant_id, created_at_epoch_ms, id);

-- Durable relay/reconciliation must use the platform role for cross-tenant work.
-- Tenant-role access remains strictly tenant anchored, including when the GUC is unset.
ALTER TABLE platform_outbox ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_outbox ON platform_outbox
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform')
    WITH CHECK (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');
