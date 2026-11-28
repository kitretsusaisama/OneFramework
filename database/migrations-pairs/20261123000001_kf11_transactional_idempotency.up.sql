-- KF11: durable reservation/fencing for execution idempotency.
-- UUID nil is the platform-plane namespace; real tenant ids are UUIDv7.
ALTER TABLE idempotency_keys DROP CONSTRAINT IF EXISTS idempotency_keys_pkey;
ALTER TABLE idempotency_keys ALTER COLUMN tenant_id DROP NOT NULL;
ALTER TABLE idempotency_keys ADD COLUMN tenant_scope uuid;
UPDATE idempotency_keys
   SET tenant_scope = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid);
ALTER TABLE idempotency_keys ALTER COLUMN tenant_scope SET NOT NULL;
ALTER TABLE idempotency_keys ADD CONSTRAINT idempotency_keys_pkey PRIMARY KEY (tenant_scope, operation, key);

ALTER TABLE idempotency_keys ALTER COLUMN result DROP NOT NULL;
ALTER TABLE idempotency_keys
    ADD COLUMN status text NOT NULL DEFAULT 'completed',
    ADD COLUMN claim_token uuid NULL,
    ADD COLUMN lease_expires_at timestamptz NULL;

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
        tenant_scope = COALESCE(tenant_id, '00000000-0000-0000-0000-000000000000'::uuid)
    );

CREATE INDEX ix_idempotency_reservation_expiry
    ON idempotency_keys (status, lease_expires_at)
    WHERE status = 'reserved';
