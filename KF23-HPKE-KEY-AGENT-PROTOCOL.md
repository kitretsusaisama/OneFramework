# KF23 HPKE Key-Agent Protocol — v1

## Status

This document specifies the client/server contract implemented by
`platform/keel-runtime-control/src/hpke_key_agent.rs` and the
transport-independent enforcement core in
`platform/keel-runtime-control/src/hpke_key_agent_server.rs`. The workspace contains the transport-independent enforcement core, a
feature-gated HTTPS/mTLS HTTP/1.1 listener, database-backed certificate-to-host
identity resolution, and feature-gated PostgreSQL/MySQL grant registrar,
one-time grant-consumption, current-state validation and audit adapters. Paired
forward/reverse migrations and dedicated database-role provisioning are
included. The workspace does **not** yet contain an RFC 9180 cryptographic
provider or HSM/TEE integration. The SQL adapters have not been applied to live
database servers and the protocol is not production qualified.

## Transport

- Method and path: `POST /v1/hpke/open`.
- HTTPS is mandatory. The client uses a dedicated configured CA trust anchor,
  client certificate identity, certificate/hostname validation, no redirects,
  no ambient HTTP proxy, and a bounded request timeout.
- The key agent must authenticate the client certificate chain and map the
  certificate identity to the enrolled host identity. A caller-provided host
  identity digest is a claim, not proof of identity.
- Request media type: `application/json`.
- Maximum serialized request body: 32 KiB.

## Request schema

The request schema identifier is `kelson.kf23.hpke-open.request.v1`. Required
fields are:

| Field | Meaning |
|---|---|
| `schema` | Exact protocol schema identifier |
| `hpke_suite` | Fixed suite: `DHKEM(X25519,HKDF-SHA256)/HKDF-SHA256/AES-128-GCM` |
| `hpke_mode` | Fixed RFC 9180 mode: `base`; no PSK/auth modes or negotiation |
| `grant_id` | Durable single-use grant identifier |
| `signed_capability_b64` | Opaque capability signed by the trusted release authority |
| `challenge_id` | One-time attestation challenge |
| `host_identity_sha256` | Host identity digest to compare with the mTLS peer mapping |
| `evidence_receipt_id` | KF21/KF22 evidence receipt identity |
| `tenant_id`, `artifact_id`, `release_id` | Exact artifact namespace and release binding |
| `recipient_public_key_sha256` | Digest of the enrolled recipient public key |
| `envelope_sha256` | Canonical envelope digest |
| `runtime_generation` | Expected active runtime generation |
| `fencing_token` | Durable monotonic activation fencing token |
| `policy_epoch` | Trust/policy generation |
| `grant_issued_at_unix_seconds`, `grant_expires_at_unix_seconds` | Grant validity window |
| `single_use` | Must be `true` |
| `recipient_key_id` | Protected recipient key handle; not private key material |
| `encapsulated_key_b64` | RFC 9180 X25519 encapsulated public-key value, exactly 32 decoded bytes |
| `ciphertext_b64` | HPKE ciphertext containing exactly one 32-byte KELSA DEK plus the 16-byte AEAD tag; 48 decoded bytes |
| `hpke_info_b64` | Exact domain-separated KF23 info value |
| `aad_b64` | Exact KELSA artifact context AAD |

`recipient_public_key_sha256` is SHA-256 over the exact 32-byte raw X25519
recipient public key held by the agent. `envelope_sha256` is SHA-256 over the
domain prefix `KELSON-KF23-HPKE-ENVELOPE-v1\0` followed, in order, by the
length-prefixed UTF-8 `recipient_key_id`, recipient public-key digest string,
encapsulated-key bytes, ciphertext bytes, and AAD digest string. Each field is
prefixed by its unsigned 64-bit big-endian byte length.

The client also sends `x-kf23-grant-id` as a correlation header. It does not
send the recipient private key.

## Success response

A successful response must be:

- HTTP status `200`;
- `Content-Type: application/vnd.kelson.kf23.dek` exactly;
- `Content-Length: 32` exactly;
- `x-kf23-grant-id` equal to the request grant ID;
- `x-kf23-envelope-sha256` equal to the request envelope digest;
- a raw 32-byte DEK as the entire body, with no JSON wrapper or compression.

The client rejects redirects, non-200 responses, absent or incorrect content
length, media-type mismatches, correlation mismatches, content encoding other
than identity, truncated bodies, and bodies exceeding 32 bytes. It performs no
automatic retries. A timeout after server-side grant consumption requires a
new challenge, newly issued single-use grant, and newly bound envelope.


## In-repository server enforcement core

`platform/keel-runtime-control/src/hpke_key_agent_server.rs` now implements a
transport-independent request handler. The client and service share the same
strict `KeyAgentOpenRequestV1` DTO. The service:

- rejects non-canonical JSON, unknown request/capability fields and
  non-canonical base64 encodings;
- verifies a detached Ed25519 signature over canonical JSON claims against the
  enforcing trust root and the dedicated `artifact-key-release` role;
- requires the exact issuer and audience and binds the grant, one-time
  challenge, host identity, mTLS client-certificate digest, evidence receipt,
  tenant/artifact/release, recipient key ID/digest, envelope digest, AAD
  digest, runtime generation, fencing token, policy epoch, validity window,
  HPKE suite and base mode;
- requires the exact KF23 `info`, validates the 32-byte encapsulated key and
  48-byte ciphertext, recomputes the AAD and canonical envelope digests, and
  refuses a mismatch;
- calls a mandatory durable replay/fencing ledger before the protected key
  provider; the ledger contract requires atomic one-time consumption, current
  generation/policy/fence checks using database time, and insertion of the
  `authorization_consumed` audit row in the same database transaction;
- calls only a protected RFC 9180 provider port, passing the authority key,
  node ID, recipient key ID and expected public-key digest. The authority/node
  scope prevents a provider from resolving a non-globally-unique recipient key
  ID against another fleet member's key record, and the provider must verify
  that the protected private key maps to the exact enrolled public key, and
  holds the returned DEK in a zeroizing fixed-size buffer; and
- commits the `authorization_consumed` audit row atomically with the consumed
  grant transition. After HPKE processing, a separate terminal
  `decryption_succeeded` or `decryption_rejected` audit event is committed.
  Terminal-audit failure withholds the DEK; the already-consumed grant remains
  consumed, so the caller must obtain a new challenge and grant.

`sign_artifact_release_capability_v1` serializes and signs the same canonical
claims envelope in process memory; it does not persist a grant or perform
KF20/KF21/KF22 checks. Direct callers must not expose those bytes until the
checks and durable grant commit succeed. Prefer
`register_and_sign_artifact_release_capability_v1`, which persists the exact
claims through the registrar before returning the signed bytes. The KF20
challenge UUID is the stable idempotency key because the grant table permits
only one grant per challenge. Each reservation stores the canonical claims
snapshot, bounded to 16 KiB, alongside its SHA-256 digest. If the issuer loses
the database COMMIT acknowledgement or restarts before responding, a retry
with the same challenge and same immutable release intent returns the stored
claims and signs those claims again; regenerated per-attempt `jti`, `grant_id`,
`issued_at`, or `expires_at` values are not allowed to replace the original.
The stable intent comparison covers host/certificate/evidence, tenant/artifact/
release, recipient/key digest, envelope/AAD, runtime generation, fence, policy
epoch, suite, mode, and single-use status. Changed intent, missing reservation,
consumed reservation, expired reservation, corrupted canonical snapshot, or
reconciliation failure rejects. Existing pre-snapshot rows permit only the
older byte-identical claims retry. The issuer uses SELECT/INSERT privileges and
does not obtain grant UPDATE or key-agent consumption privileges for recovery.

The peer identity type has a crate-private constructor so only the server-side
mTLS authentication module inside this crate can create it. The feature-gated
HTTP/1.1 listener requires TLS 1.3 and verified client certificates, extracts
the peer leaf certificate from the TLS session, hashes its DER representation,
and resolves that fingerprint to the current host identity through the
PostgreSQL/MySQL adapters. Feature-gated PG/MySQL stores implement the
registrar, replay ledger and audit ports. They bind the capability challenge to the challenge
UUID on the exact KF20 host-attestation row; the grant table also has a
composite FK to the KF20 challenge table and a unique challenge constraint.
The adapter acquires the expected-host identity fence before locking the
current attestation/authority/activation/serving snapshot. These source
adapters and migrations have not been executed against live databases. The
HPKE provider remains an injected protected-key port; there is no software-key
fallback.

### Durable database adapters (source present, qualification pending)

- PostgreSQL adapter: `crates/adapters/src/database/postgres/hpke_key_agent.rs`.
  It uses separate `kelson_trust_verifier` and `kelson_key_agent` pools,
  persists the canonical claims digest, verifies the consumed KF20 challenge
  and current fleet/activation/serving projection, fences identity replacement,
  consumes a grant once and appends the `authorization_consumed` audit row in
  that same transaction. Terminal audit rows are written only when they match
  a consumed grant. The challenge ID is a UUID in both grant and audit rows.
- MySQL adapter: `crates/adapters/src/database/mysql/hpke_key_agent.rs`.
  It uses separate trust-verifier/key-agent principals, exact `UUID_TO_BIN`
  challenge binding, column-scoped read access to the consumed-state marker,
  `FOR SHARE` authority snapshot reads, a narrowly scoped identity-row lock,
  atomic grant consumption plus `authorization_consumed` audit writes in one
  transaction. Terminal audit writes require a consumed grant. Its audit
  challenge ID is also stored as `BINARY(16)` and FK-bound to the exact grant
  tuple.
  The provisioning contract requires MySQL 8.0.22+ and InnoDB.
- Forward/reverse migrations are registered in
  `database/migrations-pairs/manifest.toml`. PostgreSQL role bootstrap is in
  `database/roles.sql`; MySQL key-agent privileges are in
  `database/provisioning/mysql_kf23_key_agent.sql`.
- These are source-level implementations only. No migration application,
  SQL execution, two-session race test, crash/restart test, or production least-
  privilege verification has passed in this environment.

The capability is a canonical JSON object with `schema`, `claims`, and
`signature` fields. The detached `signature` is the existing Ed25519
`SignatureEnvelope`; its message is `serde_json::to_vec(claims)` and its key
must be authorized for the `artifact-key-release` trust-root role. Claims
include `jti`, issuer, exact audience, mTLS certificate SHA-256 and
`aad_sha256` in addition to all request bindings. The server rejects stale,
expired, overlong, or non-single-use grants before consulting the durable
ledger.

## Mandatory server-side enforcement

The server must reject unless all of the following are true:

1. The mTLS client certificate chains to the configured trust root, is within
   validity, is not revoked, and maps to the claimed host identity.
2. The signed capability signature and issuer are trusted. Its audience is this
   key-agent service, and its claims exactly bind grant ID, challenge ID, host,
   evidence receipt, tenant, artifact, release, recipient key digest, envelope
   digest, runtime generation, fencing token, policy epoch, single-use status,
   and expiry.
3. The signed challenge ID must equal the challenge ID attached to the exact
   KF20 host-attestation row. The KF23 grant has a database foreign key to that
   challenge and a uniqueness constraint preventing another grant from binding
   it. The KF20 challenge is consumed when its attestation is accepted; the KF23
   grant is then consumed exactly once in durable state. Replayed grants, stale
   generations, stale policy epochs, and fencing-token rollback are rejected.
   The server must not rely on process-local replay state.
4. The recipient key handle resolves only to the enrolled private key whose
   public-key digest matches the attested grant; the expected public-key digest is
   passed explicitly into the provider operation. Private key bytes never leave the
   protected key provider.
5. The exact suite, `info`, AAD, encapsulated key, ciphertext size and envelope
   digest are validated. There is no suite negotiation or fallback.
6. HPKE authentication succeeds before a DEK is returned. The key is exactly
   32 bytes for KELSA and is wiped from temporary buffers on every exit path.
7. Audit records bind the grant, challenge, evidence, host, artifact, release,
   recipient key, envelope, generation, fencing token, policy epoch and outcome
   without recording keys, capabilities, ciphertext, or plaintext.

The release authority must sign the capability only after it has independently
verified current KF20 host trust, KF21 evidence provenance, KF22 quote/RIM
appraisal, current policy epoch, runtime generation and durable fencing
authority. A matching `evidence_receipt_id` string alone is not evidence.

## Required server and integration tests

The external key-agent implementation must supply known-answer RFC 9180 tests
for the exact suite plus wrong-key, wrong-info, wrong-AAD, modified-enc,
modified-ciphertext, malformed-length, expired-capability, mismatched-mTLS
identity, replay, duplicate/concurrent consumption, stale-fence, policy-epoch
rollback, key rotation, revocation, crash-after-consume, and audit-store outage
tests. Run the transport tests against a real local TLS test server and the
production certificate lifecycle. Mocks alone do not qualify the agent.


### Recipient key lookup scope hardening (27 November 2026)

The mTLS certificate resolver returns a typed identity containing `authority_key`, `node_id`, and `host_identity_sha256` from the active certificate row joined to the current expected-host identity row. The server stores this tuple in the crate-constructed authenticated peer context. The protected HPKE provider receives the authority/node scope from that authenticated peer context together with `recipient_key_id` and the expected public-key digest. This matches the database key's composite identity `(authority_key, node_id, recipient_key_id)` and avoids treating a recipient key ID as globally unique. These scope fields are never accepted from the HTTP request.
