-- MySQL 8 dialect twin of database/migrations/20261026000003_phi_and_consent_schema.sql.
-- uuid: BINARY(16) (the sqlx MySQL Uuid codec is binary)
--
-- The PHI lane's schema (MNC-020 the appointment/principal link, MNC-022 the
-- consent ledger, MNC-019 the column the sealed envelope needs), every
-- statement existence-guarded per MNC-017.
--
-- MNC-019 is why the two width changes are here at all. `patient` carries the
-- sealed envelope once the model binds a sealer: the EncryptedCast writes a
-- JSON envelope (key id, algorithm, nonce, ciphertext) and then base64s the
-- whole thing, so the stored text is roughly 1.8x the plaintext plus ~150
-- characters of fixed envelope. VARCHAR(191) therefore fits a name of about 20
-- characters and nothing else - the module's own `max:120` rule would fail
-- the insert with errno 1406. VARCHAR(1024) covers a 120-character name with
-- room, and the widening stays in the same 2-byte length-prefix class
-- (191*4 = 764 and 1024*4 = 4096 bytes), so InnoDB does it in place.
-- `patient_active` is the STORED generated copy the base migration created; it
-- is restated at the new width (MySQL will not widen a generated column
-- without its expression). PostgreSQL needs neither: `patient` is already
-- `text` there.
SET @ddl := IF((SELECT CHARACTER_MAXIMUM_LENGTH FROM information_schema.columns
                WHERE table_schema = DATABASE() AND table_name = 'appointments'
                  AND column_name = 'patient') < 1024,
               'ALTER TABLE appointments MODIFY COLUMN patient VARCHAR(1024) NOT NULL',
               'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IF((SELECT CHARACTER_MAXIMUM_LENGTH FROM information_schema.columns
                WHERE table_schema = DATABASE() AND table_name = 'appointments'
                  AND column_name = 'patient_active') < 1024,
               'ALTER TABLE appointments MODIFY COLUMN patient_active VARCHAR(1024) GENERATED ALWAYS AS (IF(deleted_at IS NULL AND status = ''booked'', patient, NULL)) STORED',
               'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

-- MNC-020: the link. NULL on every existing row on purpose - the platform
-- never guesses which principal owned a free-text name, so the backfill is a
-- named operator step (see the MNC-020 note in the register), and the read
-- path treats a NULL link as staff-visible rather than owner-visible.
SET @ddl := IF((SELECT COUNT(*) FROM information_schema.columns
                WHERE table_schema = DATABASE() AND table_name = 'appointments'
                  AND column_name = 'principal_id') = 0,
               'ALTER TABLE appointments ADD COLUMN principal_id BINARY(16) NULL',
               'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IF((SELECT COUNT(*) FROM information_schema.referential_constraints
                WHERE constraint_schema = DATABASE()
                  AND constraint_name = 'fk_appointments_principal') = 0,
               'ALTER TABLE appointments ADD CONSTRAINT fk_appointments_principal FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE',
               'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IF((SELECT COUNT(*) FROM information_schema.statistics
                WHERE table_schema = DATABASE() AND table_name = 'appointments'
                  AND index_name = 'ix_appointments_principal') = 0,
               'CREATE INDEX ix_appointments_principal ON appointments (tenant_id, principal_id)',
               'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

-- MNC-022: the consent ledger (GDPR Art.7 - the capture, not just the flag).
-- Append-only: a revocation is a new row with granted = 0, never an UPDATE of
-- the grant, so the ledger still answers "what did this patient agree to, on
-- what evidence, at that instant". `purpose` is VARCHAR(64) rather than TEXT
-- because the lookup index has to carry it (pg keeps text, which is
-- indexable); the MySQL side has no partial index, so the live-row predicate
-- `deleted_at IS NULL` stays in the query rather than the index.
-- No RLS here (docs/05 divergence): tenant isolation on MySQL is enforced by
-- the tenant-guarded query builders.
CREATE TABLE IF NOT EXISTS consent_records (
    id            BINARY(16) PRIMARY KEY,
    tenant_id     BINARY(16) NOT NULL,
    principal_id  BINARY(16) NOT NULL,
    purpose       VARCHAR(64) NOT NULL,
    granted       TINYINT(1) NOT NULL DEFAULT 1,
    evidence      TEXT,
    captured_at   DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    version       bigint NOT NULL DEFAULT 1,
    created_at    DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at    DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    deleted_at    DATETIME(6),
    FOREIGN KEY (tenant_id) REFERENCES tenants(id),
    FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE
) DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

SET @ddl := IF((SELECT COUNT(*) FROM information_schema.statistics
                WHERE table_schema = DATABASE() AND table_name = 'consent_records'
                  AND index_name = 'ix_consent_records_lookup') = 0,
               'CREATE INDEX ix_consent_records_lookup ON consent_records (tenant_id, principal_id, purpose, captured_at DESC)',
               'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;
