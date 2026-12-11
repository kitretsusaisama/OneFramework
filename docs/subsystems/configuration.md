---
doc_id: EGHIL-SUB-007
title: Configuration Subsystem
document_type: subsystem
domain: subsystem

status: DRAFT
version: 1.0.0

owner: UNASSIGNED
reviewers: []

audience:
  - engineering
  - operations
  - external-developer

classification: internal

created: 2026-12-08
updated: 2026-12-08

source_commit: 7bf91e31dd82863879ab92c1285c0225a991fd0d

related_adrs:
  - ADR-0009
related_specs: []
related_packages:
  - eghil-configuration
related_requirements: []
related_tests: []
related_evidence:
  - config/dev.toml
  - config/dev-mysql.toml
related_releases: []

implementation_status: SOURCE_PRESENT
review_cycle: on-change
---

# Configuration Subsystem

How a EGHIL process is configured, and what happens when it is configured
wrong.

**Implementation status: `SOURCE_PRESENT`.** `platform/eghil-configuration` is
5,547 lines with 90 `#[test]` functions. Two checked-in profiles exist:
`config/dev.toml` and `config/dev-mysql.toml`.

## 1. Executive summary

Configuration is the surface an operator touches, and therefore the surface a
misconfiguration arrives through. The subsystem parses typed configuration,
resolves precedence, and must — for anything security-relevant — **fail closed**
rather than silently defaulting to something permissive.

## 2. Checked-in profiles

| File | Purpose |
|---|---|
| `config/dev.toml` | Development profile, PostgreSQL |
| `config/dev-mysql.toml` | Development profile, MySQL |

Both are development profiles. **No production profile is checked in**, which is
correct: production configuration is deployment-specific and must not live in
the repository. It also means there is no checked-in example of a production
configuration, so an operator has nothing to copy.

## 3. Precedence

The subsystem resolves configuration from a file and its environment. The
principle that matters: an environment variable that overrides a file for a
security-relevant setting must be *deliberately* permitted, not accidentally
wins.

**Not established:** the exact precedence order is defined by
`platform/eghil-configuration` and is not documented in this tree. Reading the
source is currently the only way to know it. That is a documentation gap
recorded in `docs/documentation-audit/documentation-gap-register.csv`.

## 4. Fail-closed requirements

These settings must refuse to start rather than default to something unsafe:

| Setting | Unsafe default | Required behaviour |
|---|---|---|
| Database URL in production | A local connection | Refuse to start |
| TLS mode | `sslmode=prefer` | Require `verify-full` in production |
| Authentication mode | Trust/allow-all | Require a configured verifier |
| Secret source | A checked-in key | Require an external provider |
| Tenant isolation mode | Disabled | Refuse |

`README.md` §KF10 records one concrete instance: the production replay URL "must
use `sslmode=verify-full`", and startup verifies the role's insert/update/delete
path under forced RLS.

**Not established:** that every row above is enforced. Each is a per-setting
audit.

## 5. Secrets

`.gitignore` records: "Secrets: `config/.env` carries a real base64 app key" and
ignores `.env`. That is the right posture — the secret is not committed — but it
also means a fresh clone has no key and will fail to boot until one is
provisioned.

The secret source abstraction is `platform/eghil-contracts/src/secrets.rs`, which
cites `ADR-0039` (no document).

## 6. Failure modes

| Failure | Expected | Verified |
|---|---|---|
| Required key missing | Refuse to start, naming the key | Not established |
| Unknown key present | Refuse (typo protection) or warn | Not established |
| Wrong type | Refuse with the offending key | Likely via typed parsing; not confirmed |
| Secret provider unreachable | Refuse to start | Not established |
| Environment overrides file unsafely | Depends on precedence | Not established |

## 7. Why "not established" appears six times above

Because a configuration subsystem's correctness is almost entirely about
failure behaviour, and failure behaviour requires execution. `eghil-configuration`
has 90 tests; none is recorded as having run. The page states what the code is
*for*; it does not claim the code does it.

## 8. What an operator must do

1. Do not copy `config/dev.toml` to production. It is a development profile.
2. Provision every secret the process requires before starting it; a fresh clone
   has none.
3. Use `sslmode=verify-full` for any production database URL.
4. Grant real permissions — authorization is default-deny, so an empty grant
   table denies everything.
5. Confirm required configuration fails closed by starting once with a key
   missing and observing the refusal.

Step 5 is the only one that turns a claim into a fact.

## 9. Known limitations

1. The precedence order is undocumented.
2. No production profile example exists.
3. `ADR-0009` (development configuration) and `ADR-0039` (secrets) have no
   documents.
4. There is no configuration reference listing every key, type and default.
   `docs/handbook/19-configuration-reference.md` exists and is a narrative
   reference, but it predates this standard and is unverified.

## 10. Open risks

| Risk | Severity |
|---|---|
| A security setting may default permissively | High |
| Precedence undocumented; an operator cannot predict an override | Medium |
| No owner | High |

## 11. Implementation references

| Path | What |
|---|---|
| `platform/eghil-configuration/` | Parser, precedence, typed settings |
| `config/dev.toml` | Development profile (PostgreSQL) |
| `config/dev-mysql.toml` | Development profile (MySQL) |
| `platform/eghil-contracts/src/secrets.rs` | Secret source contract |
| `.gitignore` | Records that `config/.env` holds a real key and is ignored |

## 12. Acceptance criteria

- [ ] Every key, type and default is listed in a configuration reference
- [ ] The precedence order is documented and tested
- [ ] Each fail-closed row in §4 has a test that starts the process wrong and
      observes a refusal
- [ ] A production profile example exists, without secrets
- [ ] An owner assigned

## Revision history

| Date | Version | Change |
|---|---|---|
| 2026-12-08 | 1.0.0 | Authored from source at `7bf91e3` |
