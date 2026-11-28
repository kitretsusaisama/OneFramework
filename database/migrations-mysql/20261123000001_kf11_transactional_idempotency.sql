-- KF11 MySQL 8 mirror. UUID nil is reserved for platform-scoped keys.
ALTER TABLE idempotency_keys DROP PRIMARY KEY;
ALTER TABLE idempotency_keys MODIFY tenant_id BINARY(16) NULL;
ALTER TABLE idempotency_keys ADD COLUMN tenant_scope BINARY(16) NULL;
UPDATE idempotency_keys
   SET tenant_scope = COALESCE(tenant_id, UNHEX('00000000000000000000000000000000'));
ALTER TABLE idempotency_keys MODIFY tenant_scope BINARY(16) NOT NULL;
ALTER TABLE idempotency_keys ADD PRIMARY KEY (tenant_scope, operation, `key`);
ALTER TABLE idempotency_keys MODIFY result JSON NULL;
ALTER TABLE idempotency_keys
    ADD COLUMN status VARCHAR(16) NOT NULL DEFAULT 'completed',
    ADD COLUMN claim_token BINARY(16) NULL,
    ADD COLUMN lease_expires_at DATETIME(6) NULL;

ALTER TABLE idempotency_keys
    ADD CONSTRAINT ck_idempotency_keys_state CHECK (
        (status = 'reserved' AND claim_token IS NOT NULL
          AND lease_expires_at IS NOT NULL AND result IS NULL)
        OR
        (status = 'completed' AND claim_token IS NULL
          AND lease_expires_at IS NULL AND result IS NOT NULL)
    );
ALTER TABLE idempotency_keys
    ADD CONSTRAINT ck_idempotency_platform_scope CHECK (
        tenant_scope = COALESCE(tenant_id, UNHEX('00000000000000000000000000000000'))
    );

CREATE INDEX ix_idempotency_reservation_expiry
    ON idempotency_keys (status, lease_expires_at);
