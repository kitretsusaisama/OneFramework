-- Tenant-only execution schema baseline. This is intentionally NOT the
-- workspace/control-plane MySQL migration set. A tenant database contains
-- one local tenant anchor and only data-plane execution tables.

CREATE TABLE tenants (
    id          BINARY(16) PRIMARY KEY,
    slug        VARCHAR(128) NOT NULL UNIQUE,
    name        TEXT NOT NULL,
    status      TEXT NOT NULL DEFAULT ('active'),
    plan        TEXT NOT NULL DEFAULT ('standard'),
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE delta_streams (
    stream_key VARCHAR(191) CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci NOT NULL PRIMARY KEY,
    next_seq   BIGINT NOT NULL DEFAULT 0
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE delta_stones (
    id                  BINARY(16) PRIMARY KEY,
    stream_key          VARCHAR(191) NOT NULL,
    sequence            BIGINT NOT NULL,
    resource_type       VARCHAR(64) NOT NULL,
    resource_id         BINARY(16),
    resource_version    BIGINT NOT NULL,
    execution_id        BINARY(16) NOT NULL,
    principal_id        BINARY(16),
    tenant_id           BINARY(16) NOT NULL,
    scope_snapshot      JSON NOT NULL DEFAULT ('[]'),
    ownership_snapshot  JSON NOT NULL DEFAULT ('[]'),
    `before`            JSON,
    command             TEXT NOT NULL,
    `after`             JSON NOT NULL,
    causation_id        BINARY(16),
    correlation_id      BINARY(16),
    at                  DATETIME(6) NOT NULL,
    UNIQUE KEY uq_delta_stone_stream_sequence (stream_key, sequence),
    CONSTRAINT fk_tenant_delta_stream FOREIGN KEY (stream_key) REFERENCES delta_streams(stream_key),
    CONSTRAINT fk_tenant_delta_anchor FOREIGN KEY (tenant_id) REFERENCES tenants(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE INDEX ix_tenant_delta_stones_resource ON delta_stones (resource_type, resource_id, sequence);
CREATE INDEX ix_tenant_delta_stones_at ON delta_stones (tenant_id, at);

CREATE TABLE audit_records (
    id            BINARY(16) PRIMARY KEY,
    execution_id  BINARY(16) NOT NULL,
    tenant_id     BINARY(16) NOT NULL,
    principal_id  BINARY(16),
    action        TEXT NOT NULL,
    resource      TEXT NOT NULL,
    authority     TEXT NOT NULL,
    outcome       TEXT NOT NULL,
    detail        JSON NOT NULL DEFAULT ('{}'),
    at            DATETIME(6) NOT NULL,
    chain_id      BINARY(16),
    prev_hash     BLOB,
    chain_hash    BLOB,
    CONSTRAINT fk_tenant_audit_anchor FOREIGN KEY (tenant_id) REFERENCES tenants(id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE INDEX ix_tenant_audit_at ON audit_records (tenant_id, at);
CREATE INDEX ix_tenant_audit_chain ON audit_records (tenant_id, chain_id, at);

CREATE TABLE platform_outbox (
    id                         BINARY(16) NOT NULL PRIMARY KEY,
    tenant_id                  BINARY(16) NOT NULL,
    tenant_scope_id             BINARY(16) NOT NULL,
    idempotency_key             VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    event_type                  VARCHAR(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    topic                       VARCHAR(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    aggregate_type              VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NULL,
    aggregate_id                VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NULL,
    aggregate_version           BIGINT NULL,
    event_sequence               BIGINT NULL,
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
    CONSTRAINT fk_tenant_outbox_anchor FOREIGN KEY (tenant_id) REFERENCES tenants(id),
    CONSTRAINT ck_tenant_outbox_scope CHECK (tenant_scope_id = tenant_id),
    CONSTRAINT ck_tenant_outbox_status CHECK (delivery_status IN ('pending', 'leased', 'published', 'retrying', 'dead_letter', 'indeterminate')),
    CONSTRAINT ck_tenant_outbox_attempt_count CHECK (attempt_count >= 0),
    CONSTRAINT ck_tenant_outbox_aggregate_identity CHECK (
        (aggregate_type IS NULL AND aggregate_id IS NULL AND aggregate_version IS NULL AND event_sequence IS NULL)
        OR
        (aggregate_type IS NOT NULL AND CHAR_LENGTH(TRIM(aggregate_type)) > 0
         AND aggregate_id IS NOT NULL AND CHAR_LENGTH(TRIM(aggregate_id)) > 0
         AND aggregate_version IS NOT NULL AND aggregate_version >= 0
         AND event_sequence IS NOT NULL AND event_sequence >= 0)
    ),
    CONSTRAINT ck_tenant_outbox_lease_shape CHECK (
        (delivery_status IN ('leased', 'indeterminate')
         AND lease_owner IS NOT NULL AND CHAR_LENGTH(TRIM(lease_owner)) > 0
         AND lease_token IS NOT NULL AND lease_expires_at_epoch_ms IS NOT NULL)
        OR
        (delivery_status NOT IN ('leased', 'indeterminate')
         AND lease_owner IS NULL AND lease_token IS NULL AND lease_expires_at_epoch_ms IS NULL)
    ),
    CONSTRAINT ck_tenant_outbox_published_at CHECK (
        (delivery_status = 'published' AND published_at_epoch_ms IS NOT NULL)
        OR (delivery_status <> 'published' AND published_at_epoch_ms IS NULL)
    ),
    UNIQUE KEY uq_tenant_outbox_idempotency (tenant_scope_id, idempotency_key),
    UNIQUE KEY uq_tenant_outbox_stream_sequence (tenant_scope_id, aggregate_type, aggregate_id, event_sequence),
    KEY ix_tenant_outbox_due (delivery_status, available_at_epoch_ms, created_at_epoch_ms, id),
    KEY ix_tenant_outbox_expired_lease (delivery_status, lease_expires_at_epoch_ms, created_at_epoch_ms, id),
    KEY ix_tenant_outbox_stream_head (tenant_scope_id, aggregate_type, aggregate_id, event_sequence, delivery_status),
    KEY ix_tenant_outbox_tenant_created (tenant_id, created_at_epoch_ms, id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
