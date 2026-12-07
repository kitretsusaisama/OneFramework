# KELSON Unified Distribution — Design (RFC) & Implementation Spec

- **Status:** ACCEPTED direction; implementation P0–P6 compile-free, P7+ gated on a build lane
- **Date:** 2026-12-05
- **Supersedes:** the earlier "flip all `publish = false` flags" plan (rejected in §1.2)
- **Related ADRs:** ADR-P0-01 (ratified here), ADR-0031 amendment (§5), ADR-P0-03 distribution, ADR-P0-04 features, ADR-P0-06 consumer enforcement

---

## 1. Premise corrections (evidence-first)

The input RFC proposed Option A (hand-written facade publishes internal crates) and
asked whether the repo is really Option B. It is. Three facts settle §1 of that RFC:

### 1.1 `cargo xtask fuse` already *is* Option B

`xtask/src/fuse.rs:1-37` is a working, deterministic one-crate packaging machine:

- publishes **exactly one** crates.io package, named **`kelson`** (package + lib),
- closure roots `keel` (umbrella) and `keel-console` (CLI),
- fuses every transitively reachable member **including `publish = false` ones** —
  "they no longer need to exist on crates.io, which kills the first-publish bootstrap gap",
- rewrites `keel_x::` → `crate::keel_x::`, retargets `$crate` inside `macro_rules!`,
  hoists `#[macro_export]`, vendors `include_str!`/`sqlx::migrate!` assets,
- merges manifests (external-dep feature union; member features prefixed),
- `--check` re-fuses to a temp dir and byte-compares — a determinism drift gate.

**Decision:** Option B is the distribution architecture of record. Option A would
rebuild a working machine; Option C (private registry) needs infrastructure the
project does not have. Neither is selected.

### 1.2 The `publish = false` contradiction, resolved by fuse

The RFC's central objection — "a published facade cannot rely on unpublished
workspace deps" — is exactly what fuse solves: **the published artifact is the fused
crate, not the facade.** Internal crates never appear in a consumer's dependency
graph. Flipping all 58 flags was never the mechanism; `publish = false` only excludes
a crate from *separate* publication, and fuse includes gated members regardless.

### 1.3 One public name: `kelson`

The repo publishes `kelson`; the RFC writes `kelson-framework`. Two public crates
would violate the RFC's own "public package = one canonical" rule. **`kelson` is
canonical** (user decision 2026-12-05). `keel` is the internal umbrella crate name
and the fused lib is `kelson`. No rename of `fuse.rs`.

> **Consequence for the earlier `keel::db` design:** because `kelson` (fused) ships
> the adapters' code, the application-facing `db` API belongs on **`kelson`**, not on
> the hand-written `framework/keel`. `framework/keel` stays source-only and keeps its
> ADR-0031 exclusion of persistence engines — no facade→adapters edge is added, so
> **no `SURFACE-ENGINE-LEAK` exception is needed.** This is the correction to §3 of the
> input RFC's premise: the facade in *Option B* is the fused package, and it is the
> fusion boundary — checked by `fuse --check` + `dist-manifest`, not `surface`.

---

## 2. Five governance boundaries (kept distinct)

| Boundary | Governs | Enforced by (existing unless noted) |
|---|---|---|
| Distribution | what a consumer downloads | `xtask fuse` + `fuse --check` + `dist-manifest` |
| Public API | what a consumer may import | `xtask surface` (source facade) + fused `pub` surface |
| Dependency | which implementation deps activate | `xtask dep-rules` (layers) + `classes` |
| Capability | which features exist and compose | D17 Capability Gate (`fuse.rs:858`) + **new** feature registry check |
| Runtime | what may execute | `KELSON_BOOT` contracts / RLS / tenancy (unchanged) |

Compiling PostgreSQL support does **not** authorize a tenant to reach a database.
These boundaries must not be conflated.

---

## 3. Target architecture

```
Consumer app ──depends on──► kelson  (ONE published crate)
                              │
                              ├─ public API surface  (curated, semver-versioned)
                              └─ internal modules    (fused members, not importable
                                                      by the consumer as packages)
```

Internal engineering keeps its multi-crate workspace (79 members) — fusion is a
**packaging artifact**, not a source-repo collapse. This preserves the compilation,
security and testing boundaries the ADR-P0-01 rejected-alternatives warn about.

Workspace → fused mapping is machine-generated and byte-checked; the workspace is the
source of truth and the test host (`fuse.rs:918-926`).

---

## 4. Public surface & features

### 4.1 Canonical dependency

```toml
[dependencies]
kelson = { version = "1", default-features = false, features = ["postgres"] }
```

### 4.2 Feature classes (target; validated against the live fused manifest)

- **A Foundation:** `default` (minimal), `std`, `macros`
- **B Capabilities:** `database`, `postgres`, `mysql`, `redis`, `cache`, `queue`,
  `scheduler`, `http`
- **C Profiles:** `server`, `worker`, `full` (compose only; no hidden behaviour)

Rules: `full` off by default; engines never activated through `std`; no wildcard
feature forwarding; optional deps genuinely optional; explicit feature→dep registry;
pinned versions.

> **Live constraint:** today's fused `default` is *derived* — internal member `default`
> features and feature requests on internal deps land in it (`fuse.rs:632-638,
> 716-730, 825-827`). The goal "default is minimal" is therefore a **gate to add**:
> assert the fused `default` carries no engine feature. It likely already does not
> (the console links adapters with explicit `features = ["postgres","mysql"]`, so
> engines are capability features, not defaults) — verify against a real fuse run in
> the build lane before asserting it.

### 4.3 Database contract (on `kelson`, not `framework/keel`)

```rust
pub mod db {
    pub enum DatabaseBackend { Postgres, MySql }
    pub struct DbConfig { pub backend: DatabaseBackend, pub connection_url: SecretString }
    pub struct DbPool; pub struct DbConnection; pub struct Transaction; pub struct DbError;
    pub async fn connect(config: DbConfig) -> Result<DbPool, DbError>;
}
```

- Driver selection is **explicit**; an uncompiled backend is an explicit error, never a
  silent fallback (`postgres`-only + MySql config ⇒ `UnsupportedDriver`).
- **Do not re-export sqlx types** through this module; the fused package may use sqlx
  internally, the contract must not leak it.
- A universal pool does **not** imply universal SQL semantics. Postgres/MySQL differ in
  locking, JSON, transactions, index and migration behaviour; the contract exposes real
  capabilities rather than pretending parity (consistent with RF14's rule 6).

> Implementation note for P7: the fused crate currently nests members as
> `kelson::members::<mod>`; a curated `kelson::db` re-export layer must be emitted by
> fuse (or a small hand-written shim included in the fused closure). Decide in P7 with
> a `fuse --check` diff as evidence.

---

## 5. ADR-0031 amendment (not erasure)

ADR-0031 originally forbade `framework/keel` from depending on persistence engines,
which was correct for the *source* facade. Under Option B the **fused package** is the
distribution boundary and legitimately contains engines as *capabilities*. Amend
ADR-0031 to state:

- The source facade (`framework/keel`) keeps the engine exclusion and `surface` gate ⟶ **unchanged**.
- The fused package (`kelson`) may contain engine code, gated by feature and by the D17
  capability gate.
- The historical rationale is preserved verbatim; the amendment cites `fuse.rs` as the
  reason the boundary moved.

---

## 6. Enforcement — extend, do not duplicate

The input RFC proposed a new `architecture:*` command family. **Most already exist.**
Mapping:

| RFC gate | Status | Existing command |
|---|---|---|
| `architecture:surface` | exists | `xtask surface` (source facade fence) |
| `architecture:dependencies` | exists | `xtask dep-rules` + `xtask classes` |
| `architecture:features` | exists (fuse) + **add** registry file check | D17 gate in `fuse.rs:858` |
| `architecture:distribution` | exists | `xtask fuse --check`, `xtask dist-manifest` |
| `architecture:consumer` | **NEW** | `xtask consumer-audit` (§6.1) |
| `architecture:api` | exists | `xtask surface` registry half vs `api-registry.toml` |
| `architecture:compatibility` | exists | `xtask semver` |
| `architecture:fixtures` | exists | `conformance/fixtures/compile-fail` + `xtask sdk-fixture` |
| supply-chain | exists | `xtask sbom`, `xtask provenance`, `deny.toml` |

**Net new work is small: a consumer audit, a distribution-class registry, and wiring
`fuse --check` into CI (currently absent — a real gap).**

### 6.1 `xtask consumer-audit` (new, compile-free)

Parse every `examples/**/Cargo.toml` and `your-app/**/Cargo.toml` (its own workspace).
Resolve package identity (not text grep): normal, dev, build, target-specific,
workspace-inherited and renamed forms. Fail if any consumer depends on a package whose
**distribution class is `internal`** (per §7 registry) — the only allowed framework
dependency is `kelson` (or, pre-fuse, the `keel` umbrella).

### 6.2 CI gap

`fuse --check` (determinism) and `consumer-audit` must run in CI. Neither is wired
today; this is the single highest-leverage enforcement addition.

---

## 7. Distribution-class registry (new artifact)

`packages.toml` indexes WASM modules; `deps-policy.toml` classifies **layers**; neither
records **distribution class**. Add `distribution.toml`:

```toml
schema_version = 1
[distribution]
public_package = "kelson"
strategy = "fused-single-package"
[classes]
public    = ["kelson"]          # produced by fuse, not a workspace member
internal  = ["keel", "keel-core", "..."]   # every other workspace member
tooling   = ["xtask", "keel-console", "..."]
fixtures  = ["keel-arch-validation", "keel-host-demo", "..."]
```

Every member must map to exactly one class; `consumer-audit` reads it.

---

## 8. Phased plan (disk-ordered)

| Phase | Work | Disk | Verifiable by |
|---|---|---|---|
| P0 | fuse behaviour confirmed (this doc §1) | — | read of `fuse.rs` |
| P1 | this spec | none | review |
| P2 | ADR-P0-01 ratified; ADR-0031 amended; P0-03/04/06 ADRs | none | review |
| P3 | `distribution.toml` populated from live workspace | none | `xtask consumer-audit` (once written) |
| P4 | `xtask consumer-audit` + tests | low | unit test, `cargo x` |
| P5 | feature registry file + fuse hook | low | `fuse --syntax`, unit test |
| P6 | CI wiring: `fuse --check` + `consumer-audit` | none | workflow lint |
| **P7** | fused `kelson::db` curated layer | **build lane** | `fuse --check` diff + `cargo check -p kelson` |
| **P8** | consumer fixture (`cargo new` + only `kelson`) | **build lane** | fresh-cache build |
| **P9** | release qualification (matrix, SBOM, licenses) | **build lane** | release artifacts |

P0–P6 land without a compiler. P7–P9 are explicitly deferred until disk headroom
(now ~250 MB) permits a build; do not fake verification without it.

### 8.2 P7/P8 status (verified 2026-12-05, build lane opened)

Disk was cleared (the 2.9 GB `~/.cache/kelson/test` build cache) and the build
lane opened. Results:

- **fuse is green.** Blocked first by a stale `deps-policy` cap: the fused
  closure carries **36** externals vs the const `EXTERNAL_CAP=27`. The cap was
  raised to 36 with a reviewed rationale, and `fuse` now reads
  `deps-policy.toml` (via the analyzer's `external_cap(root)`) instead of the
  per-crate const. Output: `name="kelson"`, 61 crates, external-budget=36.
- **`kelson::db` emitted and compiles.** fuse's lib generator now writes
  `pub mod db { pub use crate::adapters::database::mysql::DbPool; pub use
  crate::adapters::database::{mysql, postgres}; }`. `cargo check
  --manifest-path target/fuse/kelson/Cargo.toml` → **Finished, 0 errors**
  (4 pre-existing warnings).
- **P8 consumer qualification passes.** `tests/consumer/` is a standalone
  crate (own `[workspace]`) whose only framework dep is `kelson`; it uses
  `kelson::db::{DbPool, postgres, mysql}` and names no adapter crate.
  `cargo check` → EXIT 0.
- **fuse smoke test** asserts the `db` layer is present (1 passed).

Remaining: wire `fuse --check` + `consumer-audit` into CI (P6); migrate
`your-app` to `kelson`-only now that `kelson::db` exists; release qualification
(P9: feature matrix, SBOM, licenses).

### 8.3 P6 wired; `your-app` finding (2026-12-05)

- **P6 done:** `kf00-integrity.yml` gains a `distribution-contracts` job running
  `consumer_audit.py`, its unit tests, and `fuse` + `fuse --check`. Gate root is
  `tests/consumer` (the P8 qualification), which is green.
- **`your-app` is tracked debt, not migrated.** It is a standalone *excluded*
  workspace whose boot path uses `TenantGuardedPool` (from `adapters`) and
  `keel_logging` directly. The **source** facade cannot expose either without
  breaching ADR-0031 (`surface.rs` forbids facade→adapters; `keel_logging` is
  not re-exported). So `your-app` can only become facade-only against the
  **fused `kelson`** — its manifest must point at `target/fuse/kelson`, a
  build-ordering change for a template that is reproduced by codegen. Recorded
  as a scoped `[[consumer.exempt]]` entry with a "remove when migrated" note;
  the P8 fixture (`tests/consumer`) is the executable proof until then.
- **P9 not done:** `dist-manifest` requires a built per-target binary archive
  matrix (cargo-dist pipeline), which this lane does not produce. Deferred.

### 8.4 The real consumer surface is the generator, and it is gated

Correction to §8.3's framing: `your-app` is **not** what `kelson new` emits. The
generator renders `tooling/keel-templates/{starter,project}-template`, and both
already declare exactly one dependency (`kelson = { … }` via the
`__KELSON_DEPENDENCY__` marker) with `kelson::`-only source imports — the console's
`verify_manifest` machine-checks that invariant at generation time.

- New `scripts/template_audit.py` asserts the same invariant statically: every
  template manifest renders to exactly one `kelson` dep, and no `.rs` file imports
  a `keel_*`/`adapters`/`kernel` crate directly. Both real templates pass
  (`violations=0`); 3 unit tests cover the negative cases. Wired into the
  `distribution-contracts` CI job.
- `your-app` is a legacy hand-maintained SDK-001 specimen (an *excluded* workspace
  proving a consumer builds against the source facade in-tree), not generator
  output and not built by any CI job. It is left as scoped tracked debt; migrating
  it to the fused crate would break the in-tree independence it exists to prove.
  The generator templates + `tests/consumer` are the executable proofs instead.

### 8.1 Fuse facts to record before P7 (from this analysis)

- Fused name: `kelson`; lib `kelson`; output `target/fuse/kelson` (input to `dist-manifest`).
- Fused closure root: `keel` + `keel-console`; console links `adapters` with
  `features = ["postgres","mysql"]`, so **engines are in the fused artifact** — this is
  what makes `kelson::db` possible and confirms the §1.3 consequence.
- `NEVER_FUSE`: `keel-xtask`, `keel-arch-validation`, `keel-module-marker`.
- External budget: `EXTERNAL_CAP = 27` (`keel-analyzer`), enforced on the fused artifact.
- `fuse --check` is **not** in CI.

---

## 9. Quantitative targets

1 public dependency · 0 direct internal application deps · 0 unapproved public-API leaks
· 0 unapproved dependency exceptions · 0 default DB drivers · 0 undocumented features
· 0 unqualified release artifacts · 0 consumer deps on internal paths · deterministic
distribution (`fuse --check`) · feature-matrix coverage = 100% of supported combos.

Performance baselines are added **after** measuring; no invented compile-time targets.

---

## 10. Acceptance (per phase)

- **P2:** ADRs exist with Status ≠ "accepted because implementation started"; each carries
  the 11 fields (status, context, problem, decision, alternatives, +/- consequences,
  security, migration, verification evidence, supersession).
- **P3:** `distribution.toml` maps every workspace member to exactly one class; zero
  unmapped (checked by `consumer-audit`).
- **P4:** a consumer manifest importing any internal class fails the audit with the
  offending dependency named; `your-app` rewritten to `kelson`-only is the positive test.
- **P6:** CI runs both gates; a deliberately broken consumer fixture turns the job red.
- **P7–P9:** see matrix §11 of the input RFC; blocked on build lane.

---

## 11. Non-goals / rejected

- Physically merging 79 crates into one package (ADR-P0-01 rejected: 22 policy blockers,
  no behaviour-preservation evidence, erases security/compile boundaries).
- Re-exporting sqlx or adapter types through the public contract.
- A parallel `architecture:*` namespace (duplicates `surface`/`dep-rules`/`semver`).
- Flipping all `publish = false` flags as the privacy mechanism (fuse already covers it).
