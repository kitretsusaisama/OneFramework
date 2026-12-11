---
doc_id: EGHIL-DX-012
title: Dependency Policy
document_type: governance
domain: developer-experience

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - external-developer

classification: public

created: 2026-12-10
updated: 2026-12-10

source_commit: 4f97196fa90b1cafc3ebcefda0243a5e8a0472ec

related_adrs:
  - ADR-0031
  - ADR-0034
  - ADR-0051
related_specs: []
related_packages:
  - eghil
  - eghil-cli
related_requirements:
  - BR-0001
related_tests: []
related_evidence:
  - deps-policy.toml
  - deps-duplicates.toml
  - deny.toml
  - Cargo.toml
  - Cargo.lock
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Dependency Policy

How an external crate enters this repository, what the budget is, and which
command refuses a violation.

**Authority.** The policy data is `deps-policy.toml` (per-member allow-lists and
the budget), `deps-duplicates.toml` (reviewed duplicate allowlist) and
`deny.toml` (`cargo-deny`: advisories, licences, bans, sources). This page cites
them; it does not restate them as new policy.

## 1. The three files, and what each decides

| File | Question it answers | Enforced by |
|---|---|---|
| `deps-policy.toml` | May this member declare this dependency? | `cargo xtask dep-rules` |
| `deps-duplicates.toml` | Is this duplicated crate version reviewed? | `tools/ci/duplicates-check.sh` (`cargo tree --duplicates`) |
| `deny.toml` | Is this crate licensed, advisory-clean and from an allowed source? | `cargo deny check` |

`deps-policy.toml:1-2` calls itself the "MVVC contract C16 / gate E5" data. The
enforcement half is `xtask/src/main.rs:356-441` (`dep_rules`), which runs the
analyzer, the boot env-var lint, the SQL-tautology scan, the visibility claims
check, the K11 adaptation check, the topology-class check, the dependency-alias
check and the surface check.

## 2. The D-62 external budget

**The rule.** The repository caps how many external crates it may name. There
are two separate reviewed numbers, because they bound two different things
(`deps-policy.toml:18-27`):

| Measure | Value | What it bounds |
|---|---|---|
| `external_cap` | **31** | what the root `[workspace.dependencies]` table may **name** |
| `fused_external_cap` | **36** | what the single shipped fused artifact **links** |

`deps-policy.toml:5-16` records the history and is worth quoting because it
documents a failure mode, not just a number: the cap was 26, raised to 27 by
ADR-0034 when `ring` was promoted to a direct dependency. It then read 27 while
the tree actually named 31, so *the gate had been reporting a violation nobody
actioned* until the reviewed number was corrected to 31.

**Measured in this session.** Parsing `Cargo.toml` `[workspace.dependencies]`
with `tomllib`:

```
workspace.dependencies keys 122
version-pinned externals 31
```

The 31 version-pinned externals are: `aes-gcm`, `anyhow`, `argon2`, `axum`,
`base64`, `clap`, `lettre`, `moka`, `rand`, `redis`, `regex`, `reqwest`, `ring`,
`semver`, `serde`, `serde_json`, `sha1`, `sha2`, `sqlx`, `thiserror`, `time`,
`tokio`, `tokio-stream`, `toml`, `tower`, `tower-http`, `tracing`,
`tracing-subscriber`, `uuid`, `wasmtime`, `zeroize`.

**The budget is exactly full.** 31 named externals against `external_cap = 31`
means the next new external crate requires the same review that raised the cap
to 31 — it cannot be added silently. The remaining 91 keys in
`[workspace.dependencies]` are path-only workspace members, not externals.

This is a **ceiling, not a target**: `deps-policy.toml:14-16` names
`aes-gcm`/`sha1` as reduction candidates.

## 3. Per-member allow-lists

`deps-policy.toml` carries one `[allow."<package>"]` table per workspace member
with two lists:

- `externals` — third-party crates the member may declare;
- `platform` — workspace members it may declare.

**Measured:** 79 allow entries, one per member (`cargo metadata` reports 79
workspace members). A dependency absent from the member's list is a violation,
not a warning.

The facade's entry is the one that matters most for consumers
(`deps-policy.toml:166-180`):

```toml
[allow."eghil"]
member = "framework/eghil"
class = "framework"
externals = ["axum", "serde", "serde_json", "time", "tokio", "tower", "uuid"]
```

`adapters` is deliberately **not** in that `platform` list — the persistence
engine must not be reachable from the facade (`deps-policy.toml:178-180`).

## 4. `clap` — newly admitted, not long-standing

This needs stating precisely, because the obvious reading is wrong.

`clap` **is** permitted for the CLI as of this session, but it was **not**
permitted before it. The record:

| Fact | Status |
|---|---|
| `clap` in root `[workspace.dependencies]` | yes — `Cargo.toml:303`, `clap = { version = "4", features = ["derive"] }` |
| `clap` in `Cargo.lock` | yes — `Cargo.lock:448`, with `clap_builder`, `clap_derive`, `clap_lex` |
| `clap` in `deps-duplicates.toml` | not listed (it is not a duplicated crate) |
| `clap` permitted for `eghil-console` | yes — `deps-policy.toml:265-270` |
| `clap` permitted for `eghil-host-worker` | yes — `deps-policy.toml:688-701` |
| `clap` permitted for `eghil-cli` | **yes, added this session** under DX-001 |
| `clap` declared in `tooling/eghil-cli/Cargo.toml` | **no — not yet** |

The distinction matters for the budget: because `clap` was already named in the
root table and already present in `Cargo.lock` through `eghil-console`, admitting
it to `[allow."eghil-cli"]` **adds no crate to the workspace external closure
and moves neither `external_cap` nor `fused_external_cap`**. It is a policy-data
change, not a dependency addition.

**Measured gap.** `tooling/eghil-cli/Cargo.toml` declares exactly
`eghil-composition`, `eghil-deployment`, `eghil-integrity`, `serde`, `serde_json`,
`sha2`, `toml` — no `clap`. So the policy now permits a parser the CLI does not
yet use. Both halves are true and neither should be described as the other:
the *allow-list* is ready, the *dispatcher* is still the hand-rolled
`args.first()` match, and `cargo xtask dep-rules` shows no violation either way
because a permitted-but-unused dependency is not an error.

## 5. Rule → gate → measured status

| # | Rule | Enforcing command | Status on 2026-12-10 |
|---|---|---|---|
| D1 | Every declared dependency is on its member's allow-list | `cargo xtask dep-rules` | **measured: clean.** `dep-rules: clean`, exit `0` |
| D2 | The facade's direct dependencies are on `[allow."eghil"]` | `cargo xtask surface` | **measured: clean** — `surface: clean (closure and registry)`, exit `0` |
| D3 | No engine or operator internal in the facade closure | `cargo xtask surface` | **measured: clean** (same run) |
| D4 | No member names one package twice via workspace aliases | `cargo xtask dep-rules` (`dep-aliases` line) | **measured: clean** — `dep-aliases: clean (no member names one package twice)` |
| D5 | Every member declares its topology class | `cargo xtask dep-rules` (`classes` line) | **measured: clean** — `classes: clean` |
| D6 | No cross-tenant SQL tautology | `cargo xtask dep-rules` (`sql` line) | **measured: clean** — `sql: clean (no cross-tenant tautology)` |
| D7 | Duplicated crate versions are all reviewed | `tools/ci/duplicates-check.sh` | **not run** — not run in this environment |
| D8 | Licence policy | `cargo deny check licenses` | **measured: `licenses ok`, exit `0`** (cargo-deny 0.19.8, `--offline`). Four `warning[license-not-encountered]` notices for allowances that no crate used (`0BSD`, `MPL-2.0`, `OpenSSL`, `Unicode-DFS-2016`); these are stale allowances, not failures. |
| D9 | The named external count does not exceed the cap | `cargo xtask dep-rules` reading `[policy].external_cap` | **measured: at the cap** — 31 named / `external_cap = 31`; `dep-rules` reports clean, so the gate accepts the current count |

The full measured output of `cargo xtask dep-rules` (eight checks, exit `0`):

```
dep-rules: clean
lint: clean
sql: clean (no cross-tenant tautology)
claims: 25 claim(s): 25 enforced, 0 open; 0 doc reference(s) resolved; every
  enforced check/test exists in the tree (green is the CI run itself);
  1 compliance surface(s) not yet baselined: docs/20-SECURITY-COMPLIANCE.md
api-adaptations: clean
classes: clean
dep-aliases: clean (no member names one package twice)
surface: clean (closure and registry)
```

Note the `api-adaptations: clean` line: it is clean **vacuously**, because the
registry carries no `deprecated` entry and therefore no adaptation rule for the
check to resolve. A clean line and an unexercised check look identical in a job
log, which is why this page states it.

## 6. Supply-chain: `deny.toml`

`deny.toml` is `cargo-deny` configuration for the live workspace. Its
significant content:

| Section | Setting | Line |
|---|---|---|
| `[advisories]` | `yanked = "deny"`; one accepted advisory | `deny.toml:15-32` |
| `[licenses]` | allow-list of 13 licence expressions; `confidence-threshold = 0.93` | `deny.toml:34-65` |
| `[bans]` | `multiple-versions = "warn"`, `wildcards = "deny"`, `allow-wildcard-paths = true` | `deny.toml:67-75` |
| `[sources]` | `unknown-registry = "deny"`, `unknown-git = "deny"`, crates.io index only, `allow-git = []` | `deny.toml:77-81` |

The single accepted advisory is `RUSTSEC-2023-0071` (the `rsa` "Marvin Attack"
timing sidechannel), which arrives transitively through `sqlx-mysql`. The
justification is recorded at `deny.toml:20-31` and states there is no upstream
fix (`patched = []`). This is an *accepted risk with a stated mitigation*, not a
licence to ignore it.

`bans.multiple-versions = "warn"` is why `deps-duplicates.toml` exists: the warn
is promoted to a reviewed allowlist by the duplicates script rather than being
left as noise.

## 7. What is not enforced here

1. **No full `cargo deny` run.** Only the licence half was executed. `cargo deny
   check advisories`, `check bans` and `check sources` were **not** run, so no
   claim is made about advisories, wildcards or git sources.
2. **The duplicates gate was not run.** `deps-duplicates.toml` lists **34**
   reviewed duplicates (measured by parsing the file with `tomllib`); whether
   the lockfile still matches that list is unverified.
3. **`cargo xtask publish --dry-run` reports 67 publishable members, 12 gated**
   (`publish = false`: `eghil-arch-validation`, `eghil-audit`, `eghil-contract`,
   `eghil-host-demo`, `eghil-module-marker`, `eghil-repo-appointments`,
   `eghil-repo-consents`, `eghil-repo-oauth2`, `eghil-repo-orders`, `eghil-sdk`,
   `eghil-wasm`, `xtask`). Nothing was published; there is no registry presence.

## 8. Acceptance criteria

- [ ] `cargo xtask dep-rules` runs to completion and its exit code is recorded
      for all eight of its checks
- [ ] `cargo deny check advisories`, `check bans` and `check sources` are run at
      a named commit and their results recorded
- [ ] The duplicates script is run and the allowlist is confirmed current
- [ ] `clap` is declared in `tooling/eghil-cli/Cargo.toml`, closing the gap in §4
- [ ] The external count is reduced below 31 (candidates: `aes-gcm`, `sha1`)
- [ ] An owner is assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-10 | 1.0.0 | Authored against `4f97196`; budget and allow-lists measured in-session, supply-chain gates recorded as not run |
