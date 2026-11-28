-- KF-04 CONT-05: tenant-scoped durable consumer inbox (InnoDB).
-- The processing marker and domain/outbox effects must share one transaction.
CREATE TABLE platform_inbox (
    id BINARY(16) NOT NULL,
    tenant_id BINARY(16) NULL,
    tenant_scope_id BINARY(16) NOT NULL,
    consumer_id VARCHAR(255) NOT NULL,
    event_id BINARY(16) NOT NULL,
    schema_id VARCHAR(255) NOT NULL,
    payload_digest BINARY(32) NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'processing',
    response_payload JSON NULL,
    created_at_epoch_ms BIGINT NOT NULL,
    processed_at_epoch_ms BIGINT NULL,
    CONSTRAINT ck_platform_inbox_tenant_scope CHECK (
        tenant_scope_id = COALESCE(tenant_id, UNHEX('00000000000000000000000000000000'))
    ),
    CONSTRAINT ck_platform_inbox_status CHECK (status IN ('processing', 'processed')),
    CONSTRAINT ck_platform_inbox_processed_at CHECK (
        (status = 'processed' AND processed_at_epoch_ms IS NOT NULL)
        OR (status = 'processing' AND processed_at_epoch_ms IS NULL)
    ),
    PRIMARY KEY (id),
    UNIQUE KEY uq_platform_inbox_event (tenant_scope_id, consumer_id, event_id),
    KEY ix_platform_inbox_tenant_processed (tenant_scope_id, processed_at_epoch_ms, event_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- MySQL lacks RLS. Inbox adapters require explicit OutboxAccessScope and every
-- event key includes tenant_scope_id; use separate tenant DB credentials in production.
