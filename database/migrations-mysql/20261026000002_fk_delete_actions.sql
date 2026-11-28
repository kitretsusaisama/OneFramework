-- MySQL 8 dialect twin of database/migrations/20261026000002_fk_delete_actions.sql.
-- MNC-015 (S2 defect): name what a hard delete is allowed to do, MNC-017's
-- guarded-DDL posture on every statement.
--
-- Every foreign key was created bare, so all of them inherit NO ACTION
-- (InnoDB's RESTRICT). Right for the evidence tables, wrong for the identity
-- plane: erasing a data subject (GDPR Art.17, the MNC-023 erasure job) has to
-- delete the principal row, and with NO ACTION the delete wedges on the first
-- dependent. These eight principal-side edges become ON DELETE CASCADE. The
-- tenant-side and evidence-side edges stay at the server default ON PURPOSE -
-- deleting a tenant must not silently dissolve audit_records, delta_stones or
-- appointments - and the MNC-023 runbook deletes those in dependency order.
--
-- The rewrite is one guarded statement per edge: MySQL names an unnamed
-- FOREIGN KEY clause `<table>_ibfk_<n>`, which depends on creation order and
-- on which path created the schema, so the constraint's REAL name is read from
-- information_schema instead of guessed. Two guards make it idempotent: the
-- edge is only rewritten while its delete_rule is not already CASCADE and its
-- name is not already one this file owns (`fk_` prefix), so a re-run prepares
-- `SELECT 1` and changes nothing.
--
-- Fail-closed: an orphan child row makes the ADD answer errno 1452. The
-- platform never relaxes a constraint over a row that violates it - the
-- operator resolves the orphan and re-runs.

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE credentials DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_credentials_principal FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'credentials'
        AND kcu.column_name = 'principal_id' AND rc.delete_rule <> 'CASCADE'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE sessions DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_sessions_principal FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'sessions'
        AND kcu.column_name = 'principal_id' AND rc.delete_rule <> 'CASCADE'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE http_sessions DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_http_sessions_principal FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'http_sessions'
        AND kcu.column_name = 'principal_id' AND rc.delete_rule <> 'CASCADE'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE auth_tokens DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_auth_tokens_principal FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'auth_tokens'
        AND kcu.column_name = 'principal_id' AND rc.delete_rule <> 'CASCADE'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE notifications DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_notifications_principal FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'notifications'
        AND kcu.column_name = 'principal_id' AND rc.delete_rule <> 'CASCADE'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE memberships DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_memberships_principal FOREIGN KEY (principal_id) REFERENCES principals(id) ON DELETE CASCADE')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'memberships'
        AND kcu.column_name = 'principal_id' AND rc.delete_rule <> 'CASCADE'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE elevation_leases DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_elevation_leases_operator FOREIGN KEY (operator) REFERENCES principals(id) ON DELETE CASCADE')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'elevation_leases'
        AND kcu.column_name = 'operator' AND rc.delete_rule <> 'CASCADE'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;

SET @ddl := IFNULL((SELECT CONCAT('ALTER TABLE elevation_leases DROP FOREIGN KEY `', kcu.constraint_name,
        '`, ADD CONSTRAINT fk_elevation_leases_approver FOREIGN KEY (approver) REFERENCES principals(id) ON DELETE CASCADE')
      FROM information_schema.key_column_usage kcu
      JOIN information_schema.referential_constraints rc
        ON rc.constraint_schema = kcu.constraint_schema AND rc.constraint_name = kcu.constraint_name
      WHERE kcu.table_schema = DATABASE() AND kcu.table_name = 'elevation_leases'
        AND kcu.column_name = 'approver' AND rc.delete_rule <> 'CASCADE'
        AND LEFT(kcu.constraint_name, 3) <> 'fk_'), 'SELECT 1');
PREPARE stmt FROM @ddl;
EXECUTE stmt;
DEALLOCATE PREPARE stmt;
