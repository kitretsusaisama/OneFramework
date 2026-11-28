-- MySQL will refuse MODIFY tenant_id NOT NULL while platform-scoped rows remain.
DROP INDEX ix_idempotency_reservation_expiry ON idempotency_keys;
ALTER TABLE idempotency_keys DROP CHECK ck_idempotency_platform_scope;
ALTER TABLE idempotency_keys DROP CHECK ck_idempotency_keys_state;
ALTER TABLE idempotency_keys DROP PRIMARY KEY;
DELETE FROM idempotency_keys WHERE status <> 'completed';
ALTER TABLE idempotency_keys DROP COLUMN lease_expires_at;
ALTER TABLE idempotency_keys DROP COLUMN claim_token;
ALTER TABLE idempotency_keys DROP COLUMN status;
ALTER TABLE idempotency_keys DROP COLUMN tenant_scope;
ALTER TABLE idempotency_keys MODIFY result JSON NOT NULL;
ALTER TABLE idempotency_keys MODIFY tenant_id BINARY(16) NOT NULL;
ALTER TABLE idempotency_keys ADD PRIMARY KEY (tenant_id, operation, `key`);
