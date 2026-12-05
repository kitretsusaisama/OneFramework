# Consumer qualification fixture (P8)

Proves that the published `kelson` crate is usable **outside** the KELSON
workspace with exactly one framework dependency.

```
# 1. Build the publishable artifact
cargo xtask fuse                     # -> target/fuse/kelson

# 2. Build the consumer against it (separate crate, its own workspace)
cd tests/consumer
cargo check                          # only dependency for framework = `kelson`
```

In a real project step 2 is:

```toml
[dependencies]
kelson = "1"
```

and the `path = "../../target/fuse/kelson"` line is replaced by the registry
version. `src/main.rs` reaches `kelson::db` (`DbPool`, `postgres::create_pool`,
`mysql::create_pool`) while naming **no** adapter crate.

This fixture is not a workspace member; it carries its own `[workspace]` table so
`cargo` never folds it into the main workspace. It is a release gate, run after
`cargo xtask fuse`, not part of the normal `cargo test` sweep.
