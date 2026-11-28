-- Kelson PostgreSQL role separation (11-SPEC §24, P6.1.2).
-- Migration owner ≠ platform runtime ≠ tenant runtime ≠ reporting.
-- Executed automatically by `docker/postgres-init/01-roles.sh` in dev/CI, and
-- run ONCE by operators in production as cluster bootstrap superuser:
--
--   psql "$KEEL_BOOTSTRAP_URL" \
--     -v owner_password="$KEEL_OWNER_PASSWORD" \
--     -v platform_password="$KEEL_PLATFORM_PASSWORD" \
--     -v report_password="$KEEL_REPORT_PASSWORD" \
--     -v trust_verifier_password="$KEEL_TRUST_VERIFIER_PASSWORD" \
--     -v key_agent_password="$KEEL_KEY_AGENT_PASSWORD" \
--     -f database/roles.sql
--
-- Passwords MUST be supplied via psql `-v` variables (never hardcoded here).
-- `kelson_trust_verifier` is a separate credential used only by KF20/KF23
-- grant issuance and attestation verification. `kelson_key_agent` is a separate
-- narrower credential used only by the mTLS key-agent daemon. Do not share
-- either credential with ordinary APIs or the general platform runtime.

-- Owns schema objects. The only role allowed to run migrations (`KEEL_MIGRATIONS_URL`).
DO $$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'kelson_owner') THEN
    EXECUTE format(
      'CREATE ROLE kelson_owner LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE PASSWORD %L',
      :'owner_password'
    );
  END IF;
END $$;

-- Long-lived platform-plane runtime (no DDL, NOBYPASSRLS, explicit policy arm).
DO $$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'kelson_platform') THEN
    EXECUTE format(
      'CREATE ROLE kelson_platform LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS PASSWORD %L',
      :'platform_password'
    );
  END IF;
END $$;


-- KF20 verifier-plane runtime: isolated identity allowed to persist verified
-- attestation receipts and manage trust roots/challenges. It is not a member of
-- kelson_platform and has no BYPASSRLS or DDL capability.
DO $$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'kelson_trust_verifier') THEN
    EXECUTE format(
      'CREATE ROLE kelson_trust_verifier LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS PASSWORD %L',
      :'trust_verifier_password'
    );
  END IF;
END $$;

-- KF23 key-agent runtime: reads only enrolled trust/activation state, consumes
-- pre-registered grants, and appends secret-free key-release audit events.
DO $$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'kelson_key_agent') THEN
    EXECUTE format(
      'CREATE ROLE kelson_key_agent LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS PASSWORD %L',
      :'key_agent_password'
    );
  END IF;
END $$;
ALTER ROLE kelson_key_agent LOGIN NOINHERIT NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS;
REVOKE kelson_platform, kelson_trust_verifier FROM kelson_key_agent;

-- Tenant-plane group role. It is deliberately NOLOGIN: every tenant gets a distinct
-- LOGIN principal `kelson_t_<uuid-without-dashes>` mapped in
-- `kelson_tenant_db_principals`; the GUC is only a consistency hint.
DO $$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'kelson_tenant') THEN
    EXECUTE format(
      'CREATE ROLE kelson_tenant NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS'
    );
  END IF;
END $$;
ALTER ROLE kelson_tenant NOLOGIN;

-- Read-only reporting replica access (no writes, NOBYPASSRLS, no tenant leakage).
DO $$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'kelson_report') THEN
    EXECUTE format(
      'CREATE ROLE kelson_report LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS PASSWORD %L',
      :'report_password'
    );
  END IF;
END $$;

GRANT USAGE, CREATE ON SCHEMA public TO kelson_owner;
GRANT USAGE ON SCHEMA public TO kelson_platform, kelson_tenant, kelson_report, kelson_trust_verifier, kelson_key_agent;

-- Grant owner-produced objects to runtimes. Owner still owns; runtimes use.
-- Fail closed by default: new tables are platform-only until their tenant
-- identity/RLS contract has been reviewed and an explicit grant is added.
ALTER DEFAULT PRIVILEGES FOR ROLE kelson_owner REVOKE ALL ON TABLES FROM kelson_tenant;
ALTER DEFAULT PRIVILEGES FOR ROLE kelson_owner REVOKE ALL ON SEQUENCES FROM kelson_tenant;
ALTER DEFAULT PRIVILEGES FOR ROLE kelson_owner GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO kelson_platform;
ALTER DEFAULT PRIVILEGES FOR ROLE kelson_owner GRANT SELECT ON TABLES TO kelson_report;
ALTER DEFAULT PRIVILEGES FOR ROLE kelson_owner GRANT USAGE, SELECT ON SEQUENCES TO kelson_platform;

-- Runtime roles never own tables; they cannot escalate via ownership.
REASSIGN OWNED BY kelson_platform TO kelson_owner;
REASSIGN OWNED BY kelson_tenant TO kelson_owner;
