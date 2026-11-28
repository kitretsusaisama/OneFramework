# KF21 Implementation Report — Native Evidence Broker & Durable Provenance

**Baseline:** `KELSON_KF20_PRODUCTION_QUALIFICATION_AND_FLEET_TRUST.zip`  
**Increment:** KF21  
**Status:** Source implementation and package verification complete; runtime and external-provider qualification outstanding.

## Executive summary

KF21 closes the evidence-provenance gap in KF20 and introduces the orchestration boundary for native host evidence and remote identity signing. It is intentionally additive: historical KF20 v1 provider statements remain readable, while new KF21 output uses a strict v2 statement that retains signed provenance through the existing durable fleet-attestation receipt.

The new caller input contains opaque evidence bytes only. It does not accept a provider ID or evidence-format label. The configured native verifier derives those fields from its actual parser/verification result. The broker binds that result to the current KF20 challenge, host-identity epoch, operator-pinned identity, policy epoch, serving key and dual trust-root digests. It then signs canonical statement bytes using a remote-signer port authorized for the `host-identity` role and locally verifies the returned Ed25519 envelope against the pinned provider root.

The broker now applies hard Tokio monotonic timeouts to both provider verification and remote signing, independently rechecks the injected trusted Unix clock after each operation, rejects observed clock rollback using a shared atomic high-water mark across broker clones, and enforces a shared fail-fast cap of 16 in-flight operations to bound evidence buffers and provider/signer work.

## Implemented source areas

| Area | Change |
|---|---|
| Contracts | KF21 v2 statement, opaque bounded evidence, verifier/signer/clock ports, verified claims and durable provenance receipt |
| Broker | Challenge/policy/identity/root binding, provider claims validation, evidence digest, remote signing, local signature verification, hard timeouts, clock rollback detection and fail-fast concurrency cap |
| KF20 trust manager | v1/v2 compatibility, canonical signature verification, all-or-none provenance extraction and durable receipt population |
| PostgreSQL adapter | Read/write all eight KF21 provenance columns and reject partial row values |
| MySQL adapter | Same contract and persistence behavior |
| Migrations | Reversible PostgreSQL/MySQL schema pair, null-safe all-or-none constraint and mirrored migration files |
| Tests | Contract exact-byte/bounds tests, broker binding/negative/deadline/clock tests, DB read-after-write provenance assertions |
| CI and scripts | KF21 and predecessor source guards, format/test/check/Clippy, database service qualification workflow and local qualification runner |
| Documentation | Architecture, provider adapter contract, KMS/HSM signer contract, qualification matrix and operations boundaries |

## Security decisions

1. Caller-supplied provider/format labels were removed rather than merely compared with verifier output.
2. Provider evidence raw bytes are hashed but not persisted or exposed through `Debug`.
3. Provider and signer operations receive absolute deadlines and are wrapped in broker-enforced monotonic timeouts.
4. Broker clones share a trusted-clock high-water mark; backward time movement fails closed.
5. The remote signer cannot return arbitrary keys or algorithms: key ID, Ed25519 algorithm, role authorization and signature against the exact provider root are checked locally.
6. Historical KF20 v1 statements remain compatible; KF21 v2 requires complete provenance.
7. The global release-signing root remains unchanged and separate from fleet identity trust.

## Static verification results

Run from the workspace root:

```bash
python scripts/kf21_source_guard.py
python scripts/kf20_source_guard.py
python scripts/kf19_source_guard.py
python scripts/kf18_source_guard.py
python -m py_compile scripts/kf20_source_guard.py scripts/kf21_source_guard.py
bash -n scripts/kf21_qualification.sh
```

**Recorded local results:** KF21 source guard 46/46 after the documentation and final guard updates; KF20 41/41; KF19 48/48; KF18 17/17. Python syntax and shell syntax checks passed. SQL pair/mirror byte equality and package reconstruction/integrity checks are also performed during final packaging.

These checks inspect source invariants. They do not prove Rust type-checking, SQL execution or provider trust correctness at runtime.

## Explicitly not implemented by this source increment

- AWS, GCP, Azure or other cloud-native evidence parsers.
- TPM 2.0, Intel TDX, AMD SEV-SNP or confidential-compute evidence verification.
- A production KMS/HSM, PKCS#11 or remote signing client.
- Actual IAM/workload-identity policy, MFA/change approval and key ceremony.
- Evidence-vault retention or raw evidence archive.
- Provider-specific revocation, trust-anchor update, parser fuzzing and hardware fleet qualification.

Those cannot be safely invented without the target cloud/hardware provider, key service, deployment trust root, and credentials. KF21 supplies strict interfaces and fail-closed boundaries for those implementations.

## Verification not executed in this environment

Rust/Cargo, Docker, PostgreSQL and MySQL binaries/services are not installed in the current environment. Therefore the following are not marked as passed:

- `cargo fmt`, `cargo check`, `cargo test`, and Clippy;
- live PostgreSQL and MySQL migration execution;
- database concurrency, rollback and persisted row-count assertions;
- provider/hardware positive and negative evidence verification;
- remote KMS/HSM signing, outage, revocation and key rotation;
- multi-host clock skew, process crash and full serving admission/cutover tests.

The GitHub Actions workflow and `scripts/kf21_qualification.sh` define the required execution path. The source increment must remain **not production accepted** until that workflow is green and target provider/signer evidence is reviewed.

## Acceptance rule

KF21 is accepted only when KF21 and predecessor source guards pass, the locked Rust compile/test/Clippy suite passes, both database dialects pass live migrations and provenance concurrency tests, each target-native verifier passes its evidence qualification, the KMS/HSM signer passes its key-purpose and outage/rotation tests, and the end-to-end fleet passes clock, crash, replay and serving admission/cutover qualification.
