-- Kelson PostgreSQL role separation (11-SPEC §24, P6.1.2).
-- Migration owner ≠ platform runtime ≠ tenant runtime ≠ reporting.
-- Executed automatically by `docker/postgres-init/01-roles.sh` in dev/CI, and
-- run ONCE by operators in production as cluster bootstrap superuser:
--
--   psql "$EGHIL_BOOTSTRAP_URL" \
--     -v owner_password="$EGHIL_OWNER_PASSWORD" \
--     -v platform_password="$EGHIL_PLATFORM_PASSWORD" \
--     -v report_password="$EGHIL_REPORT_PASSWORD" \
--     -v trust_verifier_password="$EGHIL_TRUST_VERIFIER_PASSWORD" \
--     -v key_agent_password="$EGHIL_KEY_AGENT_PASSWORD" \
--     -f database/roles.sql
--
-- Passwords MUST be supplied via psql `-v` variables (never hardcoded here).
-- `eghil_trust_verifier` is a separate credential used only by KF20/KF23
-- grant issuance and attestation verification. `eghil_key_agent` is a separate
-- narrower credential used only by the mTLS key-agent daemon. Do not share
-- either credential with ordinary APIs or the general platform runtime.

-- Owns schema objects. The only role allowed to run migrations (`EGHIL_MIGRATIONS_URL`).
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
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'eghil_platform') THEN
    EXECUTE format(
      'CREATE ROLE eghil_platform LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS PASSWORD %L',
      :'platform_password'
    );
  END IF;
END $$;


-- KF20 verifier-plane runtime: isolated identity allowed to persist verified
-- attestation receipts and manage trust roots/challenges. It is not a member of
-- eghil_platform and has no BYPASSRLS or DDL capability.
DO $$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'eghil_trust_verifier') THEN
    EXECUTE format(
      'CREATE ROLE eghil_trust_verifier LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS PASSWORD %L',
      :'trust_verifier_password'
    );
  END IF;
END $$;

-- KF23 key-agent runtime: reads only enrolled trust/activation state, consumes
-- pre-registered grants, and appends secret-free key-release audit events.
DO $$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'eghil_key_agent') THEN
    EXECUTE format(
      'CREATE ROLE eghil_key_agent LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS PASSWORD %L',
      :'key_agent_password'
    );
  END IF;
END $$;
ALTER ROLE eghil_key_agent LOGIN NOINHERIT NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS;
REVOKE eghil_platform, eghil_trust_verifier FROM eghil_key_agent;

-- Tenant-plane group role. It is deliberately NOLOGIN: every tenant gets a distinct
-- LOGIN principal `kelson_t_<uuid-without-dashes>` mapped in
-- `eghil_tenant_db_principals`; the GUC is only a consistency hint.
DO $$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'eghil_tenant') THEN
    EXECUTE format(
      'CREATE ROLE eghil_tenant NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS'
    );
  END IF;
END $$;
ALTER ROLE eghil_tenant NOLOGIN;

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
GRANT USAGE ON SCHEMA public TO eghil_platform, eghil_tenant, kelson_report, eghil_trust_verifier, eghil_key_agent;

-- Grant owner-produced objects to runtimes. Owner still owns; runtimes use.
-- Fail closed by default: new tables are platform-only until their tenant
-- identity/RLS contract has been reviewed and an explicit grant is added.
ALTER DEFAULT PRIVILEGES FOR ROLE kelson_owner REVOKE ALL ON TABLES FROM eghil_tenant;
ALTER DEFAULT PRIVILEGES FOR ROLE kelson_owner REVOKE ALL ON SEQUENCES FROM eghil_tenant;
ALTER DEFAULT PRIVILEGES FOR ROLE kelson_owner GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO eghil_platform;
ALTER DEFAULT PRIVILEGES FOR ROLE kelson_owner GRANT SELECT ON TABLES TO kelson_report;
ALTER DEFAULT PRIVILEGES FOR ROLE kelson_owner GRANT USAGE, SELECT ON SEQUENCES TO eghil_platform;

-- Runtime roles never own tables; they cannot escalate via ownership.
REASSIGN OWNED BY eghil_platform TO kelson_owner;
REASSIGN OWNED BY eghil_tenant TO kelson_owner;
