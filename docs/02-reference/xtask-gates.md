# xtask gates — what the repository enforces

`cargo xtask <gate>` (or `cargo run -p xtask -- <gate>`) runs the repository's
own checks. These are the checks CI runs; running them locally is the fastest
way to know whether a change is acceptable.

Source: [`xtask/src/main.rs`](../../xtask/src/main.rs) dispatches every gate.

## The gates that protect architecture

| Gate | Protects | Fails when |
|---|---|---|
| `dep-rules` | The dependency class matrix | A crate depends on a class it may not |
| `classes` | Package class assignments | A member is in the wrong class |
| `dep-aliases` | Package naming | A member names one package twice |
| `surface` | The facade's reachable closure | `keel` can reach an engine or operator internal |
| `dep-aliases` | Duplicate dependency names | An alias hides a second version |
| `graph-coverage` | Documentation reachability | A crate is cited by nothing, or a cited crate does not exist |
| `claims` | Documentation honesty | A claim reference resolves to no evidence |
| `docs-test` | Executable documentation | A `rust,doc-test` block fails to compile or run |

`dep-rules`, `classes`, `dep-aliases` and `surface` all print `clean` when they
pass — a report with no line is not the same as a pass, so check the summary.

## The gates that protect behaviour

| Gate | Checks |
|---|---|
| `gates` | The gate matrix: which checks are expected to exist and pass |
| `migration-pairs` | Every migration has its PostgreSQL and MySQL twin |
| `rls-sync` | Row-level-security policies match the schema |
| `gate-bundle` | Required evidence files exist and are current |
| `fault` | Fault-injection scenarios behave as declared |
| `delta` | Delta/stone invariants hold |

## The gates that protect the build

| Gate | Checks |
|---|---|
| `cache-size` | `target/` stays within its 1 GiB budget |
| `msrv-check` | The toolchain matches `workspace.package.rust-version` |
| `unsafe-inventory` | Every `unsafe` block is registered |
| `zero-build-trace` | A zero-build claim is backed by a trace |
| `publish` / `dist-manifest` / `sbom` / `provenance` | Release artifacts and their evidence |

## The gates that protect releases

| Gate | Checks |
|---|---|
| `install-verify` | An installed release verifies against its manifest |
| `sdk-clean-machine` | The SDK works on a clean machine |
| `upgrade-fixture` | An upgrade path produces the expected result |
| `semver` | Public API changes follow semver |
| `rename-plan` / `cite-repoint` / `cite-fix` | Code-citation integrity after renames |

## Documentation-specific gates

Because this documentation set is meant to be checkable:

```bash
cargo run -p xtask -- docs-test
cargo run -p xtask -- claims
```

| Gate | Scope |
|---|---|
| `docs-test` | Runs the blocks marked `rust,doc-test` in the documentation it scans |
| `claims` | Every claim reference in a doc must resolve to evidence in `claims.toml` |
| `graph-coverage` | Every crate must be reachable from the documentation graph |

`claims` currently reads its source documents from a configured list — if you
move a file that `xtask/src/claims.rs` names, update that constant. This is
deliberate: the honesty gate should not silently scan nothing.

## The full local check

```bash
just check     # workspace check, cache-size, tests, dep-rules
just verify    # additionally: gates, graph-coverage
```

or, individually:

```bash
cargo run -p xtask -- dep-rules
cargo run -p xtask -- surface
cargo run -p xtask -- gates
cargo run -p xtask -- graph-coverage
```
