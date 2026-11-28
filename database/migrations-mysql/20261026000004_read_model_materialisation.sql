-- MySQL 8 dialect twin of database/migrations/20261026000004_read_model_materialisation.sql.
-- uuid: BINARY(16) (the sqlx MySQL Uuid codec is binary)
--
-- MNC-012: the durable surface the materialised read model writes to, inside
-- the refresh transaction. Same whitelist as the pg twin — no `patient` column,
-- because a materialised copy of a PHI column is a second PHI store the sealed
-- envelope does not reach (the read-model plane reads raw columns).
--
-- No RLS here (docs/05 divergence): tenant isolation on MySQL is enforced by
-- the tenant-guarded query builders, and the store binds the tenant into every
-- statement it issues.
--
-- MNC-017 posture: `CREATE TABLE IF NOT EXISTS` is natively re-applicable; the
-- index is existence-guarded through PREPARE because MySQL 8 has no
-- `CREATE INDEX IF NOT EXISTS`.
CREATE TABLE IF NOT EXISTS appointments_daily (
    id            BINARY(16) PRIMARY KEY,
    tenant_id     BINARY(16) NOT NULL,
    slot          VARCHAR(64) NOT NULL,
    status        VARCHAR(64) NOT NULL,
    created_at    DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    FOREIGN KEY (tenant_id) REFERENCES tenants(id)
) DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

SET @ddl := IF((SELECT COUNT(*) FROM information_schema.statistics
                WHERE table_schema = DATABASE() AND table_name = 'appointments_daily'
                  AND index_name = 'ix_appointments_daily_tenant') = 0,
               'CREATE INDEX ix_appointments_daily_tenant ON appointments_daily (tenant_id, created_at)',
               'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;
