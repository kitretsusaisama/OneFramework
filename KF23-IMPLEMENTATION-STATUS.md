# KELSON KF23 Implementation Status

**Date:** 27 November 2026  
**Source comparison snapshot:** uploaded `KELSON_KF23_IMPLEMENTATION_SOURCE(1).zip` (pre-continuation candidate). The separately named KF22.12 archive was not available in this execution workspace, so this pass does not claim a fresh diff against it.  
**Specification:** `KF23_ENCRYPTED_CORE_IMPLEMENTATION_PLAN.md`  
**Package policy:** No new KF package IDs, Cargo packages, workspace members, or Cargo manifests.

## Executive status

This source candidate contains concrete KF23 implementation work in the existing repository. It is **not a completed KF23.00–KF23.24 implementation** and is **not production-qualified**.

The current environment has no `cargo`, `rustc`, or `rustfmt` executable, and the pinned toolchain (`rust-toolchain.toml`) is Rust 1.92.0. A Rust toolchain could not be downloaded in this environment. Consequently, no Rust compilation, Rust test, Clippy, rustfmt, sanitizer, or benchmark result is claimed in this report.

No production HSM/KMS, physical TPM fleet, PostgreSQL/MySQL test services, Vault service, service-discovery provider, or edge gateway was connected during this work. Those integrations cannot be marked implemented or qualified based on interfaces or mocks.

## Package and repository boundary

The source guard was run against the uploaded pre-continuation source snapshot and verifies:

- Cargo manifest paths match: **102 baseline / 102 candidate**.
- Cargo workspace member list matches: **79 baseline / 79 candidate**.
- No new Cargo package or workspace member was introduced relative to that uploaded snapshot.
- Locked external package versions are unchanged: **475 baseline / 475 candidate**, with zero added or removed package/version tuples.
- 173 TOML files parse with Python `tomllib`; five substitution-template files under `tooling/keel-templates` are intentionally excluded because they are templates, not directly parseable TOML.
- The expanded static source guard is extended for the server-side service core; the final invariant count is recorded in the latest verification section below.
- The continuation adds protocol, adapter, migration, integration-test, and verification artifacts inside existing package roots. No existing source file was deleted.

This comparison proves package/workspace stability against the uploaded source candidate, not against a separately re-extracted KF22.12 archive.

New Rust modules and tests are placed inside existing package roots. New source modules do not create Cargo packages.

## Latest continuation delta — atomic authorization-consumption audit

A crash-consistency gap in KF23.08 was found and corrected in the current continuation:

- Previously, the service committed the one-time grant consumption through `ArtifactKeyAgentReplayLedger`, then wrote `AuthorizationConsumed` through a separate audit transaction. A process crash in between could leave a spent grant without its authorization audit record.
- The replay-ledger contract now requires the durable grant transition and `AuthorizationConsumed` append to commit in the same database transaction. Both PostgreSQL and MySQL adapters now insert the secret-free audit row after the guarded `consumed_at` transition and before committing. If the audit insert fails, the grant-consumption transaction rolls back.
- The HTTP/service orchestration no longer issues a second authorization-audit write. The separate audit port is restricted to terminal `DecryptionSucceeded` / `DecryptionRejected` outcomes and rejects `AuthorizationConsumed`, preventing callers from accidentally restoring the split-transaction path.
- The service regression fixture models atomic consumption plus authorization audit, and the terminal-audit failure test verifies that the DEK is withheld while the committed authorization-consumed event remains present.
- The source guard now checks the consume → audit insert → commit order independently for both SQL dialects. It passed **92 source invariants** with 102 unchanged Cargo manifest paths, 79 unchanged workspace members, 475 unchanged locked package/version tuples, and 173 TOML files parsed. The new targeted Python regression suite passed **6/6** checks; it validates source structure, not Rust runtime behavior.

**Qualification boundary:** these are source-level changes and static invariant checks only. No Rust compiler/test runner, PostgreSQL/MySQL server, concurrent-session race, crash-injection harness, or live provider was available. The atomicity guarantee is therefore implemented in the transaction structure but still requires database-backed crash and concurrency qualification.

## Latest continuation delta — protected key-agent server enforcement core

The next server-side gap has been reduced in the existing `platform/keel-runtime-control` package:

- Added a transport-independent `ArtifactKeyAgentService` handler and shared `KeyAgentOpenRequestV1` DTO used by both the mTLS client and server core. The duplicated wire DTO has been removed from the client module.
- Added a strict canonical capability envelope (`schema`, `claims`, `signature`) and a dedicated Ed25519 trust-root role, `artifact-key-release`. The verifier requires an enforcing root, exact issuer/audience, canonical JSON, canonical base64, and a valid detached signature over canonical claims.
- Capability claims bind a unique `jti`, grant, challenge, host identity, mTLS client-certificate digest, KF21/KF22 evidence receipt, tenant/artifact/release, recipient key ID and public-key digest, envelope and AAD digests, runtime generation, fencing token, policy epoch, issue/expiry, single-use status and the fixed HPKE suite/mode.
- Added an internal-only mTLS peer identity constructor; callers cannot create an authenticated peer from request JSON or headers through the public API. A future TLS listener in this crate must populate it only after certificate validation and host mapping.
- The service validates request and envelope shape, checks the exact HPKE `info`, independently recomputes the AAD/envelope digests, and refuses any claim/request/peer mismatch before durable consumption. The protected provider receives the expected recipient public-key digest and must compare it with the enrolled key handle.
- Added mandatory `ArtifactKeyAgentReplayLedger`, `ArtifactHpkeRecipientKeyProvider` and `ArtifactKeyAgentAudit` ports. The ledger contract requires atomic `jti`/grant/challenge consumption, current policy-epoch/generation/fencing checks, and the `AuthorizationConsumed` audit append in one durable transaction. The provider returns only a fixed-size zeroizing DEK; no private key interface is exposed.
- Authorization consumption and its audit now commit together before the HPKE provider call. Decryption terminal audit must separately commit before the DEK can be returned. Terminal-audit failure withholds the key; a consumed grant is not restored.
- Added `register_and_sign_artifact_release_capability_v1`: it constructs the signed canonical bytes locally, commits the exact claims through the grant registrar, and returns the bytes only after persistence succeeds. The lower-level signer alone does not perform KF20/KF21/KF22 verification or persistence; direct callers must not expose its output before those checks and commit.
- Added targeted source tests for signature tampering, envelope/AAD binding, mTLS identity mismatch, durable replay rejection, active-key trust-root startup, and audit-before-return failure. These are authored but **not executed** because `cargo`/`rustc` are unavailable. The provider port now receives the expected recipient public-key digest so a concrete HSM/TEE adapter can compare it to the enrolled key before opening.

**Remaining boundary:** this is a transport-independent service authorization core plus feature-gated PostgreSQL/MySQL persistence adapters, not a complete running key-agent daemon. A real HTTPS/mTLS listener and certificate-to-host mapper are absent; the protected provider has no RFC 9180 implementation or HSM/TEE integration. The SQL adapters and migrations have not been executed against database servers, and no live key release is claimed.

## Latest continuation delta — signed grant-bound mTLS key-agent client

The next recipient-side gap has been addressed in the existing `platform/keel-runtime-control` package:

- Extended `ArtifactHpkeOpener` to receive the complete request, grant, envelope, fixed HPKE `info`, and exact AAD. A remote key agent now receives the authorization context needed to independently reject an otherwise valid-looking envelope.
- Added `SignedArtifactReleaseCapability`, bounded to 16 KiB, excluded from `Debug` output and zeroized on drop. The grant contract now requires this opaque capability; the trusted release authority must sign it, and the key agent must verify it.
- Added `MtlsArtifactHpkeOpener` using the workspace's existing `reqwest` dependency. Configuration requires an HTTPS endpoint, client certificate identity and dedicated CA trust anchor. Built-in roots, redirects and ambient proxies are disabled; timeouts and PEM sizes are bounded.
- Added a versioned key-agent request binding the signed capability, challenge, host, evidence receipt, tenant/artifact/release, recipient public-key digest, envelope digest, runtime generation, fencing token, policy epoch, grant issue/expiry, one-time flag, HPKE suite, encapsulated key, HPKE ciphertext, `info`, and AAD.
- Pinned one suite identifier in the protocol: `DHKEM(X25519,HKDF-SHA256)/HKDF-SHA256/AES-128-GCM`. The client does not negotiate an alternate suite.
- The pinned X25519 suite now requires a 32-byte encapsulated key and a 48-byte HPKE ciphertext for the 32-byte DEK plus AEAD tag. Envelope `Debug` output redacts encapsulation and ciphertext; the mTLS configuration redacts endpoint/client material and wipes its input PEM buffers on drop.
- The success response is constrained to HTTP 200, exact media type, exact 32-byte content length, matching grant/envelope correlation headers, no non-identity content encoding, and a running 32-byte read cap. No automatic retry is performed after a potentially consumed grant.
- Added `KF23-HPKE-KEY-AGENT-PROTOCOL.md` specifying server-side signature validation, mTLS-to-host mapping, durable single-use replay/fencing, private-key protection, exact HPKE checks, audit and adversarial tests.
- Updated the existing Cargo feature and lock metadata to activate `reqwest` streaming and `zeroize` only through existing features. No new Cargo package, manifest, workspace member or KF milestone was added.

**Important boundary:** the server enforcement core now has feature-gated PostgreSQL/MySQL grant registration, one-time grant consumption, current-state/fencing validation and audit adapters with paired migration files. The PostgreSQL grant challenge is a UUID FK to the actual KF20 challenge; both dialects bind the capability challenge to the exact KF20 attestation row and explicitly require its KF20 `consumed_at` marker. The key-agent receives only the consumed-state columns, never the challenge nonce or trust roots. Composite grant/challenge constraints prevent audit records from being attached to a different grant. Challenge-keyed issuer recovery is now implemented at source level: the grant row retains the canonical claims snapshot and an exact-intent retry can re-sign that persisted reservation after an ambiguous commit or issuer restart. These adapters remain source-only until database execution, concurrency, process-kill and database-restart tests pass. There is still no HTTPS/mTLS listener or certificate-to-host mapper, live RFC 9180 known-answer implementation, or protected HSM/TEE provider. The mTLS client identity is currently supplied as PEM and loaded into host-process memory; recipient private-key material is not exposed by the provider interface.

## Previous continuation delta — recipient HPKE binding

The uploaded archive did not contain the HPKE implementation described in the continuation handoff. The source has now been extended in the existing `platform/keel-runtime-control` and `examples/keel-host-demo` packages:

- Added an `ArtifactHpkeEnvelope` contract with bounded encapsulated-key/ciphertext sizes, recipient public-key digest, exact AAD digest, and a domain-separated canonical envelope digest.
- Added `ArtifactHpkeOpener`, a protected-provider boundary that returns a zeroizing `ArtifactKey` and receives a fixed domain-separated RFC 9180 `info` value plus the context-bound AAD. This is a provider contract, **not** an in-repository RFC 9180 cryptographic implementation.
- Added `decrypt_verified_artifact_hpke`, binding the request and grant to the recipient public-key digest and envelope digest; it validates KELSA AAD, envelope integrity, one-time grant context, fencing token, policy epoch and expiry before invoking the opener.
- Moved `GrantAccepted` audit in the HPKE path until after successful HPKE authentication. The legacy direct-provider path also no longer records `GrantAccepted` before wrapped-key validation and successful provider unwrap.
- Added `prepare_encrypted_wasm_hpke` in the existing host demo package so decrypted bytes flow into the existing Wasmtime preparation boundary only after the secure release path succeeds. Removed the direct-KMS decrypt helper from the host-facing re-export and removed the host's legacy direct-KMS preparation helper; the lower-level direct-provider routine is now crate-private for internal compatibility tests only.
- Fixed a duplicate Rust test-module name in `secure_artifact.rs` and added recipient/envelope binding regression tests.

**Earlier limitation (partially resolved):** the initial HPKE opener was only an interface. Subsequent continuations added the mTLS client contract, signed-capability verifier/service core, and feature-gated PostgreSQL/MySQL durable grant/replay/audit adapters plus forward/reverse migrations. The live key-agent listener, RFC 9180 implementation, protected recipient-key storage and production qualification remain absent. Startup and hot-activation orchestration still need to invoke the shared `prepare_encrypted_wasm_hpke` path with concrete authorization and provider services. The lower-level direct KMS decrypt routine remains crate-private for internal compatibility tests and is no longer part of the host-facing API.

## Implemented source changes

### Cryptography and encrypted artifacts

- Added the `platform/keel-integrity::artifact` module family for KELSA v1 framing, format bounds, tenant/artifact/release/profile-bound AAD, AES-256-GCM chunk encryption/decryption, strict encryption manifest validation, provider-neutral key operations, and zeroizing key/plaintext owners.
- Added `encrypt_artifact` orchestration in the existing `platform/keel-runtime-control` package. It asks the configured provider for a fresh DEK, validates key context, encrypts through the streaming writer, and emits a manifest containing ciphertext/plaintext digests, sizes, chunk profile and wrapped-key metadata.
- Added `decrypt_verified_artifact` orchestration. It validates artifact identity, obtains a grant from an injected authorizer, checks evidence-receipt binding, runtime-generation binding, nonzero fencing token, policy epoch, expiry and single-use declaration, requires audit acceptance, asks an injected key provider to unwrap, decrypts and checks the signed crypto summary.
- Added release-manifest schema v3 support in the existing `crates/release` package. Schema v3 requires WASM artifacts to carry encryption metadata and binds ciphertext digest/size to the release descriptor.
- Added artifact crypto, manifest and encrypted release schema tests. These tests have **not** been run because the Rust toolchain is unavailable.

**Still not implemented:** a real KMS/HSM or PKCS#11/SoftHSM provider, RFC 9180 HPKE cryptographic provider, live HTTPS/mTLS key-agent listener, fully composed production release-authority workflow, encrypted registry/package-index integration, or production key ceremony. Host-bound peer-certificate and HPKE recipient-key lifecycle mutations, immutable lifecycle events, monotonic credential epochs, PostgreSQL/MySQL adapter source, and staged trust-root successor validation have since been added in existing packages. They are not database-qualified or backed by a protected HSM/TEE key store, and do not constitute a complete production key-management/recovery system. The mTLS adapter's client certificate private key is currently loaded from supplied PEM into host-process memory and needs a production certificate/private-key lifecycle decision.

### Secure host loading

- Added a dependency-injected encrypted WASM preparation function in the existing `examples/keel-host-demo` package.
- Added an environment-aware boot loader gate. Dev/test retain the legacy local loader; staging/prod reject indexed plaintext WASM rather than silently executing it through the old path.
- Added a regression test for staging/prod plaintext downgrade refusal.

**Not implemented:** wiring the encrypted loader into the full package-index startup lifecycle or hot activation; production remains intentionally unable to boot indexed WASM until durable KF20/KF21/KF22 authorization, KMS/HSM, registry and audit providers are composed.

### HTTP and request admission

- Added explicit HTTP body/header/path/query/pair budgets to the existing Axum serving bridge.
- Added a bounded request-body read deadline.
- Rejects duplicate security-sensitive headers and Content-Length plus Transfer-Encoding ambiguity.
- Rejects duplicate decoded query keys, invalid percent encoding and control bytes.
- Exposes the serving task result through the join handle and adds graceful-shutdown wiring rather than swallowing the listener task's result.
- Added response security headers.
- Tightened the shared request path normalizer against dot segments, encoded separators, double-decoding markers, controls, invalid UTF-8 and non-origin-form paths.

**Not implemented:** full edge listener separation, real certificate/mTLS management, HTTP/2 parser differential qualification, HTTP/3/QUIC edge integration, trusted-proxy chain policy, decompression expansion caps, streaming request/response bodies end-to-end, route-specific admission, gateway-level connection/stream budgets, and production edge load tests.

### Routing

- Removed the catch-all `Box::leak` allocation by returning a borrowed request-path suffix.
- Added fallible route registration and explicit replacement APIs to the existing radix router.
- Rejects duplicate/ambiguous route registrations and duplicate named routes.
- URL generation percent-encodes ordinary parameters and rejects wildcard traversal, duplicate, missing and unused values.
- Tightened the legacy wildcard matcher to segment boundaries and added route-table registration validation.
- Added routing regression tests.

**Not implemented:** deterministic route compiler, route conflict graph, typed parameter validators, indexed/radix-edge child lookup, hash-addressed distributed route snapshots, durable route epochs, service discovery, weighted/canary overlays, atomic multi-host route activation, or complete removal of legacy linear dispatch. The existing child and legacy table scans remain a performance/architecture gap.

### Storage, assets and secrets

- Added an immutable encrypted-artifact storage contract to the existing `platform/keel-storage` package. The contract validates tenant/artifact/release namespace binding, object-key canonicality, ciphertext digest and format metadata, and defines streaming immutable publication/read/delete-unpublished operations so the port does not require whole-artifact buffering.
- Hardened static path resolution against traversal, encoded structural separators, malformed escapes, controls and non-origin-form inputs.
- Bounded and validated asset manifest parsing and encoded generated asset URL segments.
- Added dynamic secret lease contracts (issue/renew/revoke) to the existing secret contracts.
- Added a policy-enforcing `SecretManager` in the existing `platform/keel-configuration` package, checking verified workload identity, provider allowlist, exact tenant scope, bounded TTLs, lease renewal identity and revocation delegation. The renewal port receives the existing `LeasedSecret`, allowing providers to retain credential material when native renew APIs return only lease metadata. Unauthorized issue/renew responses trigger remote revocation; failure to confirm revocation is surfaced as unavailable.

**Not implemented:** persistent S3/MinIO/local immutable artifact adapter, atomic conditional create/retention/restore proof, TOCTOU-safe static file open on all supported OSes, signed release-bound asset manifests/SRI/CDN purge, upload quarantine/scanning, real Vault provider, durable secret lease metadata, workload identity integration, and secret-rotation/outage drills. The provider adapter must still be tested against Vault database credential renewal semantics and must prove that original credential values remain available only in protected memory and are never reconstructed from lease metadata.

## Milestone status (KF23.00–KF23.24)

“Code partial” means source/contracts were added or changed. It does not mean the milestone exit criteria passed.

| Milestone | Status | Evidence / blocking work |
|---|---|---|
| KF23.00 Baseline qualification | **BLOCKED** | Source archive inspected; required Rust compile/test/swtpm/TPM/KMS baseline rerun not possible here. |
| KF23.01 Threat model and crypto ADR | **PARTIAL** | Plan and code comments specify boundary/profile decisions; no signed security-owner approval or independent review. |
| KF23.02 Artifact format/parser | **PARTIAL** | KELSA header, bounds, AAD and strict manifest source/tests added; not compiled or fuzzed. |
| KF23.03 Streaming AEAD | **PARTIAL** | Chunked AES-256-GCM streaming code and zeroizing buffers added; tamper/nonce/stream tests not executed. |
| KF23.04 HSM/KMS adapter | **BLOCKED** | Provider-neutral port only; no PKCS#11, SoftHSM CI or real HSM/KMS implementation. |
| KF23.05 Release schema v3 | **PARTIAL** | Encrypted descriptor binding and v3 validation added; signature/legacy compatibility tests not run. |
| KF23.06 Encrypted registry/index | **BLOCKED** | Existing PackageIndex has not been upgraded to enforce signed encrypted descriptor resolution. |
| KF23.07 KF20/KF21/KF22 key release | **PARTIAL** | Canonical capability signing/verification, authenticated-peer binding, grant-registration helper, service-core sequencing, DB-backed grant registrar ports, and a feature-gated TLS 1.3 mandatory-mTLS listener source now exist. Concrete DB peer resolver, RFC 9180 provider, HSM/TEE key custody, fully composed evidence verification and runtime qualification remain absent. |
| KF23.08 PostgreSQL/MySQL durable state | **PARTIAL** | Feature-gated PG/MySQL grant registrar, one-time consumption, current fleet/activation/serving binding, challenge-to-attestation binding, atomic consume-plus-authorization-audit transaction, terminal audit writers, role grants and paired forward/reverse migrations are present. SQL has not been applied or tested against PG/MySQL; concurrency, replay and crash tests remain unexecuted. |
| KF23.09 Secure startup loader | **PARTIAL** | HPKE-specific host preparation helper added; default boot still is not wired to durable encrypted registry, HPKE provider, and authorization/audit services. |
| KF23.10 Secure hot activation | **BLOCKED** | Existing hot activation is not yet wired through the shared HPKE preparation path and durable grant service. |
| KF23.11 Key rotation/revocation/recovery | **PARTIAL** | Host-bound peer-certificate and recipient-key enroll/rotate/revoke commands, immutable lifecycle journal, monotonic epochs, staged trust-root successor validation, and release-vs-revocation serialization are implemented at source level in existing adapters. Real DB execution, HSM/TEE-backed key replacement, backup anti-rollback and key recovery drills remain unqualified. |
| KF23.12 Adversarial/chaos/load qualification | **BLOCKED** | Source-level guards and listener configuration unit tests were authored but not run as Rust tests; no live TLS handshake, RFC 9180 known-answer, replay, chaos, load, penetration or supply-chain qualification evidence. |
| KF23.13 Staging HSM/physical TPM | **BLOCKED** | No physical TPM/HSM environment or canary evidence. |
| KF23.14 Production enforcement | **PARTIAL** | Staging/prod legacy plaintext WASM downgrade is blocked; the complete encrypted registry/provider/loader chain is unavailable. |
| KF23.15 HTTP transport/ingress | **PARTIAL** | Existing request budgets plus a feature-gated TLS 1.3 mandatory-mTLS HTTP/1.1 key-agent listener source, bounded body/headers/concurrency and graceful drain; live cert mapping, edge TLS/mTLS/H2/H3 and full qualification remain absent. |
| KF23.16 API governance | **BLOCKED** | No full API registry/codegen/OpenAPI operation auth inventory or BOLA/BFLA suite added. |
| KF23.17 Dynamic routing | **PARTIAL** | Correctness and leak/duplicate fixes added; dynamic compiler, immutable distributed snapshots and legacy linear dispatch retirement remain. |
| KF23.18 Immutable storage | **PARTIAL** | Storage contract added; no persistent provider/conditional publication/restore qualification. |
| KF23.19 Security logs/audit | **BLOCKED** | Existing audit infrastructure inspected but not extended with the KF23 segment/checkpoint/offline verification workflow. |
| KF23.20 Assets/uploads | **PARTIAL** | Path and manifest bounds hardened; signed asset chain, quarantine, CDN and TOCTOU-safe open absent. |
| KF23.21 Secret manager | **PARTIAL** | Provider-neutral issue/renew/revoke contracts and manager policy implemented, including cleanup on invalid lease responses; real Vault provider and durable lease/rotation lifecycle absent. |
| KF23.22 Cross-domain crypto profiles | **PARTIAL** | Artifact AES-GCM profile exists; no complete crypto profile registry, per-domain key inventory or rotation policy. |
| KF23.23 Gateway/discovery qualification | **BLOCKED** | No actual service-discovery provider, selected gateway adapter/xDS applied-state evidence, or fleet chaos qualification. |
| KF23.24 PQC readiness | **BLOCKED** | No complete repository algorithm inventory, hardware capability mapping or signed migration/downgrade decision. |

## Latest continuation verification boundary

The uploaded source archive was extracted and inspected, then changes were applied in existing package roots. The final continuation includes the HPKE client/server core, PG/MySQL adapters, database provisioning, forward/reverse migrations, migration-pair registration, source guard extensions and implementation documents. No Cargo manifest path, workspace membership, package ID, or KF milestone ID was added. The 475 locked package/version tuples are unchanged; no new external crate package was introduced.

The Rust toolchain and database clients are unavailable in this execution environment (`cargo`, `rustc`, `rustfmt`, `psql`, and `mysql` are not installed). A fresh structural scan confirms **102 Cargo manifests** and **79 workspace members** remain; **173 TOML files parse**, with five template files excluded. The 475 locked package/version tuples are unchanged; no new Cargo package or third-party crate version was introduced. Therefore the new Rust code has **not** been compiled or executed and SQL has **not** been applied to a database. The source guard was run against the uploaded pre-continuation KF23 source snapshot, not against the separately named KF22.12 baseline archive. Do not interpret source inspection or authored tests as passing runtime qualification.

## Latest continuation delta — PostgreSQL/MySQL adversarial database harness

The database integration coverage has been extended inside the existing `crates/adapters/tests/kf20_fleet_trust_tests.rs` integration-test target. No new Cargo package, workspace member, Cargo manifest, or KF milestone was added.

- The existing KF20 test flow now supplies persisted challenge and attestation parent rows. The KF23 fixture registers a test peer certificate, recipient public-key digest, and exact grant claims digest against those parent rows through the dedicated trust-verifier database connection.
- PostgreSQL and MySQL test paths use separately authenticated key-agent connections. They verify the agent can update only the one-time `consumed_at` column, cannot issue grants, and cannot read the attestation challenge nonce.
- Each dialect runs a forced audit-constraint failure after the consume update, rolls the transaction back, and checks that the grant remains unconsumed and no audit event exists.
- Each dialect races two independent pool checkouts against the same grant and asserts one successful consumer, one `authorization_consumed` event, and one terminal decryption result. A second terminal result is rejected by the database uniqueness constraint/index.
- Audit assertions use a separate read-only observer connection. The key-agent's production grants remain write-only for audit events; the MySQL disposable test platform principal receives read-only visibility solely so the integration test can inspect those events.
- The existing KF20/KF21 live database workflow definitions now compile the KF23 PostgreSQL and MySQL adapter features and invoke the ignored database integration test with distinct key-agent credentials. The qualification script also has an explicit opt-in `KF23_RUN_DB_TESTS=1` path for isolated environments.
- The MySQL test provisioner consumes a restricted secret-manager-supplied test password, validates its character set before substitution, and applies the existing SQL provisioning script. It does not create a new package or migration abstraction.

**Verification for this continuation:** the targeted Python source suite passed **8/8**; the KF23 source guard passed **103/103** invariants; both modified GitHub Actions workflow files parsed as YAML; `bash -n scripts/kf23_qualification.sh` passed. The source guard also reports 102 unchanged Cargo manifest paths, 79 unchanged workspace members, 475 unchanged locked package/version tuples, and 173 parseable TOML files. The Python tests and source guard check source structure and repository invariants only.

**Qualification boundary:** the new PostgreSQL/MySQL tests are authored and wired into CI, but they were not executed in this environment. `cargo`, `rustc`, `rustfmt`, `psql`, `mysql`, Docker and Podman are unavailable. Therefore no Rust compilation, real database transaction, two-session race, database crash/restart, mTLS, HPKE, HSM, or hardware execution result is claimed. These cases are live database tests awaiting an environment capable of running them; the current result is not runtime qualification.

## Latest verification performed

Commands executed:

```text
python3 -m py_compile scripts/kf23_source_guard.py scripts/tests/test_kf23_atomic_authorization_audit.py
pytest -q scripts/tests/test_kf23_atomic_authorization_audit.py
python3 scripts/kf23_source_guard.py --root . --baseline /mnt/data/kf23_baseline/kelson_kf23_work
bash -n scripts/kf23_qualification.sh
YAML parse: .github/workflows/kf20-production-qualification.yml
YAML parse: .github/workflows/kf21-native-evidence-qualification.yml
```

Results:

```text
Python source tests: 8 passed
KF23 static source invariants: 103 passed, 0 failed
Shell syntax: passed
GitHub Actions YAML parse: 2 passed
Cargo manifest paths: 102 unchanged
Workspace members: 79 unchanged
Locked package/version tuples: 475 unchanged
TOML files parsed: 173
```

Not run / not available:

```text
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
PostgreSQL 16 and MySQL 8 live integration tests
process-kill / database restart / uncertain-commit fault injection
RFC 9180 known-answer tests and real HPKE provider qualification
mTLS listener, certificate enrollment and live end-to-end DEK release
SoftHSM2 / PKCS#11 / physical TPM / production KMS qualification
Vault, immutable object storage, gateway, load, chaos, penetration and disaster-recovery tests
```

**Current disposition:** KF23 remains a partially implemented source candidate. The new database tests strengthen the evidence plan but do not establish that PostgreSQL/MySQL behavior passed. KF23.07, KF23.08, KF23.09 and KF23.10 remain incomplete; KF23 production enablement remains blocked by the completion gates above.

## Latest continuation delta — challenge-keyed issuer uncertain-commit recovery

The issuer previously had a read-after-commit check, but it could recover only when a retry supplied byte-identical claims. A process restart normally regenerates `jti`, `grant_id`, and issuance timestamps, so this was not sufficient to recover the original capability request. The implementation now uses the unique KF20 challenge UUID as the stable idempotency key and stores the original canonical claims snapshot on the grant row.

- Added reversible additive migration `20261127000002_kf23_issuer_claim_recovery` for PostgreSQL (`BYTEA`) and MySQL (`LONGBLOB`). Both dialects cap the snapshot at 16 KiB. Existing rows remain nullable and retain exact-claims-only recovery compatibility.
- Added `ArtifactReleaseCapabilityClaimsV1::same_issuance_intent`, comparing every immutable authorization binding while excluding only per-attempt `jti`, `grant_id`, and issue/expiry timestamps.
- Changed the registrar contract to return the canonical claims committed by the durable reservation. The signing helper validates the incoming claim template, persists/resolves the reservation, and only then signs the returned canonical claims.
- Both database adapters now recover by challenge ID in a fresh transaction after INSERT failure or ambiguous COMMIT. They verify snapshot canonicality, SHA-256, immutable intent, stored jti/grant IDs, expiry, unconsumed state and the current KF20/KF17/KF18 authority binding. Changed intent, consumed/expired grants, absent rows and corrupted snapshots fail closed.
- Reconciliation does not request `SELECT FOR UPDATE` on the grant table: the issuer remains SELECT/INSERT-only and does not gain the key-agent's grant-consumption UPDATE privilege. Current authority binding is validated before the snapshot lookup.
- PostgreSQL/MySQL live integration scenarios now create grants through the actual adapter registrar, simulate a fresh issuer instance retry with regenerated IDs/timestamps, assert that the original claim snapshot is returned and only one grant exists, reject changed envelope intent, and reject attempts to resurrect a consumed grant.
- Added a Rust unit test for stable-intent equivalence and a Python source regression suite. The targeted Python checks pass **13/13**; the expanded KF23 source guard passes **106 source invariants** against the original source baseline. The source guard confirms 102 unchanged Cargo manifest paths, 79 unchanged workspace members, 475 unchanged package/version tuples, and valid TOML. It does not compile Rust or execute database tests.

**Qualification boundary:** no Rust toolchain or PostgreSQL/MySQL server is available in this environment. The live DB scenarios are authored but not executed. Actual lost-COMMIT-ack fault injection, process termination after database commit, process restart, concurrent same-challenge issuance, database failover/restart, Rust formatting, compilation and Clippy remain unverified.



## Latest continuation delta — concurrent multi-issuer challenge reservation

The previous issuer-recovery scenarios proved restart-style reconciliation after a single issuer had already committed a reservation. They did not directly exercise two independent issuer instances racing to create the first reservation for the same KF20 challenge. The PostgreSQL and MySQL live integration scenarios now perform that race:

- Construct two independent `PgHpkeKeyAgentStore` / `MySqlHpkeKeyAgentStore` instances over separate pool clones.
- Generate two claims candidates with different `jti`, `grant_id`, and issuance/expiry timestamps while preserving the exact immutable release intent and KF20 challenge UUID.
- Invoke both `register_issued_grant` calls concurrently with `tokio::join!`.
- Require both calls to return the exact same canonical persisted claims snapshot, regardless of which transaction wins the unique challenge reservation.
- Continue the existing restart-reconciliation, changed-envelope rejection, snapshot digest/canonicality, single-row, consumed-grant non-resurrection, audit rollback, and single-consumer checks against the canonical winner.

The KF23 source guard now separately checks the concurrent-issuer scenarios for both SQL dialects. The complete KF23 Python regression suite passes **14/14**; the expanded source guard passes **108/108** invariants. Repository invariants remain **102 Cargo manifest paths**, **79 workspace members**, **475 locked package/version tuples**, **173 parseable TOML files**, and zero new Cargo packages or KF milestone IDs.

**Qualification boundary:** this adds real PostgreSQL/MySQL concurrency scenarios to the ignored integration test target, but they remain unexecuted in this environment. No Rust toolchain, PostgreSQL/MySQL service, or Docker runtime is available. The test code has not been compiled, and the live two-issuer race has not been observed against either database. Process termination after commit, lost COMMIT acknowledgement injection, and database failover/restart remain open qualification work.

## Latest continuation delta — credential lifecycle, trust-root rotation and release/revocation serialization

The existing KF23 control-plane and SQL adapter packages now contain the source implementation for host-bound peer-certificate and HPKE recipient-key lifecycle operations, staged signing trust-root rotation, and a final current-authority check before a DEK can be returned.

- Added lifecycle command/receipt types and validation for peer-certificate and recipient-key enrollment, rotation and revocation. Commands bind the owning KF20 authority/node, operator identity, bounded reason code, validity window, expected epoch and stable correlation ID.
- PostgreSQL and MySQL adapters implement lifecycle commands in a transaction that locks the KF20 expected-host identity row, reads the existing idempotency receipt only after that lock, checks the exact current credential and epoch, changes the credential row, appends the immutable lifecycle event, and commits. An identical retry returns its original receipt; reusing a correlation ID with a different command digest fails.
- Added reversible migration `20261127000003_kf23_key_lifecycle` for both database dialects. The immutable journal uniqueness key includes `(authority_key,node_id,credential_kind,epoch,action)`, allowing a rotation and a subsequent revocation event to refer to the same new epoch without allowing duplicate action/epoch events. Per-host/credential-kind epoch counters and insert guards enforce monotonically increasing epochs.
- Corrected the MySQL epoch triggers to use the dedicated counter table instead of selecting from the table currently being modified by the trigger. This avoids the MySQL same-table trigger restriction. The MySQL lifecycle apply path now performs its first consistent receipt read after locking the parent identity row; this avoids retaining a stale REPEATABLE READ snapshot during duplicate-command reconciliation.
- Tightened MySQL trust-verifier grants. The older KF20 bootstrap and the KF23 key-agent provisioner now remove legacy table-wide `UPDATE` on the peer-certificate and recipient-key tables, then grant only `UPDATE(status, revoked_at)`. The verifier can still enroll rows, retire active rows and revoke them, but cannot rewrite key digests, identity bindings, epochs or validity windows. Upgrade safety is handled by additive/reversible migration `20261127000004_kf23_credential_privilege_narrowing`; the previously numbered durable-grants migration `20261127000001` remains unchanged for installations that already applied it.
- `TrustRoot` now has an explicit default epoch and forward-only successor checks. Key-agent reload is serialized through the trust-root write lock; it rejects rollback, silent removal of authorized role keys, un-revocation and key-ID rebinding. The documented safe sequence is overlap root, issuer signer switch, then higher-epoch explicit revocation of the old signing key.
- Added `ArtifactKeyAgentAudit::record_success_if_current`. PostgreSQL and MySQL implementations re-run the complete current binding validation after HPKE open, holding the same expected-host identity lock that lifecycle mutations require, and commit the terminal success audit before the service returns the DEK. If revocation/policy/generation/fence wins that lock first, success validation fails and the service withholds the zeroizing DEK. The trait default now fails closed so an unqualified future adapter cannot accidentally bypass this check.
- Added live PostgreSQL/MySQL scenarios for recipient-key and peer-certificate rotation/revocation, idempotent retries, stale epoch rejection, lifecycle journal/counter assertions, and denial of a post-revocation success finalization. Those tests are authored in the existing adapter integration test target; they were not executed here.
- Added `KF23-KEY-LIFECYCLE-ROTATION-RUNBOOK.md`, including safe trust-root rotation order, deployment privilege requirements, release-vs-revocation serialization, and response-loss behavior.

**Response-loss guarantee:** the implemented protocol is at-most-once per grant, not exactly-once network delivery. A grant is consumed before HPKE open. If the process crashes or the HTTP response is lost after grant consumption, the same grant cannot be replayed to recover the DEK; a fresh challenge and grant are required after current authority is revalidated. No plaintext DEK is persisted as a recovery shortcut.

**Verification for this continuation:** the KF23 Python source regression suite passed **27/27**; the expanded static source guard passed **125/125** invariants. The guard confirms **102 unchanged Cargo manifest paths**, **79 unchanged workspace members**, **475 unchanged locked package/version tuples**, and **173 parseable TOML files**. Lifecycle migration pair copies match the authoritative migration files. The source guard and Python tests inspect source structure and repository invariants only.

**Qualification boundary:** Rust compilation, formatting and Clippy remain unverified because the Rust toolchain is unavailable. PostgreSQL 16/MySQL 8 integration scenarios, actual lock races, migration up/down execution, MySQL trigger-definer behavior, and process/database crash tests were not run because no database service is available here. The repository still does not contain a concrete mTLS HTTP listener or a qualified RFC 9180/HSM/TEE recipient-key provider. Startup-loader and hot-activation end-to-end production qualification also remain incomplete. KF23 remains a partially implemented source candidate, not a production-ready release.

## Latest continuation delta — KF23 native/database CI qualification hardening

The existing `.github/workflows/kf20-production-qualification.yml` already provisioned PostgreSQL 16 and MySQL 8 services and ran the ignored database-backed KF20/KF23 adapter scenarios. Review found that it did not execute the `encrypted-artifacts` key-agent service-core unit tests, and the formatting step used `cargo fmt --all`, which rewrote the checkout rather than enforcing committed formatting. A second test-discovery issue was found: the KF23 Python source-regression modules use top-level pytest functions, which `unittest discover` does not collect.

The qualification path now:

- runs `cargo fmt --all -- --check` without modifying the checkout;
- compiles `keel-runtime-control` with `encrypted-artifacts` and all targets;
- runs `cargo test -p keel-runtime-control --features encrypted-artifacts`;
- runs Clippy for that same feature with warnings denied;
- installs pinned `pytest==9.2.0` in the source-contract job and explicitly runs `python -m pytest -q scripts/tests/test_kf23*.py`;
- retains the live PostgreSQL 16 and MySQL 8 migrations, least-privilege role setup, and ignored KF20/KF23 integration tests;
- triggers when KF23 source guards or their Python tests change;
- applies the same encrypted-artifact check/test/Clippy steps in `scripts/kf23_qualification.sh`.

A dedicated workflow regression test and additional source-guard assertions prevent the service-core test step, database jobs, test discovery, or non-mutating formatting gate from being silently removed.

**Local verification:** KF23 pytest source regressions passed **33/33**; workflow-specific unittest checks passed **6/6**; KF23 static source invariants passed **130/130**; the GitHub Actions workflow YAML parsed and its job/step structure assertions passed; shell syntax and Python bytecode checks passed. Repository invariants remain **102 Cargo manifest paths**, **79 workspace members**, **475 locked package/version tuples**, **173 parseable TOML files**, and zero new Cargo packages or KF milestone IDs.

**Qualification boundary:** the updated CI has been authored and locally structurally verified, but no GitHub Actions run has been observed. This environment has no Rust toolchain or PostgreSQL/MySQL service/client, so Rust compilation, unit execution, migrations, database concurrency, and crash-recovery scenarios remain unexecuted. The CI configuration is a path to evidence, not evidence that those runtime gates have passed. KF23 remains partially implemented and not production-qualified.

See `KF23-CI-QUALIFICATION-HARDENING-REPORT.md` for the exact deltas and verification boundary.


## Latest continuation delta — mandatory-mTLS key-agent listener source

The existing `platform/keel-runtime-control` package now contains a feature-gated `key-agent-server` transport adapter in `src/hpke_key_agent_listener.rs`. It is not a new Cargo package or KF milestone.

- Builds a rustls server configuration with TLS 1.3 only and a mandatory `WebPkiClientVerifier` backed by explicitly supplied client CA roots.
- Extracts the authenticated leaf certificate from the completed TLS session, computes its SHA-256 digest, and resolves that digest through the `KeyAgentPeerIdentityResolver` port before constructing `AuthenticatedKeyAgentPeer`. HTTP headers and JSON cannot supply host identity.
- Exposes only `POST /v1/hpke/open` over HTTP/1.1; rejects duplicate grant/content-length/content-type/accept headers, transfer encoding, content encoding, wrong media types, noncanonical request bodies (delegated to the service core), and mismatched body length.
- Enforces fixed 32 KiB request, 8 KiB header, 32-header, 5-second TLS handshake, 10-second body, 30-second connection, and bounded concurrent-connection budgets. Saturated connections are closed; graceful shutdown drains accepted connections.
- Returns only the fixed 32-byte DEK response and correlation headers; success and error responses carry `Cache-Control: no-store` and `Pragma: no-cache`. Error bodies do not disclose authorization or provider details.
- Added source-regression tests and wired `cargo check`, `cargo test`, and Clippy for `--features key-agent-server` into the existing KF20/KF23 CI workflow and local qualification script.

**Not yet implemented/qualified:** a concrete database-backed `KeyAgentPeerIdentityResolver`, live Rust compilation/tests/Clippy, TLS handshake integration tests with real certificates, RFC 9180 HPKE known-answer implementation, HSM/TEE/PKCS#11 recipient-key provider, HSM-backed TLS server signing, per-certificate request rate limiting, and end-to-end delivery/zeroization qualification. The listener's server private key is supplied as `PrivateKeyDer` to rustls and may reside in process memory; this is not an HSM claim. The response writer necessarily creates a transient transport `Bytes` copy; its lifetime is bounded by the HTTP connection, but allocator-level zeroization of that copy is not guaranteed.

**Current disposition:** a real mandatory-mTLS listener source boundary now exists, but KF23.07 remains **PARTIAL** and KF23.12 remains **BLOCKED** until the feature compiles, its Rust tests execute, the database-backed peer resolver is wired, and real TLS/HPKE/provider qualification passes.


## Latest continuation delta — database-backed mTLS peer-identity resolution

The explicit resolver gap recorded in the previous mTLS listener section is now closed at the source level:

- Moved `KeyAgentPeerIdentityResolver` from the HTTP listener into `hpke_key_agent_server.rs`, behind the existing `encrypted-artifacts` feature. This lets the database adapters implement the contract without enabling the HTTP/TLS listener and avoids pulling transport dependencies into adapter-only builds.
- Implemented the resolver on `PgHpkeKeyAgentStore` and `MySqlHpkeKeyAgentStore`. Both use only the dedicated `agent_pool`, require the authenticated SQL principal to be `kelson_key_agent`, query by the exact certificate SHA-256 fingerprint, and join the certificate record to the current expected-host identity row.
- The lookup requires `status='active'`, `revoked_at IS NULL`, database-time validity (`not_before <= now < not_after`), and exact current host-identity digest equality. Wrong-role, unknown, malformed/non-canonical, retired, revoked, expired, future-dated, or stale-host mappings fail closed. No process-local cache was added.
- Added ignored PostgreSQL/MySQL integration scenarios for active lookup, unknown and uppercase fingerprint rejection, active replacement-certificate lookup after rotation, predecessor rejection, and immediate lookup rejection after revocation.
- Added source regression tests and source-guard checks for both dialects. No database migration, SQL privilege broadening, Cargo manifest, external package, workspace member, or KF milestone was added.

**Verification for this continuation:** all KF23 pytest source/workflow regressions passed **45/45**; workflow `unittest` checks passed **6/6**; KF23 static source invariants passed **139/139**; Python bytecode compilation, qualification shell syntax and all workflow YAML parsing passed. Repository invariants remain **102 Cargo manifest paths**, **79 workspace members**, **475 locked package/version tuples**, and **173 parseable TOML files**.

**Qualification boundary:** the Rust toolchain and database services are unavailable in this environment. Therefore Rust formatting, compilation, Rust tests, Clippy, actual PostgreSQL/MySQL integration execution, and TLS/HPKE runtime behavior remain unverified. The database integration scenarios are authored but not executed. The resolver source implementation must not be described as runtime-qualified.

**Current disposition:** this closes the concrete DB-backed peer-resolver source gap in KF23.07. KF23.07 remains **PARTIAL** pending RFC 9180 implementation/provider, protected recipient-key custody, production startup/hot-activation integration and end-to-end qualification. KF23.12 remains **BLOCKED** pending live adversarial, chaos, load, TLS, cryptographic and database qualification. See `KF23-MTLS-PEER-IDENTITY-RESOLVER-REPORT.md`.


## 27 November 2026 continuation — scoped recipient-key identity

The `ArtifactHpkeRecipientKeyProvider::open` contract now receives `authority_key` and `node_id` in addition to `recipient_key_id` and the enrolled public-key digest. The key-agent service sources these scope values only from the database-backed mTLS peer identity resolved from the verified TLS leaf certificate, not from untrusted request fields. This closes an ambiguity in the prior provider interface: the recipient-key table's primary key is `(authority_key, node_id, recipient_key_id)`, so `recipient_key_id` is not globally unique. A provider must resolve the HSM/TEE object using the full scope and verify the exact public-key digest before HPKE open. The mock provider regression rejects incorrect authority/node scope.

This is an interface-level hardening only. No RFC 9180 implementation, PKCS#11 module, HSM/TEE object resolver, or protected private-key operation was added. Rust compilation and runtime tests remain unexecuted because the required toolchain is unavailable in this environment.

The authenticated peer scope is also cross-checked inside both PostgreSQL and MySQL `consume_once` transactions against the authority/node values returned by the live current-binding query. A mismatch rejects before the grant can be consumed. The protected provider receives the authenticated peer scope only after this durable check and successful atomic grant-consumption/audit commit.
