-- KF13.02: durable per-consumer ordered aggregate cursor.
-- Cursor advancement is committed in the same transaction as the inbox row,
-- domain mutation and any outbox append. The first accepted sequence is 1.
CREATE TABLE platform_inbox_aggregate_cursors (
    tenant_id UUID NULL REFERENCES tenants(id) ON DELETE CASCADE,
    tenant_scope_id UUID NOT NULL,
    consumer_id VARCHAR(255) NOT NULL,
    aggregate_type VARCHAR(128) NOT NULL,
    aggregate_id VARCHAR(128) NOT NULL,
    last_sequence BIGINT NOT NULL DEFAULT 0,
    updated_at_epoch_ms BIGINT NOT NULL,
    CONSTRAINT ck_platform_inbox_cursor_scope
        CHECK (tenant_scope_id = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)),
    CONSTRAINT ck_platform_inbox_cursor_identity
        CHECK (length(btrim(consumer_id)) > 0 AND length(btrim(aggregate_type)) > 0
               AND length(btrim(aggregate_id)) > 0),
    CONSTRAINT ck_platform_inbox_cursor_sequence CHECK (last_sequence >= 0),
    PRIMARY KEY (tenant_scope_id, consumer_id, aggregate_type, aggregate_id)
);
CREATE INDEX ix_platform_inbox_cursor_updated
    ON platform_inbox_aggregate_cursors (tenant_scope_id, updated_at_epoch_ms);
ALTER TABLE platform_inbox_aggregate_cursors ENABLE ROW LEVEL SECURITY;
CREATE POLICY tenant_isolation_platform_inbox_aggregate_cursors
    ON platform_inbox_aggregate_cursors
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform')
    WITH CHECK (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');
REVOKE ALL ON TABLE platform_inbox_aggregate_cursors FROM kelson_platform, kelson_tenant;
GRANT SELECT, INSERT, UPDATE ON TABLE platform_inbox_aggregate_cursors TO kelson_platform, kelson_tenant;
