# Configuration

Configuration is typed and layered deterministically. There is one precedence
order, and it is the same everywhere.

Source: [`platform/keel-configuration/src/lib.rs`](../../platform/keel-configuration/src/lib.rs).

## Precedence

```
defaults
  ← package [config] manifest defaults        (packages.toml)
  ← published config/packages/<name>.toml     (a package's copy)
  ← the application's config file
  ← .env
  ← .env.<env>
  ← process environment                        (wins)
```

Later entries override earlier ones. A value is only taken from a lower layer
when the higher one does not set it.

## Environments

```rust
pub enum Environment { Dev, Test, Staging, Prod }
```

The environment changes behaviour, and the difference is deliberate:

| Environment | Durable database | Notes |
|---|---|---|
| `Dev` | optional (`[database].required` opts in) | Volatile fallback allowed |
| `Test` | optional | Fixtures and in-memory backends |
| `Staging` | **required** | No silent in-memory fallback |
| `Prod` | **required** | No silent in-memory fallback |

The rule behind the last two rows (`Environment::requires_durable_database`):
**outside dev/test a host must never fall back to volatile in-memory storage
when the database is unreachable.** Doing so accepts writes it will lose while
looking healthy to a naive monitor.

## Secrets

- Secrets are **asserted at boot** — a missing required secret stops the host.
- A secret is never silently defaulted outside dev.
- Redaction is applied on the way out, so a log line cannot leak one
  (`platform/keel-configuration/src/redaction.rs`).

## The `.env` file

A gitignored `.env` is loaded by `just` natively into every recipe
(`set dotenv-load := true`). An **absent** `.env` is not an error — CI and a
fresh checkout still work.

Copy the template:

```bash
cp .env.example .env
```

### Variables the tree defines

| Variable | Used by |
|---|---|
| `DATABASE_URL` | The primary database connection |
| `MYSQL_URL` | MySQL connection (when MySQL is the backend) |
| `KEEL_TEST_POSTGRES_PLATFORM_URL` | Live PostgreSQL test lane (platform schema) |
| `KELSON_TEST_POSTGRES_PLATFORM_URL` | Live PostgreSQL test lane (canonical name) |
| `KELSON_TEST_POSTGRES_TENANT_URL` | Live PostgreSQL test lane (tenant schema) |
| `KEEL_TEST_MYSQL_PLATFORM_URL` | Live MySQL test lane (platform schema) |
| `KELSON_TEST_MYSQL_URL` | Live MySQL test lane |
| `KEEL_TEST_REDIS_URL` | Redis-backed test lane |
| `REDIS_URL` | Redis at runtime |

A test lane whose URL is unset skips; it does not fail. This is why a checkout
without a database still runs the suite.

### Installer and build variables

These are not application configuration but affect tooling:

| Variable | Meaning | Default |
|---|---|---|
| `KELSON_RELEASE_BASE` | Release download root | newest GitHub Release |
| `KELSON_INSTALL_DIR` | Where `kelson` installs | `~/.kelson/bin` |
| `KELSON_TARGET` | Rust target override | auto-detected |
| `KELSON_RELEASE_TRUST_DIR` | Release-role keys | — |
| `KELSON_REQUIRE_PROVENANCE` | Require signed provenance | `required` |
| `KELSON_XTASK_TARGET` | Out-of-tree target dir for xtask | `~/.cache/kelson/xtask` |
| `KELSON_TEST_TARGET` | Test target dir | `~/.cache/kelson/test` |

The last two exist because `xtask` linking into `target/` would pay for its own
thermometer and fail the 1 GiB budget. See the `justfile`.

## Hot reload

Long-lived configuration supports versioned snapshots with an atomic swap:
`ConfigRuntime` + `ConfigReloader`, mtime polling, a history ring and rollback.
That is additive to the boot-time `FrozenConfig`, which remains the
getters-only view. A boot-time secret assert is *not* reloadable — restart to
change a secret.
