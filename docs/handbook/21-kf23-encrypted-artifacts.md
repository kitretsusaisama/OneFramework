# 21. KF23 encrypted artifacts and key-agent protocol

## 21.1 Purpose

KF23 extends release trust so executable artifacts—particularly WASM modules—can be stored and distributed as authenticated ciphertext, while content-encryption keys are released only to an authorized, currently trusted serving host. The intended design links release metadata, fleet identity/evidence, a durable one-time grant and a protected recipient-key operation.

KF23 is one subsystem in the wider EGHIL architecture. It depends on the KF17 activation authority and KF18–KF22 serving/fleet/trust chain. It is not a replacement for the release manifest, activation fence, runtime generation or WASM import policy.

## 21.2 Intended end-to-end flow

```mermaid
sequenceDiagram
  participant Build as Build / release pipeline
  participant Registry as Signed release registry
  participant Host as Serving host
  participant Agent as mTLS key-agent
  participant DB as Durable grant / trust DB
  participant HSM as Protected recipient-key provider
  participant Loader as Secure WASM loader
  Build->>Build: Build artifact, hash, validate manifest
  Build->>Build: Encrypt content with a data-encryption key (DEK)
  Build->>Build: Bind immutable metadata as AEAD AAD
  Build->>Registry: Publish ciphertext + signed encrypted descriptor
  Host->>Registry: Fetch descriptor and ciphertext
  Host->>Host: Validate release signature, digest and activation context
  Host->>DB: Obtain/use trusted challenge and evidence receipt
  Host->>DB: Register exact one-time release capability
  Host->>Agent: HTTPS/mTLS POST /v1/hpke/open
  Agent->>Agent: Verify TLS client cert and resolve authenticated peer identity
  Agent->>DB: Verify capability, current generation/fence/policy and consume once
  DB-->>Agent: Atomic consume + AuthorizationConsumed audit commit
  Agent->>HSM: Open HPKE envelope for scoped recipient key
  HSM-->>Agent: DEK (zeroizing application buffer contract)
  Agent->>DB: Append terminal decryption audit
  Agent-->>Host: Fixed-length DEK response
  Host->>Loader: Decrypt/verify bounded artifact
  Loader->>Loader: Validate manifest/ABI and stage runtime generation
  Loader-->>Host: Prepared module or fail-closed error
```

This is the target flow described by the source protocol and subsystem reports. Not every component is presently implemented as an end-to-end production path. The provider and host integration limits below are material.

## 21.3 Artifact encryption model

The current source contains the KELSA encrypted-artifact format and streaming AES-256-GCM code. The format binds content and metadata through authenticated associated data (AAD), uses bounded parsing and chunked processing, and uses zeroizing buffers where implemented. The envelope includes a strict manifest/descriptor and content digest/metadata binding.

The design goals are:

- confidentiality of artifact bytes at rest and in distribution;
- authenticity/integrity of ciphertext and associated metadata;
- resistance to cross-tenant, cross-artifact, cross-release or cross-generation ciphertext substitution;
- bounded memory and parser behavior for large artifacts;
- no plaintext downgrade in staging/production;
- a key release decision bound to the current serving identity and activation authority.

AAD must bind the artifact identity, tenant/authority scope where applicable, release and manifest identity, encryption profile, and any runtime/policy fields required by the protocol. Exact binary/canonical encoding is defined by the source protocol and crypto modules; do not invent new field order or encoding in independent clients.

## 21.4 Two key layers

The expected separation is:

1. **Content encryption:** a DEK encrypts artifact bytes using the AEAD artifact format.
2. **Recipient key wrapping:** an HPKE envelope makes the DEK available only to the enrolled recipient key and authenticated host context.

The serving host requests the key through a narrow key-agent contract. The private recipient key must remain inside the protected provider (HSM/KMS/TEE/PKCS#11 implementation). The provider should expose a decrypt/open operation, never private key export.

The current protocol pins the recipient-wrapping suite identifier to `DHKEM(X25519, HKDF-SHA256) / HKDF-SHA256 / AES-128-GCM`; the client validates a 32-byte encapsulated key and a 48-byte HPKE ciphertext for the 32-byte DEK plus AEAD tag. This is distinct from the KELSA artifact-content AES-256-GCM profile. **The suite identifier and client-side shape checks are not a concrete RFC 9180 cryptographic provider.** RFC 9180 known-answer vectors and a reviewed implementation remain a blocker.

## 21.5 Key-agent authorization

The transport-independent service core (`platform/eghil-runtime-control/src/hpke_key_agent_server.rs`) contains the authorization path and provider/ledger/audit ports. Its canonical capability envelope binds, among other fields:

- grant/JTI/challenge identity;
- host/fleet identity and TLS client-certificate digest;
- KF21/KF22 evidence receipt;
- tenant/artifact/release identity;
- recipient key ID and public-key digest;
- encrypted envelope and AAD digests;
- runtime generation, activation fence and policy epoch;
- issue/expiry time, single-use requirement and fixed HPKE profile.

The service checks canonical form, signature/trust role, request/capability/peer consistency, exact AAD/info and current state before it asks the durable ledger to consume the grant. The provider gets the authenticated recipient scope and expected public-key digest; its implementation must resolve the exact enrolled protected key and compare the public key.

## 21.6 mTLS listener and peer identity

The feature-gated key-agent listener source (`hpke_key_agent_listener.rs`) uses TLS 1.3 with mandatory client certificate verification and HTTP/1.1 `POST /v1/hpke/open`. The listener obtains the client leaf certificate from the completed TLS session—not from HTTP headers or JSON—and hashes its DER representation.

The database-backed peer resolver is implemented in source for PostgreSQL and MySQL adapters. It maps the certificate fingerprint to the current authority/node/host identity and requires an active, unrevoked certificate within its validity window. The current recipient-key scope is composite: `(authority_key, node_id, recipient_key_id)`. The authenticated peer scope is cross-checked in the durable consume transaction and passed to the protected provider contract.

The listener also has bounded request/header sizes, content-length rules, connection/body/TLS timeouts, concurrent connection limits and graceful shutdown. Those source properties still require Rust and live TLS execution tests.

## 21.7 Durable authorization and audit

A one-time capability must be consumed exactly once under current policy and activation/fleet state. The PostgreSQL/MySQL adapter source combines grant consumption with the `AuthorizationConsumed` audit append in one transaction. If the audit write fails, consumption should roll back. Terminal `DecryptionSucceeded`/`DecryptionRejected` audit is committed before a DEK is returned. If that terminal audit fails, the key is withheld and the consumed grant remains consumed.

This is important because a process crash between separate consume and audit writes would otherwise leave an unaccounted spent grant. The source code now treats that transition atomically; database execution/crash/concurrency qualification is still required.

## 21.8 Current implementation status

The latest `KF23-IMPLEMENTATION-STATUS.md` and appended 27 November continuation sections identify these facts:

| Area | Current source status | Qualification / remaining work |
|---|---|---|
| Threat model and crypto ADR | Partial | Independent security-owner review/approval remains |
| KELSA format/parser | Partial | Rust compile, fuzz and tamper tests not run here |
| Streaming AEAD | Partial | Runtime/tamper/nonce/large-stream tests not run here |
| HSM/KMS/PKCS#11 | Blocked | Provider port exists; no concrete production protected-key implementation |
| Release manifest v3 | Partial | Signature/legacy compatibility tests not run |
| Encrypted package registry/index | Blocked | PackageIndex not fully upgraded to resolve only signed encrypted descriptors |
| Key-agent service authorization | Partial | Core and signed capability source exist; runtime/provider path incomplete |
| PostgreSQL/MySQL grant and peer resolver | Partial | Source exists; live DB migrations, concurrency and crash tests not executed |
| Secure startup loader | Partial | Encrypted loader preparation helper exists; default package-index startup chain not composed |
| Secure hot activation | Blocked | Shared HPKE preparation path and durable grant service not fully wired into hot activation |
| Rotation/revocation/recovery | Partial | Lifecycle source exists; protected key custody, anti-rollback and recovery drills remain |
| Adversarial/chaos/load | Blocked | Live TLS, HPKE KAT, chaos, load and penetration qualification absent |
| Production enforcement | Partial | Plaintext fallback is blocked in staging/prod paths; full encrypted registry/provider/loader path unavailable |
| HTTP transport | Partial | mTLS HTTP/1.1 listener source; edge/H2/H3 and certificate lifecycle qualification absent |
| API governance | Blocked | Full API registry/codegen/OpenAPI and BOLA/BFLA suite absent |
| Immutable storage | Partial | Provider, conditional publication and restore proof absent |
| Security logs/audit | Blocked/partial by subsystem | KF23-specific independent segment/checkpoint/offline verification flow not closed |
| Secret manager | Partial | Generic lease contracts/manager policy; real Vault provider and durable lease lifecycle absent |
| Cross-domain crypto profiles | Partial | No complete profile registry/domain key inventory/rotation policy |
| Gateway/discovery | Blocked | Real service-discovery/gateway applied-state evidence absent |

Use the exact milestone table in `KF23-IMPLEMENTATION-STATUS.md` for KF23.00–KF23.24; this summary groups closely related domains and may not reflect every subtask transition.

## 21.9 Why the current state is not production-ready

The largest blockers are substantive, not cosmetic:

1. No reviewed concrete RFC 9180 HPKE provider is present at the key-agent provider port.
2. No PKCS#11/HSM/TEE recipient private-key operation has been implemented and qualified.
3. Encrypted descriptor/index enforcement is not complete.
4. Startup loader and hot activation do not yet compose through the same durable authorization/decryption path.
5. SQL adapters and migrations have not been executed against live PostgreSQL/MySQL in the documented environment.
6. Rust compile/tests/Clippy and real TLS handshake tests were not run because the pinned Rust toolchain was unavailable.
7. No real HSM/physical TPM/KMS, production CA/certificate lifecycle, gateway or fleet environment was connected.
8. Zeroization and key lifetime must be measured at process and transport boundaries; the listener report explicitly notes a transient HTTP `Bytes` response copy is not guaranteed allocator-zeroized and the TLS private key may be in process memory.

## 21.10 Operational runbook sequence

A real production deployment will need an approved sequence along these lines:

1. Approve crypto profile and threat model.
2. Establish HSM/KMS/TEE ownership, partitions/objects, authentication and audit.
3. Enroll recipient public keys and bind them to `(authority_key, node_id, recipient_key_id)`.
4. Enroll host peer certificates and bind certificate digests to current host identity epochs.
5. Set up dedicated `eghil_key_agent` database principal/role and TLS CA/certificate rotation.
6. Apply and verify DB migrations with the migration owner.
7. Configure the trusted release issuer and evidence verifier chain.
8. Publish signed encrypted descriptors and ciphertext into an immutable registry.
9. Run HPKE RFC vectors, adapter tests, replay/rotation/revocation tests and crash recovery.
10. Exercise startup and hot activation using the identical artifact preparation path.
11. Prove no plaintext fallback, no stale-generation activation and no key release after revocation/fencing.
12. Perform staging canary, physical hardware qualification and independent security review.
13. Retain logs, report, firmware/provider versions, artifact digest and rollback procedure.

Do not skip steps or enable production flags simply because configuration can be parsed.

## 21.11 Related source files

- `KF23-IMPLEMENTATION-STATUS.md`
- `KF23-HPKE-KEY-AGENT-PROTOCOL.md`
- `KF23-KEY-LIFECYCLE-ROTATION-RUNBOOK.md`
- `KF23-DB-ADVERSARIAL-TEST-PLAN.md`
- `KF23-MTLS-LISTENER-IMPLEMENTATION-REPORT.md`
- `KF23-MTLS-PEER-IDENTITY-RESOLVER-REPORT.md`
- `KF23-SCOPED-RECIPIENT-KEY-IDENTITY-REPORT.md`
- `platform/eghil-runtime-control/src/secure_artifact/`
- `platform/eghil-runtime-control/src/hpke_key_agent.rs`
- `platform/eghil-runtime-control/src/hpke_key_agent_server.rs`
- `platform/eghil-runtime-control/src/hpke_key_agent_listener.rs`
- `crates/adapters/src/` KF23 grant, audit, peer and key lifecycle implementations
- `database/migrations-pairs/` KF23 migration pairs

## 21.12 Final KF23 statement

KF23 has a meaningful source-level implementation across encrypted artifact format, streaming AEAD, capability authorization, mTLS listener, database grants/audit, peer identity mapping and key lifecycle contracts. It is **not a complete encrypted runtime release system** and **not production-qualified** until the protected HPKE key provider, encrypted registry/index, startup/hot activation composition and live qualification evidence are complete.
