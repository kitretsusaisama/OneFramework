-- KF10 MySQL tenant schema/principal provisioning.
-- Run in the central control database as a narrowly governed DBA provisioner.
-- Inputs are session variables populated by the secret manager / provisioning
-- orchestrator, not literals committed to source:
--   @kf10_tenant_uuid     canonical UUID
--   @kf10_tenant_password high-entropy app secret (never persisted here)
--   @kf10_account_host    exact DB client host; wildcard patterns are forbidden
--   @kf10_secret_provider registered SecretProvider id (for example, file)
--   @kf10_secret_name     tenant-scoped app password secret name
--   @kf10_migration_password high-entropy DDL-only secret (never persisted here)
--   @kf10_migration_secret_provider registered SecretProvider id
--   @kf10_migration_secret_name tenant-scoped migration password secret name
-- The app account gets no global or DDL privileges. A distinct migration
-- principal gets schema-local DDL privileges and its own SecretProvider ref.

DROP PROCEDURE IF EXISTS kf10_provision_tenant_schema;
DELIMITER $$
CREATE PROCEDURE kf10_provision_tenant_schema(
    IN p_tenant_uuid VARCHAR(36),
    IN p_tenant_password VARCHAR(256),
    IN p_account_host VARCHAR(255),
    IN p_secret_provider VARCHAR(32),
    IN p_secret_name VARCHAR(128),
    IN p_migration_password VARCHAR(256),
    IN p_migration_secret_provider VARCHAR(32),
    IN p_migration_secret_name VARCHAR(128)
)
SQL SECURITY INVOKER
BEGIN
    DECLARE v_uuid_hex VARCHAR(32);
    DECLARE v_schema VARCHAR(64);
    DECLARE v_principal VARCHAR(64);
    DECLARE v_migration_principal VARCHAR(64);
    DECLARE v_sql LONGTEXT;
    DECLARE v_existing_schema VARCHAR(64);
    DECLARE v_existing_principal VARCHAR(64);
    DECLARE v_existing_host VARCHAR(255);
    DECLARE v_existing_secret_provider VARCHAR(32);
    DECLARE v_existing_secret_name VARCHAR(128);
    DECLARE v_existing_migration_principal VARCHAR(64);
    DECLARE v_existing_migration_provider VARCHAR(32);
    DECLARE v_existing_migration_name VARCHAR(128);
    DECLARE v_binding_state VARCHAR(16);
    DECLARE v_binding_revision BIGINT;

    IF p_tenant_uuid IS NULL OR LOWER(p_tenant_uuid) NOT REGEXP '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'invalid canonical tenant UUID';
    END IF;
    IF p_tenant_password IS NULL OR CHAR_LENGTH(p_tenant_password) < 32 OR CHAR_LENGTH(p_tenant_password) > 256 THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'tenant password must be 32..256 characters';
    END IF;
    IF p_account_host IS NULL OR p_account_host NOT REGEXP '^[A-Za-z0-9.:-]{1,255}$' THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'account host must be a concrete DNS name or IP literal; wildcard/escape characters are forbidden';
    END IF;
    IF p_secret_provider IS NULL OR p_secret_provider NOT REGEXP '^[a-z][a-z0-9_-]{0,31}$' THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'invalid SecretProvider id';
    END IF;
    IF p_secret_name IS NULL OR p_secret_name NOT REGEXP '^[A-Za-z0-9._-]{1,128}$' THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'invalid tenant-scoped secret name';
    END IF;
    IF p_migration_password IS NULL OR CHAR_LENGTH(p_migration_password) < 32 OR CHAR_LENGTH(p_migration_password) > 256 THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'migration password must be 32..256 characters';
    END IF;
    IF p_migration_secret_provider IS NULL OR p_migration_secret_provider NOT REGEXP '^[a-z][a-z0-9_-]{0,31}$' THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'invalid migration SecretProvider id';
    END IF;
    IF p_migration_secret_name IS NULL OR p_migration_secret_name NOT REGEXP '^[A-Za-z0-9._-]{1,128}$' THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'invalid tenant-scoped migration secret name';
    END IF;

    SET v_uuid_hex = REPLACE(LOWER(p_tenant_uuid), '-', '');
    SET v_schema = CONCAT('kelson_t_', v_uuid_hex);
    SET v_principal = v_schema;
    SET v_migration_principal = CONCAT('kelson_m_', v_uuid_hex);

    -- Detect an existing conflicting binding before creating credentials.
    SELECT MAX(schema_name), MAX(principal_name), MAX(account_host),
           MAX(credential_secret_provider), MAX(credential_secret_name),
           MAX(migration_principal_name), MAX(migration_secret_provider), MAX(migration_secret_name)
      INTO v_existing_schema, v_existing_principal, v_existing_host,
           v_existing_secret_provider, v_existing_secret_name,
           v_existing_migration_principal, v_existing_migration_provider, v_existing_migration_name
      FROM tenant_db_bindings
     WHERE tenant_id = UNHEX(v_uuid_hex);
    IF v_existing_schema IS NOT NULL AND (
        v_existing_schema <> v_schema
        OR v_existing_principal <> v_principal
        OR v_existing_host <> p_account_host
        OR v_existing_secret_provider <> p_secret_provider
        OR v_existing_secret_name <> p_secret_name
        OR v_existing_migration_principal <> v_migration_principal
        OR v_existing_migration_provider <> p_migration_secret_provider
        OR v_existing_migration_name <> p_migration_secret_name
    ) THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'tenant database binding conflicts with deterministic identity or credential reference';
    END IF;

    SET @kf10_ddl = CONCAT('CREATE DATABASE IF NOT EXISTS `', v_schema, '` CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci');
    PREPARE kf10_stmt FROM @kf10_ddl;
    EXECUTE kf10_stmt;
    DEALLOCATE PREPARE kf10_stmt;

    SET @kf10_ddl = CONCAT('CREATE USER IF NOT EXISTS ', QUOTE(v_principal), '@', QUOTE(p_account_host), ' IDENTIFIED BY ', QUOTE(p_tenant_password));
    PREPARE kf10_stmt FROM @kf10_ddl;
    EXECUTE kf10_stmt;
    DEALLOCATE PREPARE kf10_stmt;

    SET @kf10_ddl = CONCAT('ALTER USER ', QUOTE(v_principal), '@', QUOTE(p_account_host), ' IDENTIFIED BY ', QUOTE(p_tenant_password), ' REQUIRE SSL');
    PREPARE kf10_stmt FROM @kf10_ddl;
    EXECUTE kf10_stmt;
    DEALLOCATE PREPARE kf10_stmt;

    SET @kf10_ddl = CONCAT('GRANT SELECT, INSERT, UPDATE, DELETE, EXECUTE, SHOW VIEW ON `', v_schema, '`.* TO ', QUOTE(v_principal), '@', QUOTE(p_account_host));
    PREPARE kf10_stmt FROM @kf10_ddl;
    EXECUTE kf10_stmt;
    DEALLOCATE PREPARE kf10_stmt;

    -- Separate migration principal: DDL is confined to this tenant schema.
    SET @kf10_ddl = CONCAT('CREATE USER IF NOT EXISTS ', QUOTE(v_migration_principal), '@', QUOTE(p_account_host), ' IDENTIFIED BY ', QUOTE(p_migration_password));
    PREPARE kf10_stmt FROM @kf10_ddl;
    EXECUTE kf10_stmt;
    DEALLOCATE PREPARE kf10_stmt;

    SET @kf10_ddl = CONCAT('ALTER USER ', QUOTE(v_migration_principal), '@', QUOTE(p_account_host), ' IDENTIFIED BY ', QUOTE(p_migration_password), ' REQUIRE SSL');
    PREPARE kf10_stmt FROM @kf10_ddl;
    EXECUTE kf10_stmt;
    DEALLOCATE PREPARE kf10_stmt;

    SET @kf10_ddl = CONCAT('GRANT SELECT, INSERT, UPDATE, DELETE, CREATE, ALTER, DROP, INDEX, REFERENCES, CREATE TEMPORARY TABLES, LOCK TABLES, CREATE VIEW, SHOW VIEW, TRIGGER, EXECUTE ON `', v_schema, '`.* TO ', QUOTE(v_migration_principal), '@', QUOTE(p_account_host));
    PREPARE kf10_stmt FROM @kf10_ddl;
    EXECUTE kf10_stmt;
    DEALLOCATE PREPARE kf10_stmt;

    INSERT IGNORE INTO tenant_db_bindings (
        tenant_id, schema_name, principal_name, account_host,
        credential_secret_provider, credential_secret_name,
        migration_principal_name, migration_secret_provider, migration_secret_name, binding_state
    ) VALUES (
        UNHEX(v_uuid_hex), v_schema, v_principal, p_account_host,
        p_secret_provider, p_secret_name, v_migration_principal,
        p_migration_secret_provider, p_migration_secret_name, 'provisioning'
    );

    SELECT MAX(schema_name), MAX(principal_name), MAX(account_host),
           MAX(credential_secret_provider), MAX(credential_secret_name),
           MAX(migration_principal_name), MAX(migration_secret_provider), MAX(migration_secret_name),
           MAX(binding_state), MAX(binding_revision)
      INTO v_existing_schema, v_existing_principal, v_existing_host,
           v_existing_secret_provider, v_existing_secret_name,
           v_existing_migration_principal, v_existing_migration_provider, v_existing_migration_name,
           v_binding_state, v_binding_revision
      FROM tenant_db_bindings
     WHERE tenant_id = UNHEX(v_uuid_hex);
    IF v_existing_schema IS NULL OR v_existing_principal IS NULL
       OR v_existing_schema <> v_schema OR v_existing_principal <> v_principal
       OR v_existing_host <> p_account_host
       OR v_existing_secret_provider <> p_secret_provider
       OR v_existing_secret_name <> p_secret_name
       OR v_existing_migration_principal <> v_migration_principal
       OR v_existing_migration_provider <> p_migration_secret_provider
       OR v_existing_migration_name <> p_migration_secret_name THEN
        SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'tenant binding uniqueness collision or metadata mismatch';
    END IF;

    SELECT v_existing_schema AS tenant_schema,
           v_existing_principal AS tenant_principal,
           v_binding_state AS binding_state,
           v_binding_revision AS binding_revision;
END$$
DELIMITER ;

-- Invocation example (do not put actual secrets in shell history):
-- CALL kf10_provision_tenant_schema(
--   @kf10_tenant_uuid, @kf10_tenant_password, @kf10_account_host,
--   @kf10_secret_provider, @kf10_secret_name,
--   @kf10_migration_password, @kf10_migration_secret_provider,
--   @kf10_migration_secret_name
-- );
