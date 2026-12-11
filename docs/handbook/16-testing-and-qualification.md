# 16. Testing, conformance and qualification

## 16.1 Evidence levels

Use these evidence labels precisely:

| Label | Meaning | What it does not prove |
|---|---|---|
| `SOURCE_PRESENT` | Code, config, schema or test exists in the checkout | It compiles or runs |
| `STATIC_PASS` | Static checker found the expected source/manifest structure | Runtime semantics, race freedom or correctness |
| `UNIT_PASS` | Executed unit tests passed under a named toolchain | Database, network, concurrency or production behavior |
| `INTEGRATION_PASS` | Real integrated dependencies were exercised | Fleet scale, hardware or long-duration reliability |
| `CHAOS_PASS` | Defined fault-injection scenarios passed | All possible failures |
| `PERFORMANCE_PASS` | Workload and environment passed stated thresholds | Different hardware/workload/traffic profile |
| `PRODUCTION_QUALIFIED` | Required release, security, operational and independent evidence has been reviewed and accepted | Permanent correctness after source/config changes |
| `NOT_RUN` | Test/evidence was not executed | A pass |
| `BLOCKED` | A prerequisite or finding prevents qualification | An acceptable degraded success |

Every result should record source revision/digest, toolchain, command, environment, dependencies/versions, result and artifact digest.

## 16.2 Current preflight results

The documentation snapshot was checked on 28 November 2026:

| Gate | Result | Details |
|---|---|---|
| KF-00 repository integrity | **PASS** | 79 workspace members; 100 parsed non-template manifests; zero blockers; source fingerprint generated |
| KF-00 environment warnings | **WARNING** | No Git metadata, Cargo or rustc available; therefore no commit binding or Rust compiler evidence |
| KF-01 architecture governance | **BLOCKED** | 22 dependency-policy blockers and 181 warnings; 723 dependency edges detected (340 internal, 383 external); 0% accountable owner coverage and 0% approved canonicality coverage |
| Cargo check/test/clippy | **NOT_RUN** | Rust toolchain unavailable |
| PostgreSQL/MySQL integration | **NOT_RUN** | Database services and clients not available in this execution environment |
| Production HSM/KMS/physical TPM | **NOT_RUN** | No production key hardware/provider connected |

KF-00 PASS only means the current repository structure passed the repository-integrity checks. It does not mean the workspace builds. KF-01 BLOCKED means architecture policy and ownership decisions still require review; it is not a compile error.

### Two of those rows no longer hold (DX-0 re-measurement, 2026-12-10)

The table above is preserved as the November record. Two of its environment
constraints have since been lifted on the machine the DX-0 baseline ran on, and a
reader who takes the table as current would be misled in the optimistic
direction — the opposite of the usual failure, but still wrong:

| November row | Re-measured at `4f97196` |
|---|---|
| "No Git metadata … no commit binding" | **Git metadata is present.** `git rev-parse` resolves and HEAD is `4f97196`. |
| "Cargo check/test/clippy `NOT_RUN` — Rust toolchain unavailable" | **The toolchain is present** (rustc 1.92.0) and three narrow runs completed, recorded in `docs/engineering/dx-001/07-testing-evidence.md`: `cargo check -p kelson-cli` → exit 0; `cargo test -p kelson-cli` → 20 passed, 0 failed; `cargo metadata --locked --no-deps` → exit 0. |

That is **not** a workspace qualification. `cargo check --workspace`,
`cargo test --workspace` and `cargo clippy --workspace` were still not run, the
database and hardware rows are unchanged, and this table is a snapshot rather
than a live result. The current answer is `python tools/dx001/test_receipts.py
--show`, which lists the lane receipts with their own exit codes — at the time
of writing `L-FACADE` is `PASS` and `L-CLI` is `FAIL` (a real failure, recorded
as one). Read that command's output, not this page, before citing a lane.

The remaining KF-00/KF-01 rows are unaffected: KF-01 is still **BLOCKED**, and
nothing here approves an architecture-policy decision.

## 16.2.1 The acceptance register was corrected on 2026-12-10

`conformance/acceptance-matrix.csv` was previously 69/69 `PASSED`. 21 of those
rows cited an `Evidence-ID` (`plan.json`, `activation.json`, `http.json`,
`rls-tenancy.json`, `observability.json`, `wasm-ext.json`) that resolved to
nothing on disk. They are now `NOT RUN` with an `Owner-Task`, and
`python tools/dx001/gate_evidence.py` exits 0 at 48 `PASSED` / 21 `NOT RUN`.
Treat a `PASSED` row as meaning "an artifact exists at the cited path", which is
what the gate checks — not that its criterion was re-executed.

## 16.3 Recommended local verification

```bash
# Structural preflight
python scripts/kf00_repo_audit.py --report target/kf00/repository-audit.json
python scripts/kf01_architecture_guard.py --report target/kf01/architecture-report.json --dot target/kf01/dependency-graph.dot

# Python regression suites
python -m unittest discover -s scripts/tests -v
python -m pytest -q scripts/tests

# Cargo gates after preflight and toolchain setup
cargo metadata --locked --format-version 1
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

Use package-specific commands while iterating, but do not replace workspace gates for release qualification. Feature-specific paths must be tested both with and without the feature where feature isolation matters.

## 16.4 Test layers

- **Unit:** deterministic domain logic, parsers, contracts, state transitions and cryptographic wrappers.
- **Contract:** provider implementations satisfy the same interface behavior, timeout and error semantics.
- **Adapter integration:** live database, Redis, object storage, mail and external provider behavior.
- **Migration:** clean install, upgrade from supported versions, rollback/recovery and dialect parity.
- **End-to-end:** real request → identity → policy → operation → persistence → asynchronous event → user-visible outcome.
- **Security:** BOLA/BFLA, cross-tenant, replay, privilege escalation, malformed manifest, import abuse, SSRF, key/cert revocation and secret-redaction tests.
- **Failure injection:** crash before/after commit, process restart, lost lease, partial provider response, network partition, queue redelivery and uncertain commit.
- **Concurrency:** duplicate request/grant, lock ordering, concurrent rotation/revocation, overlapping activation and multi-controller fencing.
- **Load/performance:** bounded latency, memory, queue growth, telemetry backpressure and graceful rejection at saturation.
- **Hardware/provider:** physical TPM/HSM/KMS/Vault/network gateway and operating-system-specific execution evidence.

## 16.5 Correctness assertions to test

### Database and messaging

- Mutation and outbox insert share a transaction.
- Grant consumption and its mandatory `AuthorizationConsumed` audit share a transaction.
- One-time challenges/JTIs/grants cannot be consumed twice.
- Unknown/expired/revoked identity records fail closed.
- Tenant role and database principal cannot be confused through pool reuse.
- Ordered inbox cursors do not skip or reorder committed aggregate events.
- Uncertain commit recovery accepts only an exact-intent retry.

### Jobs and workflows

- A worker cannot commit after losing its fence.
- Duplicate deliveries are idempotent.
- Workflow version is pinned.
- Checkpoint and next-step eligibility are atomic.
- Compensation is durable, ordered and separately authorized.
- Operator recovery is authenticated, approved where required and fenced.

### Runtime and release

- A request pins one generation for its lifetime.
- Activation epoch never moves backward.
- A stale node cannot reactivate retired legacy state.
- Artifact digest/signature/provenance/compatibility all match.
- Failed decryption or verification never falls back to plaintext in staging/production.

## 16.6 CI is a specification, not a result

The workflows under `.github/workflows/` define what CI is intended to run. A YAML parser pass only validates workflow syntax/structure. It is not proof that a GitHub Actions run passed. Retain actual CI run URLs/logs and artifacts for release acceptance.

## 16.7 Conformance and architecture checks

The repository contains `conformance/acceptance-matrix.csv`, `conformance/threat-control-test-map.csv`, dependency and rename inventories, package ownership registers, and `automation/keel-analyzer`. Treat the analyzer's current output as the authority for topology-class findings. Do not silently edit expected values in a guard to make it pass; update policy and architecture decisions with ownership and approval evidence.

## 16.8 Documentation validation

For documentation-only changes:

- verify all relative links resolve;
- verify package names and feature flags against manifests;
- verify sample configuration keys against typed configuration;
- check all commands against the actual CLI dispatch or script;
- label examples that use in-memory fakes;
- make status consistent with the latest implementation report;
- run Markdown lint/link checks if available;
- record checks as documentation checks, not runtime qualification.
