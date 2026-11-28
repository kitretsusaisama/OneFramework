-- MySQL 8 dialect twin of database/migrations/20261026000005_fk_actions_explicit.sql.
-- MNC-015 (S2 defect): every foreign key states what a hard delete MAY do,
-- with the MNC-017 guarded-DDL posture on every statement.
--
-- 20261026000002 named the eight principal-side edges (ON DELETE CASCADE, so
-- an Art.17 erasure can delete the principal row at all); this file states
-- the REST. The policy matches the PostgreSQL twin exactly:
--
-- * -> principals          CASCADE   the erasure deletes the principal
-- * -> memberships,
--   -> scope_nodes         CASCADE   deleted BY the cascades above; a grant
--                                    row at NO ACTION would wedge them
-- * tenant_id on outbox    CASCADE   operational rows die with their tenant
-- * tenant_id elsewhere    RESTRICT  clinical, consent, identity and evidence
--                                    rows survive a tenant delete; the
--                                    erasure runbook removes them in
--                                    dependency order
-- * delta_stones.stream_key RESTRICT the stream registry is evidence too
--
-- The notification's PRINCIPAL reference stays CASCADE (the 20261026000002
-- ruling, kept): an Art.17 erasure must remove the row itself, because a
-- notification's payload can name the subject.
--
-- MySQL has no DROP FOREIGN KEY IF EXISTS and DDL auto-commits, so each edge
-- is rewritten only while its delete_rule is not already the policy's action
-- and its name is not already one this family owns (`fk_` prefix): the
-- constraint's REAL name (MySQL names an unnamed FOREIGN KEY `<table>_ibfk_<n>`)
-- is read from information_schema instead of guessed, the same shape
-- 20261026000002 established. A re-run therefore prepares `SELECT 1` and
-- changes nothing. Fail-closed: an orphan child row makes the ADD answer
-- errno 1452 -- the platform never relaxes a constraint over a row that
-- violates it; the operator resolves the orphan and re-runs.

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_memberships_tenant FOREIGN KEY (tenant_id) REFERENCES `tenants`(id) ON DELETE RESTRICT')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'memberships'
        AND kcu.column_name = 'tenant_id' AND rc.delete_rule <> 'RESTRICT'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_scope_nodes_tenant FOREIGN KEY (tenant_id) REFERENCES `tenants`(id) ON DELETE RESTRICT')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'scope_nodes'
        AND kcu.column_name = 'tenant_id' AND rc.delete_rule <> 'RESTRICT'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_scope_grants_tenant FOREIGN KEY (tenant_id) REFERENCES `tenants`(id) ON DELETE RESTRICT')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'scope_grants'
        AND kcu.column_name = 'tenant_id' AND rc.delete_rule <> 'RESTRICT'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_scope_grants_membership FOREIGN KEY (membership_id) REFERENCES `memberships`(id) ON DELETE CASCADE')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'scope_grants'
        AND kcu.column_name = 'membership_id' AND rc.delete_rule <> 'CASCADE'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_scope_grants_node FOREIGN KEY (node_id) REFERENCES `scope_nodes`(id) ON DELETE CASCADE')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'scope_grants'
        AND kcu.column_name = 'node_id' AND rc.delete_rule <> 'CASCADE'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_capability_grants_tenant FOREIGN KEY (tenant_id) REFERENCES `tenants`(id) ON DELETE RESTRICT')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'capability_grants'
        AND kcu.column_name = 'tenant_id' AND rc.delete_rule <> 'RESTRICT'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_capability_grants_membership FOREIGN KEY (membership_id) REFERENCES `memberships`(id) ON DELETE CASCADE')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'capability_grants'
        AND kcu.column_name = 'membership_id' AND rc.delete_rule <> 'CASCADE'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_delta_stones_stream FOREIGN KEY (stream_key) REFERENCES `delta_streams`(stream_key) ON DELETE RESTRICT')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'delta_stones'
        AND kcu.column_name = 'stream_key' AND rc.delete_rule <> 'RESTRICT'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_delta_stones_tenant FOREIGN KEY (tenant_id) REFERENCES `tenants`(id) ON DELETE RESTRICT')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'delta_stones'
        AND kcu.column_name = 'tenant_id' AND rc.delete_rule <> 'RESTRICT'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_audit_records_tenant FOREIGN KEY (tenant_id) REFERENCES `tenants`(id) ON DELETE RESTRICT')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'audit_records'
        AND kcu.column_name = 'tenant_id' AND rc.delete_rule <> 'RESTRICT'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_outbox_tenant FOREIGN KEY (tenant_id) REFERENCES `tenants`(id) ON DELETE CASCADE')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'outbox'
        AND kcu.column_name = 'tenant_id' AND rc.delete_rule <> 'CASCADE'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_elevation_leases_target_tenant FOREIGN KEY (target_tenant) REFERENCES `tenants`(id) ON DELETE RESTRICT')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'elevation_leases'
        AND kcu.column_name = 'target_tenant' AND rc.delete_rule <> 'RESTRICT'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_appointments_tenant FOREIGN KEY (tenant_id) REFERENCES `tenants`(id) ON DELETE RESTRICT')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'appointments'
        AND kcu.column_name = 'tenant_id' AND rc.delete_rule <> 'RESTRICT'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_notifications_tenant FOREIGN KEY (tenant_id) REFERENCES `tenants`(id) ON DELETE RESTRICT')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'notifications'
        AND kcu.column_name = 'tenant_id' AND rc.delete_rule <> 'RESTRICT'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_consent_records_tenant FOREIGN KEY (tenant_id) REFERENCES `tenants`(id) ON DELETE RESTRICT')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'consent_records'
        AND kcu.column_name = 'tenant_id' AND rc.delete_rule <> 'RESTRICT'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE `', kcu.table_name, '` DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_appointments_daily_tenant FOREIGN KEY (tenant_id) REFERENCES `tenants`(id) ON DELETE RESTRICT')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'appointments_daily'
        AND kcu.column_name = 'tenant_id' AND rc.delete_rule <> 'RESTRICT'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;
