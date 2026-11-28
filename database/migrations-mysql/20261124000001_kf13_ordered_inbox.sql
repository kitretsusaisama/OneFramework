-- KF13.02: per-consumer aggregate ordering cursor, locked with FOR UPDATE.
-- MySQL has no RLS; adapters enforce tenant_scope_id on every statement.
CREATE TABLE platform_inbox_aggregate_cursors (
    tenant_id BINARY(16) NULL,
    tenant_scope_id BINARY(16) NOT NULL,
    consumer_id VARCHAR(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    aggregate_type VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    aggregate_id VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    last_sequence BIGINT UNSIGNED NOT NULL DEFAULT 0,
    updated_at_epoch_ms BIGINT NOT NULL,
    PRIMARY KEY (tenant_scope_id, consumer_id, aggregate_type, aggregate_id),
    KEY ix_platform_inbox_cursor_updated (tenant_scope_id, updated_at_epoch_ms),
    CONSTRAINT fk_platform_inbox_cursor_tenant
        FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE CASCADE,
    CONSTRAINT ck_platform_inbox_cursor_scope CHECK (
        tenant_scope_id = COALESCE(tenant_id, UNHEX(REPEAT('00',16)))
    ),
    CONSTRAINT ck_platform_inbox_cursor_identity CHECK (
        CHAR_LENGTH(TRIM(consumer_id)) > 0 AND CHAR_LENGTH(TRIM(aggregate_type)) > 0
        AND CHAR_LENGTH(TRIM(aggregate_id)) > 0
    )
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
