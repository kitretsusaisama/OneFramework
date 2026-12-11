# 19. Configuration reference

## 19.1 Configuration lifecycle

The configuration package supports layered configuration: compiled defaults, TOML file values and environment overlays. The loaded configuration is frozen before runtime use (`FrozenConfig`), so mutable global configuration should not be used as an implicit runtime control channel. Changes that must be dynamic should use an explicit versioned overlay/feature/policy mechanism with audit and revision handling.

The sample file `config/dev.toml` is the primary local reference. Not every possible key is enumerated below; inspect the typed config schema in `platform/eghil-configuration` before adding one.

## 19.2 Main configuration sections

| Section | Examples in `config/dev.toml` | Responsibility |
|---|---|---|
| `[app]` | `name`, `env`, `listen`, `debug` | Application identity, environment, bind address and debug posture |
| `[database]` | `url`, `max_connections`, `run_migrations` | Default development DB connection, pool sizing and migration behavior |
| `[auth]` | `jwt_secret`, nested `password_policy` | Auth secret and password rules |
| `[identity]` | `memory`, `time`, `parallelism` | Argon2id password-hashing work factors |
| `[otp]` | `provider`, `code_ttl_secs`, `max_attempts` | OTP provider selection and verification limits |
| `[storage]` | `endpoint`, `bucket` | Local object storage endpoint and bucket |
| `[views]` | `paths`, `cache_dir` | Template search roots and compiled AST cache |
| `[http]` | `problem_json`, `encrypt_cookies` | HTTP error format and cookie encryption option |
| `[security.headers]` | `enabled`, `hsts_max_age_secs`, `csp`, `referrer_policy` | Web response security headers |
| `[security.signed_urls]` | `max_ttl_secs` | Maximum signed-link lifetime |
| `[security.csrf]` | `skip_paths` | Exact web-plane CSRF exception paths |
| `[limits]` | `default_monthly_operations` | Default tenant operation cap |
| `[telemetry]` | `level`, `format`, `exporters` | Telemetry configuration and exporter set |

## 19.3 Development secrets and production requirements

The sample `jwt_secret`, database URL/password, MinIO user/password and other local secrets are for development only. Replace with secret-manager backed references or environment injection. Production boot must assert required secrets rather than falling back to a predictable development value. Do not echo full resolved configuration to logs.

## 19.4 Environment variables

The current sources use environment-specific values in addition to the typed file configuration. Examples explicitly referenced in the sample application include:

| Variable | Use | Notes |
|---|---|---|
| `EGHIL_CONFIG` | Path to config file in `your-app/apps/api` | Defaults to `config/dev.toml` in that example |
| `EGHIL_TENANT_DATABASE_URL` | Tenant database URL | Example falls back to `[database].url` in development; production should separate identity/permissions |
| `EGHIL_PLATFORM_DATABASE_URL` | Platform DB URL | Same development fallback caveat |
| `RUST_LOG` | Telemetry/log-level override | Application applies this to telemetry config |
| `EGHIL_MIGRATIONS_URL` | Migration owner connection in DB bootstrap/runbooks | Must use dedicated owner credential |
| `EGHIL_BOOTSTRAP_URL` | PostgreSQL role bootstrap connection | Privileged bootstrap only; do not expose to app process |
| `EGHIL_OWNER_PASSWORD` | `eghil_owner` bootstrap password | Supplied as a protected psql variable |
| `EGHIL_PLATFORM_PASSWORD` | platform runtime password | Separate from tenant and verifier identities |
| `EGHIL_REPORT_PASSWORD` | reporting password | Read-only role |
| `EGHIL_TRUST_VERIFIER_PASSWORD` | verifier role password | Must not be shared with normal API runtime |
| `EGHIL_KEY_AGENT_PASSWORD` | key-agent role password | Dedicated least-privilege key-agent service only |

This table lists variables evidenced by checked-in code and SQL. It is not a complete global environment-variable registry; confirm every consumer before deployment.

## 19.5 Database URL topology

For local `docker-compose.yml`:

- PostgreSQL: `postgres://eghil:eghil_dev_only@localhost:5432/eghil`;
- MySQL: `mysql://eghil:eghil_dev_only@localhost:3306/eghil`.

The `your-app` sample can split tenant and platform URLs through `EGHIL_TENANT_DATABASE_URL` and `EGHIL_PLATFORM_DATABASE_URL`, but its dev fallback uses one URL. A production deployment must use dedicated database users/roles and exact connection grants.

## 19.6 Security-sensitive configuration review

Before production:

- `app.env` must be a production/staging environment, never `dev`.
- Debug error context must be disabled.
- Database TLS/CA verification and role split must be enforced.
- Password hashing parameters should match a reviewed operational capacity/security profile.
- OTP, token, session and signed URL TTLs must be justified and bounded.
- CSRF exceptions must be exact and backed by webhook/request signature verification.
- HSTS/CSP should align with actual TLS and asset deployment.
- Cookie encryption should be enabled only after wire compatibility is complete across all consumers.
- Telemetry exporters must have durable/bounded behavior and redaction.
- Storage endpoints, buckets and credentials must be environment-specific.
- All required secrets must fail boot if absent or invalid.

## 19.7 Dynamic config versus frozen config

Frozen boot configuration is appropriate for process-wide invariants. Tenant plans, feature flags, authorization snapshots, module revisions and runtime generations are separate versioned systems. Do not edit a frozen config object in place to fake dynamic refresh; publish a new revision through the dedicated authority and pin it to in-flight work.
