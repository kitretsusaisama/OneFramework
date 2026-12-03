# Kelson platform — developer commands (G01)

set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

default: dev

# one-command dev environment
dev:
    docker compose up -d
    cargo run -p keel-host-demo

# WP-CACHE gate. `cargo run` links xtask.exe and forces full codegen of its whole
# closure INTO `target/` (+~230 MB), so the gate would pay for its own thermometer
# and fail at 1.18 GB. Build it out-of-tree (same --target-dir trick as
# fuse-verify); the gate still measures `<root>/target` since CARGO_MANIFEST_DIR
# is compile-time.
xtask-target := env_var_or_default("KELSON_XTASK_TARGET", "$HOME/.cache/kelson/xtask")
# Test binaries never fit `target/`'s 1 GiB budget (measured: rlibs alone are
# ~960 MB full-workspace, test exes ~370 MB, MSVC PDBs ~2 GB more and cannot be
# suppressed by `debug = 0`). So `target/` is the *check* cache and the test
# lane builds into its own persistent dir, reused across runs. Same lever as
# fuse-verify. See docs/refactor/P0/RF18/README.md.
test-target := env_var_or_default("KELSON_TEST_TARGET", "$HOME/.cache/kelson/test")

check:
    cargo check --workspace
    cargo run -p xtask --target-dir "{{xtask-target}}" -- cache-size
    cargo test --workspace --target-dir "{{test-target}}"
    cargo run -p xtask --target-dir "{{xtask-target}}" -- dep-rules

# WP-CACHE: the build cache (`target/`) must stay at or below 1 GiB
cache-size:
    cargo run -p xtask --target-dir "{{xtask-target}}" -- cache-size

fmt:
    cargo fmt --all

lint:
    cargo clippy --workspace -- -D warnings

test:
    cargo nextest run --profile default --workspace --target-dir "{{test-target}}"

verify:
    cargo check --workspace --config 'profile.dev.debug=0'
    cargo test --workspace --exclude xtask --config 'profile.dev.debug=0'
    cargo run -p xtask -- dep-rules
    cargo run -p xtask -- gates
    cargo run -p xtask -- graph-coverage

db-up:
    docker compose up -d

db-down:
    docker compose down

migrate:
    cargo run -p keel-host-demo -- --migrate-only

# --- release engineering (see PUBLISHING.md) ---

# one-crate distribution (W8 / D17): flatten the publishable closure into the
# single `kelson` package under target/fuse/kelson
fuse:
    cargo run --manifest-path Cargo.toml -p xtask -- fuse

# the fusion drift gate (CI): a fresh fuse must match the staged package
# byte-for-byte, otherwise the packaging machine is non-deterministic
fuse-check:
    cargo run --manifest-path Cargo.toml -p xtask -- fuse --check

# rustc is the only proof the fusion rewrites are correct: compile the staged crate.
# --target-dir keeps the fused build's dependency tree OUT of the staged package
# (the staging dir lives under target, so a nested default target
# would put build output inside the thing being packaged). debug=0 because the
# fused tree is ~250 crates deep and Windows PDBs are the disk hog.
#
# The target dir is short and out-of-tree on purpose: Windows MAX_PATH is 260,
# and `wasmtime-internal-component-macro`'s build script alone adds ~90 chars
# to this repository's ~150-char prefix — link.exe then fails with LNK1104
# "cannot open file". Override with KELSON_FUSE_TARGET.
fuse-verify: fuse
    cargo check --config 'profile.dev.debug=0' --target-dir "${KELSON_FUSE_TARGET:-$HOME/.cache/kelson/fuse-verify}" --manifest-path target/fuse/kelson/Cargo.toml

# the same compile proof with every fused feature on (the wasm component-model
# lane pulls wasmtime's WIT bindgen, whose `path:` the packager re-bases)
fuse-verify-all: fuse
    cargo check --all-features --config 'profile.dev.debug=0' --target-dir "${KELSON_FUSE_TARGET:-$HOME/.cache/kelson/fuse-verify}" --manifest-path target/fuse/kelson/Cargo.toml

# package + validate the single crate without uploading (--no-verify: the
# compile proof is `just fuse-verify`; CI runs the full dry-run)
fuse-publish-dry: fuse
    cargo publish --dry-run --no-verify --manifest-path target/fuse/kelson/Cargo.toml

# D18 acceptance: both installers against a local HTTP release fixture
# (--dry-run, pinned-version refusal, checksum-mismatch abort)
install-test:
    bash install/tests/run.sh

# package + validate all publishable crates without uploading
publish-dry:
    cargo run -p xtask -- publish --dry-run

# publish all publishable crates to crates.io (requires `cargo login`)
publish:
    cargo run -p xtask -- publish

# bump the lockstep workspace version (MAJOR.MINOR.PATCH)
bump VERSION:
    cargo run -p xtask -- bump {{VERSION}}

# supply-chain gate (`cargo install cargo-deny`): advisories, licenses, bans, sources
deny:
    cargo deny check

# --- documentation gates (see docs/20-ARCHITECTURE-VERIFICATION.md §1) ---

# the citation gate: every `file:line` in a ledger document must resolve in
# the tree it names, and must say what its sentence says
cite-audit:
    cargo run --manifest-path Cargo.toml -p xtask -- cite-audit --ledger

# the same gate over any other document: `just cite-audit-doc platform/keel-platform/docs/13-OPERATIONS.md`
cite-audit-doc +DOC:
    cargo run --manifest-path Cargo.toml -p xtask -- cite-audit {{DOC}}

# regenerate CHANGELOG.md at a release tag (`cargo install git-cliff`)
# example: just changelog kelson/platform-v0.1.0
changelog TAG:
    git cliff --config cliff.toml --tag {{TAG}} --output CHANGELOG.md
