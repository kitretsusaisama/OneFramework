# Installation

Get from a clean machine to a running Kelson application.

Kelson ships as a Rust workspace. There are three ways in, in increasing
commitment:

| Path | Use when | Section |
|---|---|---|
| `kelson` from a release | You want the CLI and generated projects, not the source tree | [§1](#1-install-the-kelson-cli-from-a-release) |
| Build from source | You are developing Kelson itself, or need a host binary | [§2](#2-build-from-source) |
| Docker Compose dev environment | You want Postgres + MySQL + MinIO alongside a demo host | [§3](#3-the-compose-dev-environment) |

---

## Prerequisites

| Requirement | Version | Why |
|---|---|---|
| Rust toolchain | **1.92.0** exactly | Pinned by [`rust-toolchain.toml`](../rust-toolchain.toml). The workspace's MSRV floor is `1.92` and `cargo xtask msrv-check` enforces the match. |
| Target `wasm32-wasip1` | — | Guest application modules ship as WASM. Listed in `rust-toolchain.toml`, so a standard install pulls it. |
| Docker (optional) | any recent | Only for the Compose stack in [§3](#3-the-compose-dev-environment). |

Confirm your toolchain:

```bash
rustc --version    # expect 1.92.0
rustup target list --installed | grep wasm32-wasip1
```

If the toolchain is missing, `rustup` reads `rust-toolchain.toml` and installs
it automatically on the first `cargo` command in the repository.

---

## 1. Install the Kelson CLI from a release

`install/install.sh` (or `install/install.ps1` on Windows) resolves a release
manifest, verifies the archive checksum and signature, and installs the
`kelson` binary. It does **not** pipe a download into a shell and does **not**
silently continue when a checksum disagrees.

```bash
bash install/install.sh
```

```powershell
pwsh install/install.ps1
```

### What the installer verifies

From the header of [`install/install.sh`](../install/install.sh):

- The `install-manifest.json` is **signature-verified before parsing**.
- The archive's SHA-256 is checked against the manifest.
- When present, the SBOM digest is checked.
- Signed in-toto/SLSA provenance is **mandatory by default** and binds the
  manifest, SBOM and archive digests together.

Set `KELSON_REQUIRE_PROVENANCE=0` only for a staging origin; an HTTPS release
origin refuses to skip it.

### Environment knobs

| Variable | Default | Meaning |
|---|---|---|
| `KELSON_RELEASE_BASE` | newest GitHub Release | Release download root |
| `KELSON_INSTALL_DIR` | `~/.kelson/bin` | Where `kelson` lands |
| `KELSON_TARGET` | auto-detected | Override the Rust target triple |
| `KELSON_RELEASE_TRUST_DIR` | — | Out-of-band directory of `<key-id>.pem` release-role keys |
| `KELSON_REQUIRE_PROVENANCE` | `required` | `0`/`false`/`no` is staging-only |

### Verify the install

```bash
kelson doctor
```

`doctor` reports the resolved toolchain, configuration and environment the CLI
believes it is running under. See [`03-operate/`](03-operate/README.md) for
what a healthy report looks like.

---

## 2. Build from source

```bash
git clone <repository> kelson
cd kelson
just check
```

`just check` is the repository's own gate — it is the authoritative "did I break
anything" command:

```bash
cargo check --workspace
cargo run -p xtask -- cache-size     # the build cache must stay under 1 GiB
cargo test  --workspace
cargo run   -p xtask -- dep-rules    # architecture boundaries
```

### Build the two host binaries

The workspace ships a demo API host and a worker host:

```bash
cargo build -p keel-host-demo       # binary: kelson-demo
cargo build -p keel-host-worker     # binary: kelson-worker
```

Their binary names come from the `[[bin]]` sections in each `Cargo.toml`
(`kelson-demo`, `kelson-worker`) — the package names differ from the binary
names.

### Why builds can be expensive

The workspace has **72 members**. `target/` is deliberately kept small: the
`cache-size` gate fails the build above 1 GiB. Two escape hatches, both used by
`just`:

- Build `xtask` out-of-tree: `--target-dir ~/.cache/kelson/xtask`.
- Run tests into their own directory: `--target-dir ~/.cache/kelson/test`.

If you hit `ENOSPC` during a build, that is the disk budget, not the code. See
the `justfile` comments on `xtask-target` and `test-target`.

---

## 3. The Compose dev environment

```bash
docker compose up -d
```

Brings up three backing services declared in
[`docker-compose.yml`](../docker-compose.yml):

| Service | Image | Port |
|---|---|---|
| `postgres` | `postgres:16` | `5432` |
| `mysql` | `mysql:8.4` | `3306` |
| `minio` | `minio/minio` | `9000`, `9001` (console) |

Then start the demo host:

```bash
just dev          # = docker compose up -d && cargo run -p keel-host-demo
```

or directly:

```bash
cargo run -p keel-host-demo
```

### Configuration and secrets

Configuration layers as **defaults ← file ← env**, with boot-time asserts for
secrets (`platform/keel-configuration`). The repository loads a gitignored
`.env`; copy the template first:

```bash
cp .env.example .env
```

The template defines the database URLs the live test lanes read:

```
KEEL_TEST_MYSQL_PLATFORM_URL=
KEEL_TEST_POSTGRES_PLATFORM_URL=
KELSON_TEST_POSTGRES_PLATFORM_URL=
KELSON_TEST_POSTGRES_TENANT_URL=
KELSON_TEST_MYSQL_URL=
DATABASE_URL=
MYSQL_URL=
KEEL_TEST_REDIS_URL=
REDIS_URL=
```

An **absent** `.env` is not an error — CI and a fresh checkout still work; the
database-backed test lanes simply skip when their URL is unset.

---

## 4. Create your first application

The product CLI scaffolds projects:

```bash
kelson new my-app
cd my-app
cargo run
```

`kelson new` materialises the templates embedded in `tooling/keel-templates` —
no checkout of the Kelson repository is needed on disk.

To generate the pieces of an application inside an existing project:

```bash
kelson make:model Appointment
kelson make:module appointments
kelson make:controller AppointmentController
kelson make:migration create_appointments
kelson make:policy AppointmentPolicy
```

The full generator list is in
[`02-reference/cli.md`](02-reference/cli.md).

---

## 5. Verify the installation

```bash
kelson doctor        # toolchain, config, environment
kelson check         # project-level diagnostics
kelson dev           # which execution classes this build supports
```

For a from-source tree, the authoritative check is the gate bundle:

```bash
just verify
```

which runs the workspace check, the dependency rules, the gate matrix and the
graph-coverage audit.

---

## Troubleshooting

| Symptom | Cause | Fix |
|---|---|---|
| `toolchain '1.92.0' is not installed` | No `rustup`-managed toolchain | `rustup toolchain install 1.92.0` |
| `ENOSPC` / `IO failure` during build | `target/` budget exhausted | Redirect `--target-dir` as in §2; run `cargo clean` |
| Database test lanes skipped | No `.env` / unset URLs | Copy `.env.example` (§3) |
| `kelson` not found after install | `~/.kelson/bin` not on `PATH` | Add it, or set `KELSON_INSTALL_DIR` |
| Installer refuses provenance | Origin is not a release | Expected; do not disable for HTTPS |

Next: [`01-learn/`](01-learn/README.md) to understand how the pieces fit.
