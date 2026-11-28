# KF21 KMS/HSM Remote Signer Contract

## Scope

KF21 provides `RuntimeFleetRemoteSigner`; no real KMS, HSM, PKCS#11, cloud key-management or network client is included. The broker has no production local-key fallback. A concrete signer must be supplied by deployment.

## Interface behavior

The broker requests a signature for:

- an explicitly configured key ID;
- the literal purpose `host-identity`;
- exact canonical v2 provider identity statement bytes.

The signer receives a trusted absolute deadline bounded by five seconds and the challenge expiry. The concrete signer must enforce this deadline. The response is parsed and verified locally as Ed25519 against the provider root pinned by KF20 policy. The key ID, algorithm and `host-identity` role must match. Failure to satisfy any check rejects the proof.

## Mandatory signer implementation requirements

- private key is generated and held in a non-exportable KMS/HSM boundary;
- server-side IAM policy restricts the caller, exact key ARN/version and signing purpose;
- key material cannot be exported through the API or diagnostic logs;
- mutual authentication or workload identity authenticates the broker;
- signer request and response size, rate and time are bounded;
- retries are idempotent or return the same valid signature for identical bytes; a new challenge is not created to hide a timeout;
- every signing event is audit logged with key ID/version, caller, purpose, request digest and result, never the raw statement if it carries sensitive metadata;
- key rotation includes an overlap period, root update, policy epoch increment, challenge invalidation and rollback plan;
- revocation is propagated to the local trust root and tested across every control-plane replica.

## Required negative tests

- unknown key ID;
- key not authorized for `host-identity`;
- wrong algorithm;
- signature over altered bytes;
- signer service timeout, throttling and unavailable region;
- stale key version and revoked key;
- unauthorized caller identity;
- replay of a request from a different purpose;
- concurrent duplicate signing and idempotent retry behavior.

## Required operational controls

Store the signer endpoint, key ID/version, trust-root digest, IAM role and audit sink in reviewed deployment configuration. Secrets and key material must be injected through the approved secret/key-management plane. No production key or endpoint belongs in this repository.

## Status

The interface and broker-side enforcement are implemented. Actual KMS/HSM provider adapter, IAM configuration, key ceremony, audit pipeline and failover qualification remain outstanding.
