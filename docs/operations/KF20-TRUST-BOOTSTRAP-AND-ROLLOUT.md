# KF20 trust bootstrap and rollout runbook

## Preconditions

- KF17, KF18 and KF19 migrations are applied and the expected fleet inventory is reconciled.
- All legacy process-local ServingBridge hosts are drained and retired. Do not use KF20 admission protection to infer safety for hosts that do not acquire KF18 leases.
- The deployment has a trusted operator identity and approval path for binding a provider issuer + opaque host identity digest to each stable node ID.
- The serving key and provider-broker key are independently generated and protected by the organization's HSM/KMS/key custody system. No private key is written to this repository.
- A production-native provider adapter has been independently qualified for the relevant cloud/TPM/confidential-compute evidence format.

## Trust-root ceremony

1. Generate a dedicated Ed25519 serving-host signing key in the approved key-management boundary. Export only its public key.
2. Generate a separate provider-broker signing key. Export only its public key.
3. Create a serving trust root with `mode = "enforce"`, a `serving-host` role, the reviewed serving public key and no revoked-key bypass.
4. Create an identity-provider trust root with `mode = "enforce"`, a `host-identity` role, and the reviewed broker public key.
5. Review role authorization, key IDs, revocation state, exact bytes and SHA-256 digests with two-person approval. Inject the roots into runtime hosts via the configured SecretProvider/FileProvider; never commit deployed roots with private material.
6. Install a KF20 trust policy through the authorized control plane. The manager overwrites the two root digests from its loaded exact bytes. The DB stores both roots and a monotonically increasing policy epoch. Policy edits are CAS-bound and event-backed.
7. Bind each expected inventory member to its approved identity issuer and opaque host identity digest at identity epoch 1. Keep evidence/change-ticket references in the external change system, not in identity secrets.
8. Issue a challenge, ask the host and provider broker to sign their exact canonical statements, verify and consume it, and only then enroll the node through the attested enrollment path.
9. Renew admission continuously only while the current proof, identity epoch, policy epoch, membership state and activation identity remain valid.

## Rotation / rebind

A key rotation changes the trust-root bytes and requires a new policy epoch. Revoke the old key in the reviewed root, deploy the new exact root to the control plane and serving fleet through a controlled rollout, then advance the DB policy. A machine replacement or host identity correction requires `Drained` state, expiry/release of all prior admission leases, a monotonic identity epoch increment, a fresh challenge and fresh attestation. Old challenges cannot be consumed against a newer identity epoch.

## Emergency containment

Quarantine the member through the fleet authority, close local ingress, and stop future lease renewals. Do not shorten an already-issued lease's database expiry just to make a dashboard appear clean. Wait for the original bounded expiry or prove the old process is terminated before final retirement/cutover. Revoke a compromised serving/provider key by trust-root policy update and policy epoch change; then force fresh attestations.

## Rollback

Do not roll back to local Activator/ServingBridge while any node may still be serving under KF20 assumptions. A rollback requires a separately approved incident plan, traffic stop, explicit restoration of trust-root and policy state, verification of leases and node process inventory, and a new activation epoch. KF20 migration down scripts are destructive schema rollback helpers, not a live production rollback strategy.


## Dedicated verifier database principal

KF20 trust-ledger writes must use the dedicated `kelson_trust_verifier` principal, not the general `kelson_platform` runtime credential. The platform principal receives read-only access to the trust projections needed for serving admission and activation cutover. The verifier principal receives narrowly scoped write access to trust policy, expected-host identity, challenge and receipt tables. It must be isolated to the attestation-verification control plane, stored in a separate secret scope, and must not be shared with ordinary APIs or fleet workers. PostgreSQL role bootstrap accepts `trust_verifier_password` in `database/roles.sql`; MySQL DBAs must provision the equivalent account and the exact table grants before enabling the ledger.


## MySQL verifier account and table grants

Provision the dedicated account through the DBA secret process before exposing the trust manager. Replace `YOUR_DB` with the database name and inject passwords from the secret manager; never commit the concrete values. Example least-privilege grants:

```sql
CREATE USER IF NOT EXISTS 'kelson_trust_verifier'@'%' IDENTIFIED BY '<secret>';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_members TO 'kelson_trust_verifier'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_serving_admission_leases TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT, UPDATE ON `YOUR_DB`.keel_runtime_fleet_trust_policies TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT ON `YOUR_DB`.keel_runtime_fleet_trust_policy_events TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT, UPDATE ON `YOUR_DB`.keel_runtime_fleet_expected_host_identities TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT ON `YOUR_DB`.keel_runtime_fleet_expected_host_identity_events TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT, UPDATE ON `YOUR_DB`.keel_runtime_fleet_attestation_challenges TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT ON `YOUR_DB`.keel_runtime_fleet_host_attestations TO 'kelson_trust_verifier'@'%';
```

The ordinary `kelson_platform` account receives SELECT only on trust policies, policy events, expected-host identity projections/events and host-attestation receipts; it receives no challenge-table access and no insert/update privilege on any KF20 trust table. It separately retains its existing KF18/KF19 fleet/admission privileges. The verifier account must not receive broad schema privileges, `FILE`, `PROCESS`, `SUPER`, or DDL permissions.


For MySQL, the least-privilege account and table grants are provided as a reviewed template at `database/provisioning/mysql_kf20_trust_verifier.sql`. Replace `YOUR_DB` and inject the password placeholder through the DBA secret workflow before execution; the template is not safe to execute unedited.


## Administrative trust mutation authorization

KF20 policy installation/rotation and expected-host identity bind/rebind now require an injected `RuntimeFleetTrustAdminAuthorizer` and a bounded, unexpired `RuntimeFleetTrustAdminContext` with actor, approval reference and signed authorization evidence. There is no allow-all implementation. The organization must wire this port to its IAM/RBAC, MFA and change-approval system before enabling trust administration; absence of that provider prevents construction of the trust manager.
