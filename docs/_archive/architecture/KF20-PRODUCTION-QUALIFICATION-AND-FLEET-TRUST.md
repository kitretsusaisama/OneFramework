# KF20 — Production Qualification and Fleet Trust Enforcement

## Status and scope

KF20 adds a fail-closed trust boundary for serving hosts on top of KF17 durable activation authority, KF18 node serving/admission leases and KF19 expected fleet inventory. It does not declare the platform production-qualified merely because source files and static guards exist. Native compilation, live migrations and real host evidence must be qualified in the target environment.

The trust chain is:

1. An operator-controlled inventory process creates an `Expected` fleet member.
2. An authorized operator binds a stable host identity issuer + opaque host identity digest to that node. The binding has a monotonic identity epoch and append-only event.
3. A challenge is created and persisted by the database. It includes a random 128-bit nonce and the current identity epoch, and expires within the configured TTL.
4. The host signs the canonical serving-host statement with a key authorized for the `serving-host` role.
5. A separate identity broker signs a canonical provider statement with a key authorized for the `host-identity` role. Before signing, that broker is responsible for validating the native cloud/TPM/confidential-compute evidence and proving that the reviewed serving public key belongs to the challenged machine.
6. The runtime control plane verifies both signatures, the exact bytes, challenge nonce, host identity binding, identity epoch, serving key digest, issuer, boot ID, runtime measurement and policy time windows.
7. The DB transaction rechecks the active policy and identity binding, consumes the challenge once, then appends the immutable attestation receipt.
8. Admission and KF17 activation cutover require a live receipt matching the current policy epoch, current host identity epoch, node incarnation, capability profile, measurement policy, and expiry window.

## Identity domains

There are two separate Ed25519 roots. The serving root authorizes `serving-host`. The provider-broker root authorizes `host-identity`. The exact SHA-256 digest of each root's bytes is stored in the durable policy. Rotating either root requires a policy epoch change. The existing workspace `trust/release-signing.toml` is record-only and has no serving-host/provider role; KF20 intentionally rejects it. Do not add synthetic keys or silently change the global release policy to make KF20 tests pass.

The expected machine identity is operator-pinned as `(issuer, SHA-256(stable opaque provider identity))`; raw provider IDs, cloud metadata tokens, TPM EK/AK secrets and private keys must never be stored in this repository or fleet DB. A mapping change advances `identity_epoch`, leaves an immutable event, and invalidates prior challenges/receipts. Rebinding is blocked while a prior admission lease is still live.

## Signed statement formats

`KF20_HOST_ATTESTATION_SCHEMA` is `https://kelson.dev/attestation/serving-host/v1`. `KF20_PROVIDER_IDENTITY_SCHEMA` is `https://kelson.dev/attestation/host-identity/v1`. Both documents are strict JSON with unknown fields rejected. Signature envelopes are Ed25519 and cover the exact byte representation, not a reserialized JSON object. Clients must serialize once, sign those exact bytes, and transmit those exact bytes.

Provider statement claims include authority/node IDs, identity epoch, challenge nonce, identity issuer and digest, boot ID digest, runtime measurement digest, hardware-backed result, serving key ID/public-key digest, and issue/expiry timestamps. The provider statement does not accept an unverified `hardware_backed` assertion from the host. That claim must originate from the trusted provider broker's successful native evidence verification.

## What is intentionally not implemented here

The in-tree `PinnedProviderIdentityEvidenceVerifier` verifies the broker's canonical signed statement and its bindings. It is not a TPM quote verifier, cloud metadata verifier, AWS Nitro verifier, Azure attestation verifier, GCP identity verifier, or confidential-compute evidence verifier. The production broker/provider adapter must implement and qualify those provider-specific checks. Until then, `hardware_backed=true` cannot be treated as proven hardware trust in production.

Likewise, the workspace does not provide key generation, HSM/KMS enrollment, rotation approvals, revocation distribution or actual host inventory discovery. Those require deployment integrations and operator controls described in the rollout runbook.

## Database enforcement

Both adapters persist policy epochs and append-only policy events, expected-host identity projections/events, single-use challenges and immutable attestation receipts. A receipt is accepted only when:

- its exact signed statement digest recomputes;
- strict statement fields equal receipt projection fields;
- its host identity epoch/issuer/digest match the current operator-pinned binding;
- the challenge is live, unconsumed, same node, same nonce and same identity epoch;
- trust-root digests and policy epoch match the current DB policy;
- issuer, protocol, hardware flag and runtime measurement satisfy policy;
- the challenge and receipt timestamps satisfy DB-clock skew, TTL and age limits.

PostgreSQL RLS and MySQL restricted-principal rules are defense in depth. DB credentials for tenant/application roles must not access KF20 trust tables.

## Admission/cutover behavior

A node without a fresh trust receipt cannot acquire or renew serving admission. A host identity remap invalidates prior proofs. KF17 activation commit refuses a sealed fleet with any enrolled member missing a current receipt. Legacy serving bridge processes are outside this trust model and must remain drained/retired before the production gate is enabled.

## Qualification gates

The source-static guard is not a runtime proof. Before production sign-off run formatting, workspace compile, clippy, unit tests, PostgreSQL and MySQL migrations on supported versions, database-backed tests, two-host concurrency and partition tests, process restart tests, identity/key rotation, revocation, clock drift, failover, and real provider evidence validation. See `docs/operations/KF20-PRODUCTION-QUALIFICATION.md`.


**Challenge snapshot invariant:** every single-use challenge stores the exact policy epoch, serving-host trust-root digest, identity-provider trust-root digest, and host-identity mapping epoch present at issuance. A key/policy rotation or identity remap invalidates all outstanding challenges; the control plane and final database consume transaction both enforce this.


## Dedicated verifier database principal

KF20 trust-ledger writes must use the dedicated `kelson_trust_verifier` principal, not the general `kelson_platform` runtime credential. The platform principal receives read-only access to the trust projections needed for serving admission and activation cutover. The verifier principal receives narrowly scoped write access to trust policy, expected-host identity, challenge and receipt tables. It must be isolated to the attestation-verification control plane, stored in a separate secret scope, and must not be shared with ordinary APIs or fleet workers. PostgreSQL role bootstrap accepts `trust_verifier_password` in `database/roles.sql`; MySQL DBAs must provision the equivalent account and the exact table grants before enabling the ledger.


For MySQL, the least-privilege account and table grants are provided as a reviewed template at `database/provisioning/mysql_kf20_trust_verifier.sql`. Replace `YOUR_DB` and inject the password placeholder through the DBA secret workflow before execution; the template is not safe to execute unedited.


## Administrative trust mutation authorization

KF20 policy installation/rotation and expected-host identity bind/rebind now require an injected `RuntimeFleetTrustAdminAuthorizer` and a bounded, unexpired `RuntimeFleetTrustAdminContext` with actor, approval reference and signed authorization evidence. There is no allow-all implementation. The organization must wire this port to its IAM/RBAC, MFA and change-approval system before enabling trust administration; absence of that provider prevents construction of the trust manager.
