---
doc_id: EGHIL-SUB-002
title: Kernel and Foundation Subsystem
document_type: subsystem
domain: subsystem

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - architecture
  - security

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0029
  - ADR-0051
related_specs: []
related_packages:
  - kernel
  - eghil-core
related_requirements:
  - REQ-0001
  - REQ-0006
related_tests: []
related_evidence:
  - docs/architecture/foundation/v1/ERROR_CONTRACT.md
  - docs/architecture/foundation/v1/TYPE_OWNERSHIP.md
  - docs/architecture/foundation/v1/CLOCK_DEADLINE_BUDGET.md
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Kernel and Foundation Subsystem

The lowest layer of EGHIL: the types everything else shares, and the error,
time, identity and lifecycle contracts other crates build against.

**Implementation status: `SOURCE_PRESENT`.** 56 files, 4,023 lines, 75 `#[test]`
functions. Nothing has been built or run at a recorded commit.

## 1. Executive summary

`crates/kernel` is the stable foundation. It defines the error taxonomy, the
clock and deadline abstractions, cancellation, identity and delegation
primitives, canonical serialisation and content digests, resource budgets and
lifecycle states. Four external dependencies — `serde`, `thiserror`, `time`,
`uuid` — and nothing else.

The design intent is that the kernel is *narrow*. Everything that touches I/O,
async, a database or a network lives above it. That constraint is what makes the
kernel reusable and auditable.

## 2. Purpose

Provide a dependency-light core such that:

- every other crate can share one error taxonomy and one notion of time;
- the kernel can be depended on without pulling in an async runtime or a
  database driver;
- decisions about cancellation, deadlines and resource limits are made once,
  not per subsystem.

## 3. Scope

In scope: shared types, error contracts, clock and deadline semantics,
cancellation tokens, lifecycle states, identity and delegation primitives,
revision/version types, resource budgets, canonical serialisation.

## 4. Non-goals

- **No I/O.** No database, HTTP, filesystem, network.
- **No async runtime.** `ADR-0051` states the kernel stays async-free; the
  `deps-policy.toml` comment for `crates/application` records that the engine is
  "the lowest layer allowed to await".
- **No policy decisions.** It defines `Retryability`; it does not decide a retry
  policy. It defines `ResourceKind`; it does not enforce a budget.
- **No concrete identity provider.** It defines traits; providers live in
  `eghil-identity`.

## 5. Component model

Fourteen modules, from `crates/kernel/src/lib.rs`:

| Module | Responsibility |
|---|---|
| `error` | `AppError`, `ErrorCategory`, `PublicError`, `Retryability`, `Severity` |
| `clock` | `Clock`, `SystemClock`, `MonotonicInstant` |
| `deadline` | `Deadline` |
| `cancellation` | `CancellationToken` |
| `lifecycle` | Lifecycle states consumed by the host and engine |
| `identity` | Principal and authentication primitives |
| `agent` | `AgentIdentity`, `DelegationGrant`, `DelegationGrantResolver` |
| `domain` | Domain primitives (aggregates, value objects) |
| `data` | Shared data abstractions |
| `digest` | `CanonicalSerialize`, `ContentDigest` |
| `extension` | Extension boundary types |
| `infra` | Infrastructure contracts |
| `limits` | `ResourceBudget`, `ResourceKind` |
| `version` | `SemVer`, `ConfigRevision`, `FeatureRevision`, `AuthorizationRevision` |

## 6. Dependency model

From `crates/kernel/Cargo.toml`: externals are `serde`, `thiserror`, `time`,
`uuid`. `deps-policy.toml` declares `crates/kernel` class `foundation` with
`platform = []` — the kernel depends on no other workspace package.

Direction: **everything may depend on the kernel; the kernel depends on nothing
in the workspace.** That is enforced by `cargo xtask dep-rules` and stated as
gate `ARCH-001` in `conformance/acceptance-matrix.csv` — subject to that file's
own evidence gap (see `docs/quality/README.md`).

## 7. Error contract

The taxonomy is `AppError` with `ErrorCategory`, `PublicError`, `Retryability`
and `Severity`. The intent is that an error crossing a trust boundary can be
projected to a `PublicError` that leaks no internal detail.

See `docs/architecture/foundation/v1/ERROR_CONTRACT.md` and
`docs/architecture/foundation/v1/error-code-registry.csv` for the existing
registry — both predate the documentation standard and are retained as-is.

**Not established:** that every error path in every subsystem actually projects
to a `PublicError` before reaching a client. That is a per-subsystem audit.

## 8. Time and deadlines

`Clock` is injected rather than read from the environment, so tests can control
time. `MonotonicInstant` separates monotonic from wall-clock reasoning —
important because a system clock that jumps must not extend a lease.

`Deadline` composes with `CancellationToken`: work is bounded by both a duration
and a cancellation signal.

See `docs/architecture/foundation/v1/CLOCK_DEADLINE_BUDGET.md`.

## 9. Cancellation

`CancellationToken` is the cooperative stop signal. Its contract — that a token
is checked at await points and that dropping a future is not the same as
cancelling — is what makes graceful drain possible. It is the kernel type the
drain ceiling in `crates/application/src/lifecycle/contract.rs` builds on.

## 10. Limits

`ResourceBudget` and `ResourceKind` name what can be limited. The kernel
declares the vocabulary; enforcement is the consumer's job. A budget that no
subsystem reads is a type, not a control.

## 11. Unsafe code

`Cargo.toml` sets `[workspace.lints.rust] unsafe_code = "forbid"` (cited as
`ADR-0029`). A member opts in with `[lints] workspace = true`; the four crates
with reviewed `unsafe` sites declare their exemption by hand because cargo
refuses an inherited `forbid` plus an override.

`conformance/unsafe-inventory.toml` is the reviewed register, and
`cargo xtask unsafe-inventory` is the check (`UNSAFE-LINT-WIRING`). The
*inventory* is present. **Whether the check has been run at this commit is
`NOT_RUN`.**

## 12. Testing

75 `#[test]` functions exist across 56 files. They are `SOURCE_PRESENT`.

What is not established:

- that they compile;
- that they pass;
- that they cover the error-projection claim in §7;
- that they cover clock skew or deadline expiry under load.

## 13. Known limitations

1. The kernel's advisory registers
   (`docs/architecture/foundation/v1/*`) predate the documentation standard and
   carry no metadata or owner.
2. `Retryability` is a classification, not a policy engine. No subsystem is
   required to consult it.
3. The relationship between `crates/kernel` and the older
   `platform/eghil-core` alias is a migration state. `Cargo.toml` maps
   `eghil-foundation = { package = "eghil-core", ... }`, so both names exist.

## 14. Open risks

| Risk | Severity | Note |
|---|---|---|
| No owner assigned to `crates/kernel` | High | Blocks ratification of any kernel constraint |
| `ADR-0051` (kernel stays async-free) has no document | High | The constraint is a comment in `Cargo.toml` |
| Kernel test suite never run | High | 75 tests, zero recorded results |

## 15. Implementation references

| Path | What |
|---|---|
| `crates/kernel/src/lib.rs` | The 14 public modules and re-exports |
| `crates/kernel/Cargo.toml` | Dependencies and lint inheritance |
| `deps-policy.toml` | `[allow."kernel"]` class and external list |
| `docs/architecture/foundation/v1/` | Pre-standard error, type, clock registers |
| `conformance/unsafe-inventory.toml` | Reviewed unsafe register |

## 16. Acceptance criteria for raising status

To move beyond `SOURCE_PRESENT`:

- [ ] `cargo check -p kernel` succeeds at a named commit, log retained
- [ ] `cargo test -p kernel` passes, count recorded
- [ ] `cargo xtask dep-rules` passes, proving the dependency direction in §6
- [ ] `cargo xtask unsafe-inventory` passes, proving §11
- [ ] An owner is assigned and accepts §2–§4

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from source at commit `7bf91e3`; status SOURCE_PRESENT |
