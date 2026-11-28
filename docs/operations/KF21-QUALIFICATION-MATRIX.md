# KF21 Qualification Matrix

KF21 source implementation is not equivalent to production acceptance. Every runtime row below requires recorded evidence from the target provider, key service and database topology.

| ID | Qualification | Evidence required | Current status |
|---|---|---|---|
| KF21-S01 | Source guard | `python scripts/kf21_source_guard.py` | Implemented; local result recorded in report |
| KF21-S02 | KF20/KF19/KF18 regression guards | All predecessor guards | Implemented; local result recorded in report |
| KF21-S03 | Rust formatting | `cargo fmt --all -- --check` | Not run in current environment |
| KF21-S04 | Contracts compile/tests | locked Cargo check/test | Not run in current environment |
| KF21-S05 | Runtime broker compile/tests | `fleet-attestation-broker` feature | Not run in current environment |
| KF21-S06 | PostgreSQL adapter compile | adapter all-target check | Not run in current environment |
| KF21-S07 | MySQL adapter compile | adapter all-target check | Not run in current environment |
| KF21-S08 | Clippy | control-plane and both adapters, warnings denied | Not run in current environment |
| KF21-S08A | Dependency/public API integrity | Tokio timeout dependency feature and contracts crate-root exports | Source guard; compilation pending |
| KF21-S08B | Deadline and clock regression | Late provider/signer response and clock rollback are rejected | Tests authored; not executed here |
| KF21-S09 | PostgreSQL migration | fresh DB and KF20-upgraded DB | Authored in CI; not run locally |
| KF21-S10 | MySQL migration | fresh DB and KF20-upgraded DB | Authored in CI; not run locally |
| KF21-S11 | PostgreSQL provenance round-trip | exact signed statement/signature/provider/verifier fields | Authored in DB test; not run locally |
| KF21-S12 | MySQL provenance round-trip | exact signed statement/signature/provider/verifier fields | Authored in DB test; not run locally |
| KF21-S13 | Partial-null rejection | insert every partial provenance combination | DDL constraint authored; live test pending |
| KF21-S14 | Provider adapter positive evidence | real provider/hardware evidence and verifier report | Not implemented here |
| KF21-S15 | Provider adapter wrong nonce/replay | negative fixture must reject | Provider-specific test pending |
| KF21-S16 | Wrong audience/identity/key binding | negative fixture must reject | Provider-specific test pending |
| KF21-S17 | Revocation/root rotation | old chain/key rejected; policy epoch invalidates challenges | Provider-specific test pending |
| KF21-S18 | Runtime measurement mismatch | production measurement rejected | Target measurement adapter pending |
| KF21-S19 | Hardware evidence truthfulness | non-hardware proof cannot claim hardware-backed | Target provider/hardware test pending |
| KF21-S20 | Remote signer KMS/HSM | non-exportable key, authorized purpose, local signature verification | Signer adapter pending |
| KF21-S21 | Signer outage/throttle | bounded failure, no local fallback | Signer adapter pending |
| KF21-S22 | Signing key rotation | overlap, epoch bump, revoke old key | Operational ceremony pending |
| KF21-S23 | Broker crash after signing | retry/recovery against same challenge and proof | Target integration test pending |
| KF21-S24 | Concurrent challenge consume | exactly one immutable receipt row | DB test authored; live result pending |
| KF21-S25 | End-to-end fleet serving | multi-host attestation and admission/cutover with actual providers | Target fleet test pending |
| KF21-S26 | Clock-source qualification | synchronized, nondecreasing trusted time across control, challenge issuer, provider and signer | Deployment clock adapter and drift budget pending |
| KF21-S27 | Provider evidence parser resource budget | parser CPU/memory cap, fuzzing, parser cancellation | Provider-specific implementation pending |
| KF21-S28 | Broker overload behavior | 16-slot fail-fast concurrency cap, inbound quota and saturation load test | Source cap/test authored; deployment load test pending |

## Acceptance rule

KF21 is production accepted only when S01–S13 pass in CI and S14–S25 have signed evidence for every production provider, signer deployment, supported host class and database dialect. A fixture-only pass does not satisfy S14–S25.
