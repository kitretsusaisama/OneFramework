-- MySQL 8.0.16+: KF-04 CONT-03 durable OutboxStorage contract.
-- This is deliberately separate from legacy `outbox` / eghil_event::OutboxStore.
CREATE TABLE platform_outbox (
    id                         BINARY(16) NOT NULL PRIMARY KEY,
    tenant_id                  BINARY(16) NULL,
    tenant_scope_id            BINARY(16) NOT NULL,
    idempotency_key            VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    event_type                 VARCHAR(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    aggregate_type              VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NULL,
    aggregate_id                VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NULL,
    aggregate_version           BIGINT NULL,
    event_sequence              BIGINT NULL,
    payload                     JSON NOT NULL,
    delivery_status             VARCHAR(16) NOT NULL DEFAULT 'pending',
    attempt_count               BIGINT NOT NULL DEFAULT 0,
    lease_owner                 VARCHAR(255) NULL,
    lease_token                 BINARY(16) NULL,
    lease_expires_at_epoch_ms   BIGINT NULL,
    published_at_epoch_ms       BIGINT NULL,
    available_at_epoch_ms       BIGINT NOT NULL,
    created_at_epoch_ms         BIGINT NOT NULL,
    indeterminate_reason        TEXT CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NULL,
    CONSTRAINT fk_platform_outbox_tenant
        FOREIGN KEY (tenant_id) REFERENCES tenants(id) ON DELETE CASCADE,
    CONSTRAINT ck_platform_outbox_tenant_scope
        CHECK (tenant_scope_id = IFNULL(tenant_id, UNHEX(REPEAT('00', 16)))),
    CONSTRAINT ck_platform_outbox_status
        CHECK (delivery_status IN ('pending', 'leased', 'published', 'retrying', 'dead_letter', 'indeterminate')),
    CONSTRAINT ck_platform_outbox_attempt_count CHECK (attempt_count >= 0),
    CONSTRAINT ck_platform_outbox_aggregate_identity CHECK (
        (aggregate_type IS NULL AND aggregate_id IS NULL AND aggregate_version IS NULL AND event_sequence IS NULL)
        OR
        (aggregate_type IS NOT NULL AND CHAR_LENGTH(TRIM(aggregate_type)) > 0
         AND aggregate_id IS NOT NULL AND CHAR_LENGTH(TRIM(aggregate_id)) > 0
         AND aggregate_version IS NOT NULL AND aggregate_version >= 0
         AND event_sequence IS NOT NULL AND event_sequence >= 0)
    ),
    CONSTRAINT ck_platform_outbox_lease_shape CHECK (
        (delivery_status IN ('leased', 'indeterminate')
         AND lease_owner IS NOT NULL AND CHAR_LENGTH(TRIM(lease_owner)) > 0
         AND lease_token IS NOT NULL AND lease_expires_at_epoch_ms IS NOT NULL)
        OR
        (delivery_status NOT IN ('leased', 'indeterminate')
         AND lease_owner IS NULL AND lease_token IS NULL AND lease_expires_at_epoch_ms IS NULL)
    ),
    CONSTRAINT ck_platform_outbox_published_at CHECK (
        (delivery_status = 'published' AND published_at_epoch_ms IS NOT NULL)
        OR (delivery_status <> 'published' AND published_at_epoch_ms IS NULL)
    ),
    UNIQUE KEY uq_platform_outbox_idempotency (tenant_scope_id, idempotency_key),
    UNIQUE KEY uq_platform_outbox_stream_sequence
        (tenant_scope_id, aggregate_type, aggregate_id, event_sequence),
    KEY ix_platform_outbox_due (delivery_status, available_at_epoch_ms, created_at_epoch_ms, id),
    KEY ix_platform_outbox_expired_lease (delivery_status, lease_expires_at_epoch_ms, created_at_epoch_ms, id),
    KEY ix_platform_outbox_stream_head
        (tenant_scope_id, aggregate_type, aggregate_id, event_sequence, delivery_status),
    KEY ix_platform_outbox_tenant_created (tenant_id, created_at_epoch_ms, id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- MySQL has no native table RLS. The durable adapter constructor therefore requires
-- OutboxAccessScope::Platform or OutboxAccessScope::Tenant and adds the corresponding
-- tenant predicate to every operation. Runtime DB credentials should remain scoped
-- per service role; do not expose the pool outside that adapter boundary.
