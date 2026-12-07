# KF20 security operations and threat model

## Protected assets

Serving-host private signing keys, provider-broker private signing keys, stable host identities, TPM/cloud evidence, runtime measurements, expected fleet membership, challenge nonces, host attestation receipts, activation authority and local admission leases.

## Threats addressed by the source increment

- A non-member claiming a known node ID: blocked by expected inventory and operator-pinned node/host identity binding.
- A legitimate host signing for a different node: provider statement must match authority, node, identity epoch, nonce and exact serving public-key digest.
- Replay of a valid attestation: one-time DB challenge plus nonce, identity epoch and transactional consume.
- Stale/revoked signing key: Ed25519 trust root role authorization and revocation checks.
- Trust-root replacement without policy review: both serving and identity-provider trust-root byte digests are pinned in durable policy.
- Host-supplied hardware flag: never sufficient; the trusted provider broker must make the assertion after native evidence verification.
- Projection tampering: identity event continuity and latest-event comparison fail closed.
- Stale attestation during cutover/admission: DB current-policy, mapping, measurement, incarnation and expiry checks are repeated on each admission/commit gate.
- Clock skew abuse: DB time is authoritative at persistence/admission; control plane applies bounded skew to signed statements.

## Residual / external risks

- The in-tree provider verifier validates a signed broker statement. Native TPM quote parsing, cloud identity document audience/nonce validation, certificate-chain validation, firmware/IMA measurement policy and revocation freshness remain provider-adapter obligations.
- A compromised trusted identity broker can attest false host facts. Isolate it, protect its signing key, use short-lived receipts, audit its evidence input, and support revocation.
- A compromised serving host may access its own private serving key. Hardware-backed key isolation and non-exportability must be enforced by the key provider, not asserted by a string field.
- Inventory incompleteness is an orchestration/governance problem. An absent host cannot self-report its absence; compare the DB roster to the independently authenticated orchestrator/cloud account inventory.
- DB superusers can bypass ordinary application controls. Restrict DBA access, audit privileged DDL/DML, protect backups and monitor policy/event divergence.
- Wall-clock correctness is a deployment dependency. Enforce disciplined time sync and test leap/step/suspend/failover behavior. DB time governs lease/challenge persistence; host local admission must use monotonic deadlines and close early.

## Incident response

For a suspected host-key compromise: quarantine the host, close local ingress, revoke the key in the serving root, advance policy epoch, wait existing lease expiry or prove process death, rotate keys, and require fresh challenge + provider proof before reenrollment. For provider-broker compromise, revoke the broker key, update the provider trust root/policy epoch, rotate broker credentials, audit all attestations issued within the exposure window, and rebuild expected host bindings where needed. For unexplained inventory changes or event-chain mismatch, stop activation, freeze enrollment and preserve database/WAL/audit evidence.


**Challenge snapshot invariant:** every single-use challenge stores the exact policy epoch, serving-host trust-root digest, identity-provider trust-root digest, and host-identity mapping epoch present at issuance. A key/policy rotation or identity remap invalidates all outstanding challenges; the control plane and final database consume transaction both enforce this.


## Dedicated verifier database principal

KF20 trust-ledger writes must use the dedicated `kelson_trust_verifier` principal, not the general `kelson_platform` runtime credential. The platform principal receives read-only access to the trust projections needed for serving admission and activation cutover. The verifier principal receives narrowly scoped write access to trust policy, expected-host identity, challenge and receipt tables. It must be isolated to the attestation-verification control plane, stored in a separate secret scope, and must not be shared with ordinary APIs or fleet workers. PostgreSQL role bootstrap accepts `trust_verifier_password` in `database/roles.sql`; MySQL DBAs must provision the equivalent account and the exact table grants before enabling the ledger.


For MySQL, the least-privilege account and table grants are provided as a reviewed template at `database/provisioning/mysql_kf20_trust_verifier.sql`. Replace `YOUR_DB` and inject the password placeholder through the DBA secret workflow before execution; the template is not safe to execute unedited.


## Administrative trust mutation authorization

KF20 policy installation/rotation and expected-host identity bind/rebind now require an injected `RuntimeFleetTrustAdminAuthorizer` and a bounded, unexpired `RuntimeFleetTrustAdminContext` with actor, approval reference and signed authorization evidence. There is no allow-all implementation. The organization must wire this port to its IAM/RBAC, MFA and change-approval system before enabling trust administration; absence of that provider prevents construction of the trust manager.
