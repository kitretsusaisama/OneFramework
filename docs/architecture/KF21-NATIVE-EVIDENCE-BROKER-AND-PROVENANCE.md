# KF21 — Native Evidence Broker and Durable Provider Provenance

**Status:** source increment implemented; native/runtime and external-provider qualification outstanding  
**Depends on:** KF17 durable activation authority, KF18 serving activation, KF19 fleet membership, KF20 fleet trust enforcement

## 1. Purpose

KF20 verifies a provider-broker-signed host-identity statement but did not durably retain that exact provider statement and its verifier provenance with the serving-host attestation receipt. This made later incident review dependent on transient broker logs and did not give the receipt reader the exact evidence-format/verifier assertion that had been signed.

KF21 introduces a v2 host-identity statement and durable provenance receipt. It also defines the mandatory adapter boundaries between native evidence validation and remote signing.

KF21 does **not** claim to implement AWS/GCP/Azure identity-document parsing, TPM quote verification, confidential-compute verification, or a production KMS/HSM client. Those are deployment adapters and require provider documentation, credentials, hardware or cloud test accounts, and independent qualification.

## 2. Trust sequence

1. The control plane obtains a database-issued, single-use KF20 challenge and current operator-pinned host identity binding.
2. A caller supplies a bounded `RuntimeNativeHostEvidence` object containing **only opaque bytes**. It has no provider ID or format label, so the caller cannot select or relabel the evidence class. Debug output redacts bytes; the control plane hashes the exact bytes before handing them to the configured native verifier.
3. The configured `RuntimeNativeHostEvidenceVerifier` validates the provider-native evidence and returns verified claims. Provider ID and evidence format are derived from that verifier's actual parsing/verification decision, not from caller-supplied metadata.
4. The broker compares those claims with the challenge, node identity epoch, pinned host identity, serving-key ID and public-key digest, issuer allowlist, hardware requirement, required runtime measurement, evidence age and evidence expiry.
5. The broker serializes a strict `RuntimeProviderIdentityStatement` v2 and asks the `RuntimeFleetRemoteSigner` to sign it under the `host-identity` role.
6. The broker verifies the returned Ed25519 envelope against the separately pinned enforcing provider trust root and exact authorized key ID before returning the proof. Provider and remote-signer ports receive deadlines bounded by five seconds and the challenge expiry. The broker independently wraps both futures in Tokio monotonic timeouts and rechecks its injected trusted Unix clock after each response. The shared clock high-water mark rejects backward movement; deployment clocks must be synchronized and bounded to the challenge issuer and signer service.
7. The existing KF20 verifier independently verifies the broker signature, canonical statement bytes, role, challenge and pinned host identity. It creates `RuntimeProviderEvidenceReceipt` containing the exact signed provider statement, signature envelope, evidence digest, provider ID/format, verifier ID and verifier version.
8. The durable KF20 ledger consumes the challenge and appends the serving receipt plus provider provenance in one transaction. PostgreSQL and MySQL decode paths reject partially populated provenance rows.

Raw native evidence is not stored in the fleet database. The receipt stores the digest of exact evidence bytes and the broker's signed claim/provenance. Evidence retention needed for a specific incident must be handled by a separately governed evidence vault; it must not be added casually to the operational fleet ledger.

## 3. Trust-root model

The two KF20 roots remain independent:

- `serving-host`: verifies serving-host attestation statements.
- `host-identity`: verifies provider-broker identity statements.

The broker constructor requires `policy.mode = "enforce"` and an explicit key authorized for `host-identity`. The broker's exact provider-root bytes must hash to the identity-provider root digest in the active KF20 policy and challenge. The KF20 manager verifies the same exact provider root. Trust-root rotation must update the durable policy epoch and invalidates prior challenges.

The release-signing root is not modified and must not be reused as a fleet host-identity root merely for convenience.

## 4. Native verifier contract

`RuntimeNativeHostEvidenceVerifier` has no default implementation. A real implementation must, at minimum:

- parse only a bounded, documented evidence format and reject unknown/ambiguous versions;
- validate signature chains or hardware attestation signatures using provider-approved trust anchors;
- verify audience, relying-party identity, freshness and nonce/challenge binding;
- establish the stable host identity and match its operator-pinned digest;
- bind the serving public key to the same machine/measurement where the platform supports that claim;
- verify boot state and runtime measurement, or explicitly report that the provider cannot prove them;
- report whether evidence is hardware-backed based on cryptographic evidence, not a caller flag;
- enforce certificate/key revocation and provider-specific rollback/instance-replacement rules;
- return provider ID, evidence format and verifier build/version derived from the verifier's actual implementation;
- never log raw evidence or secret-bearing claims.

If any mandatory provider claim is unavailable, the adapter must fail closed or return an explicitly weaker evidence class that the active policy rejects. It must not fabricate a value to satisfy the contract.

## 5. Remote signer contract

`RuntimeFleetRemoteSigner` accepts only an explicit key ID, role and message bytes. A production implementation must:

- use a non-exportable KMS/HSM-held private key;
- authenticate the caller using workload identity or mutually authenticated transport;
- enforce key ID and the requested `host-identity` purpose server-side;
- return a standard Ed25519 signature envelope with the exact key ID;
- make key rotation, revocation and signing audit records available to operations;
- enforce bounded request timeouts, quotas and rate limits;
- never return private key material or silently fall back to local software keys.

The broker locally verifies every signer response against the pinned provider root. A successful KMS response alone is not considered proof of authorization.

## 6. Durable provenance

KF21 adds these nullable columns to `keel_runtime_fleet_host_attestations`:

- `provider_statement_sha256`
- `provider_signed_statement`
- `provider_signature_envelope_json`
- `evidence_provider_id`
- `evidence_format`
- `evidence_sha256`
- `evidence_verifier_id`
- `evidence_verifier_version`

All-null is permitted for historical KF20 v1 receipts. New KF21 v2 receipts must provide all eight values. Both SQL dialects have an all-or-none check with explicit `IS NOT NULL` predicates; both adapters reject partially populated rows during decoding. `RuntimeFleetHostAttestationReceipt::validate` checks exact statement digest, canonical typed encoding, metadata equality, identity/challenge consistency, serving-key ID and that the provider identity proof outlives the serving attestation.

## 7. Compatibility and cutover

- KF20 v1 provider statements remain verifiable for historical receipts and controlled compatibility.
- KF21 broker output always uses v2 and must include all provenance fields.
- Historical rows remain all-null in the KF21 columns; migration does not fabricate provenance.
- Do not mark a fleet as KF21-capable until every serving host has a qualified native evidence verifier and the remote signer has been enrolled under the correct trust root.
- A provider adapter/version change requires a controlled rollout and evidence-verifier version policy review.

## 8. Failure behavior

| Failure | Required behavior |
|---|---|
| Native evidence malformed/oversized | Reject before provider parsing; do not persist |
| Broker in-flight capacity exhausted | Fail fast; do not queue additional evidence buffers |
| Native signature, chain or nonce invalid | Reject; no broker statement |
| Provider parser reports unsupported/ambiguous evidence format | Reject; no broker statement |
| Identity, policy or challenge epoch stale | Reject; require fresh challenge or reviewed rebind |
| Measurement/hardware policy mismatch | Reject; no receipt |
| Evidence too old or expires before challenge | Reject |
| Remote signer timeout/error | Reject; no local-key fallback |
| Signer returns wrong key, role or algorithm | Reject and alert |
| Broker signature does not verify against pinned root | Reject and alert |
| DB consume fails/uncertain | Retry using the exact proof and challenge identity; do not mint a replacement statement for a consumed challenge |
| Receipt contains partial provenance | Treat as persistence-integrity failure; do not admit |

## 9. Security boundary

The DB stores provenance and transactionally consumes the challenge; it does not independently re-verify Ed25519 signatures because the verifier service holds the reviewed trust-root material. Only the dedicated `kelson_trust_verifier` DB principal can write attestation receipts. The control plane must expose this path only behind its authenticated verifier service boundary. `consume_verified` is not an untrusted host API.
