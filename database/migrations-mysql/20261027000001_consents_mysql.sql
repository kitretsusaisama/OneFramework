-- MySQL 8 dialect twin of database/migrations/20261027000001_consents.sql.
-- uuid: BINARY(16) (the sqlx MySQL Uuid codec is binary)
--
-- MNC-022: the consent ledger, the table the dispatch hub consults (through
-- `ConsentPort`) before every routing-channel dispatch to a principal. Same
-- shape and same semantics as the pg twin: one row per (tenant, principal,
-- subject, kind), revocation stamps `revoked_at` and keeps the row, grants
-- are UPSERTs against the unique key, and the delete actions follow the same
-- MNC-015 posture as the pg twin: the principal edge CASCADEs, so an Art.17
-- erasure (MNC-023) takes the subject's consent rows with it, while the
-- tenant edge RESTRICTs like every other tenant-scoped table.
--
-- No RLS here (docs/05 divergence): tenant isolation on MySQL is the
-- tenant-guarded query builders plus the store's own tenant binds.
--
-- MNC-017 posture: `CREATE TABLE IF NOT EXISTS` is natively re-applicable;
-- the supporting index is existence-guarded through PREPARE because MySQL 8
-- has no `CREATE INDEX IF NOT EXISTS` and DDL auto-commits.
CREATE TABLE IF NOT EXISTS consents (
    id           BINARY(16) PRIMARY KEY,
    tenant_id    BINARY(16) NOT NULL,
    principal_id BINARY(16) NOT NULL,
    subject      VARCHAR(191) NOT NULL,
    kind         VARCHAR(16) NOT NULL,
    granted_at   DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    revoked_at   DATETIME(6),
    CONSTRAINT fk_consents_tenant FOREIGN KEY (tenant_id)
        REFERENCES tenants(id) ON DELETE RESTRICT,
    CONSTRAINT fk_consents_principal FOREIGN KEY (principal_id)
        REFERENCES principals(id) ON DELETE CASCADE,
    UNIQUE KEY ux_consents_subject (tenant_id, principal_id, subject, kind)
) DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

SET @ddl := IF((SELECT COUNT(*) FROM information_schema.statistics
                WHERE table_schema = DATABASE() AND table_name = 'consents'
                  AND index_name = 'ix_consents_principal') = 0,
               'CREATE INDEX ix_consents_principal ON consents (tenant_id, principal_id)',
               'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;
