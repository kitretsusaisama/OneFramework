-- KF11 tenant-local execution idempotency. Claims and execution transactions
-- are served by the same authenticated tenant pool; receipts cannot be
-- completed through the control database or another tenant schema.
CREATE TABLE idempotency_keys (
    id                BINARY(16) NOT NULL,
    tenant_id         BINARY(16) NOT NULL,
    tenant_scope      BINARY(16) NOT NULL,
    operation         VARCHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    `key`             VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    payload_hash      CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
    result            JSON NULL,
    status            VARCHAR(16) CHARACTER SET ascii COLLATE ascii_bin NOT NULL DEFAULT 'reserved',
    claim_token       BINARY(16) NULL,
    lease_expires_at  DATETIME(6) NULL,
    created_at        DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT fk_tenant_idempotency_anchor FOREIGN KEY (tenant_id) REFERENCES tenants(id),
    CONSTRAINT ck_tenant_idempotency_scope CHECK (tenant_scope = tenant_id),
    CONSTRAINT ck_tenant_idempotency_state CHECK (
        (status = 'reserved' AND claim_token IS NOT NULL
          AND lease_expires_at IS NOT NULL AND result IS NULL)
        OR
        (status = 'completed' AND claim_token IS NULL
          AND lease_expires_at IS NULL AND result IS NOT NULL)
    ),
    PRIMARY KEY (tenant_scope, operation, `key`),
    KEY ix_tenant_idempotency_lease_expiry (status, lease_expires_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
