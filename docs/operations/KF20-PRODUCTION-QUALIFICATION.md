# KF20 production qualification matrix

Every test must record software commit, migration hashes, DB version, host OS/kernel, clock source, trust-root digests, policy epoch, provider evidence format/version, test topology, fault injection method and raw logs. A passing source guard is only evidence of source structure.

| ID | Scenario | Required outcome | Evidence class |
|---|---|---|---|
| Q-001 | Clean PostgreSQL migration apply/down/reapply on supported major version | Ordered migrations succeed and schema matches contract | Live DB |
| Q-002 | Clean MySQL migration apply, interrupted DDL resume, down/reapply | Delimiter-aware runner preserves compound triggers and resumability | Live DB |
| Q-003 | Two concurrent writes to same host identity epoch | Exactly one CAS transition commits; one immutable event exists | Live DB concurrency |
| Q-004 | Reuse identity operation ID with different payload | Conflict; no state change | Live DB |
| Q-005 | Mutate projection without matching event | Read/issue/admission fail closed | Live DB fault injection |
| Q-006 | Duplicate challenge consumption race | Exactly one receipt is committed | Live DB concurrency |
| Q-007 | Expired, future-dated, wrong nonce, wrong node, wrong epoch | No receipt; challenge remains unusable/expired | Unit + live DB |
| Q-008 | Replay prior valid provider or serving signature | Rejected because challenge is single use | Crypto + live DB |
| Q-009 | Wrong serving key role / revoked key / wrong provider role | Rejected | Crypto |
| Q-010 | Root bytes changed without policy epoch update | Manager refuses challenge/verification/admission | Control + DB |
| Q-011 | Key rotation advances policy epoch | Old receipts become inadmissible; fresh proofs succeed | Multi-host |
| Q-012 | Host mapping rebind while live admission lease exists | Rebind rejected | Live DB |
| Q-013 | Host mapping rebind after drain + lease expiry | Epoch increments; previous challenge/receipt invalid | Live DB |
| Q-014 | Stale runtime measurement / bundle digest | Rejected against policy and/or admission receipt | Crypto + live DB |
| Q-015 | `hardware_backed=true` from host without broker proof | Rejected; host claim alone is not trusted | Crypto/provider |
| Q-016 | Native TPM quote / cloud identity provider proof | Provider adapter validates chain, nonce, audience, freshness and measurements | Provider lab |
| Q-017 | Node restart with same identity and new process incarnation | New challenge and attestation required for new incarnation | Multi-host |
| Q-018 | Clock skew at and beyond policy boundary | Inside allowed boundary behaves as specified; outside fails closed | Fault injection |
| Q-019 | Database primary failover during challenge commit/receipt commit | Uncertain outcomes reconcile without duplicate consumption | DB failover |
| Q-020 | Network partition between serving host and DB | Host closes ingress by local deadline; no stale renewals | Multi-host |
| Q-021 | Stale node with cached receipt after policy/identity change | Admission denied | Multi-host |
| Q-022 | KF17 activation cutover with one enrolled untrusted node | Commit rejected | Live DB |
| Q-023 | KF17 activation cutover after all nodes drained/retired and leases expired | Commit only after barrier conditions pass | Live DB |
| Q-024 | MySQL migration runner processes all Kf20 compound triggers | Each trigger is one statement; internal semicolons remain | Unit + live DB |
| Q-025 | Legacy bridge binary attempts activation in default build | Feature not available; explicit migration binary remains isolated | Build/CI |

## Local commands

```bash
python3 scripts/kf20_source_guard.py
python3 scripts/kf19_source_guard.py
python3 scripts/kf18_source_guard.py
cargo fmt --all -- --check
cargo check --locked -p eghil-contracts -p eghil-integrity -p eghil-runtime-control --features eghil-runtime-control/fleet-trust-enforcement
cargo test --locked -p eghil-contracts
cargo test --locked -p eghil-runtime-control --features fleet-trust-enforcement
cargo check --locked -p adapters --features postgres
cargo check --locked -p adapters --features mysql
cargo clippy --locked -p adapters --features postgres -- -D warnings
cargo clippy --locked -p adapters --features mysql -- -D warnings
```

Live database tests are intentionally ignored by default. The KF20 CI workflow provisions disposable PostgreSQL 16 and MySQL 8 service databases, applies the complete migration chain with an administrative test principal, and then runs the single-use challenge/concurrent receipt tests with separate `eghil_platform` and `eghil_trust_verifier` credentials. For a local run, set `KF20_RUN_DB_TESTS=1` and provide `KF20_MIGRATIONS_POSTGRES_URL`, `DATABASE_URL`, `KF20_TRUST_DATABASE_URL`, `KF20_MIGRATIONS_MYSQL_URL`, `MYSQL_URL`, and `KF20_TRUST_MYSQL_URL`. Do not mark the platform production-qualified until Q-001 through Q-025 have signed evidence and the provider adapter has real device/cloud evidence, not a synthetic test statement.


**Challenge snapshot invariant:** every single-use challenge stores the exact policy epoch, serving-host trust-root digest, identity-provider trust-root digest, and host-identity mapping epoch present at issuance. A key/policy rotation or identity remap invalidates all outstanding challenges; the control plane and final database consume transaction both enforce this.

## Reproducible qualification entry point

Run `bash scripts/kf20_qualification.sh` from any workstation with the workspace's pinned Rust 1.92.0 toolchain. The script runs KF18/KF19/KF20 source guards, formatting, feature-specific compilation, targeted contract/control tests and Clippy. Set `KF20_RUN_DB_TESTS=1`, `DATABASE_URL` (PostgreSQL) and `MYSQL_URL` (MySQL) to run the ignored live database tests after the full migration chain is applied to isolated test databases. The CI workflow `.github/workflows/kf20-production-qualification.yml` runs source, native Rust, disposable PostgreSQL/MySQL migration/ledger tests and Clippy. It does not claim production cloud/TPM, HSM/KMS or multi-host failure qualification.

A CI pass is a build/test milestone, not production authorization. Q-001 through Q-025 require retained live evidence and an approval record for each supported topology.
