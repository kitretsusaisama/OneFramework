-- KF-04 CONT-05: tenant-scoped durable consumer inbox.
-- The processing marker and domain/outbox effects are committed by one transaction.
CREATE TABLE platform_inbox (
    tenant_id UUID NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id UUID NOT NULL,
    consumer_id VARCHAR(255) NOT NULL,
    event_id UUID NOT NULL,
    schema_id VARCHAR(255) NOT NULL,
    payload_digest BYTEA NOT NULL,
    status TEXT NOT NULL DEFAULT 'processing',
    response_payload JSONB NULL,
    created_at_epoch_ms BIGINT NOT NULL,
    processed_at_epoch_ms BIGINT NULL,
    CONSTRAINT ck_platform_inbox_tenant_scope
        CHECK (tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)),
    CONSTRAINT ck_platform_inbox_digest CHECK (octet_length(payload_digest) = 32),
    CONSTRAINT ck_platform_inbox_status CHECK (status IN ('processing', 'processed')),
    CONSTRAINT ck_platform_inbox_processed_at CHECK (
        (status = 'processed' AND processed_at_epoch_ms IS NOT NULL)
        OR (status = 'processing' AND processed_at_epoch_ms IS NULL)
    ),
    PRIMARY KEY (tenant_scope_id, consumer_id, event_id)
);
CREATE INDEX ix_platform_inbox_tenant_processed
    ON platform_inbox (tenant_scope_id, processed_at_epoch_ms, event_id);
ALTER TABLE platform_inbox ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_inbox ON platform_inbox
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform')
    WITH CHECK (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');
