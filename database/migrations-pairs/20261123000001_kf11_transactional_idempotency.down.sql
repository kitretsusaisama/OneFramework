-- Refuse rollback while platform-scoped receipts exist: the legacy primary
-- key cannot represent NULL tenant_id. Operators must export/expire them first.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM idempotency_keys WHERE tenant_id IS NULL) THEN
        RAISE EXCEPTION 'cannot rollback KF11 idempotency schema while platform-scoped keys exist';
    END IF;
END $$;

DROP INDEX IF EXISTS ix_idempotency_reservation_expiry;
ALTER TABLE idempotency_keys DROP CONSTRAINT IF EXISTS ck_idempotency_platform_scope;
ALTER TABLE idempotency_keys DROP CONSTRAINT IF EXISTS ck_idempotency_keys_state;
ALTER TABLE idempotency_keys DROP CONSTRAINT IF EXISTS idempotency_keys_pkey;
DELETE FROM idempotency_keys WHERE status <> 'completed';
ALTER TABLE idempotency_keys DROP COLUMN IF EXISTS lease_expires_at;
ALTER TABLE idempotency_keys DROP COLUMN IF EXISTS claim_token;
ALTER TABLE idempotency_keys DROP COLUMN IF EXISTS status;
ALTER TABLE idempotency_keys DROP COLUMN IF EXISTS tenant_scope;
ALTER TABLE idempotency_keys ALTER COLUMN result SET NOT NULL;
ALTER TABLE idempotency_keys ALTER COLUMN tenant_id SET NOT NULL;
ALTER TABLE idempotency_keys ADD PRIMARY KEY (tenant_id, operation, key);
