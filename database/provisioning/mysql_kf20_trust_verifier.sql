-- KF20 MySQL principal bootstrap template.
-- Run as a DBA after KF19/KF20 migrations, against the intended schema.
-- Replace the password placeholder through the secret-management procedure;
-- never commit a real password or reuse this credential for a general API.
-- The migration files intentionally do not CREATE USER or GRANT global rights.

CREATE USER IF NOT EXISTS 'kelson_trust_verifier'@'%' IDENTIFIED BY '<INJECT_FROM_SECRET_MANAGER>';

-- The verifier can inspect membership/lease state and write only its trust ledger.
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_members TO 'kelson_trust_verifier'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_serving_admission_leases TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT, UPDATE ON `YOUR_DB`.keel_runtime_fleet_trust_policies TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT ON `YOUR_DB`.keel_runtime_fleet_trust_policy_events TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT, UPDATE ON `YOUR_DB`.keel_runtime_fleet_expected_host_identities TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT ON `YOUR_DB`.keel_runtime_fleet_expected_host_identity_events TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT, UPDATE ON `YOUR_DB`.keel_runtime_fleet_attestation_challenges TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT ON `YOUR_DB`.keel_runtime_fleet_host_attestations TO 'kelson_trust_verifier'@'%';

-- Ordinary platform runtime can inspect current trust evidence for admission,
-- but cannot issue challenges or mutate any trust policy/identity/receipt row.
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_trust_policies TO 'kelson_platform'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_trust_policy_events TO 'kelson_platform'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_expected_host_identities TO 'kelson_platform'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_expected_host_identity_events TO 'kelson_platform'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_host_attestations TO 'kelson_platform'@'%';

-- Do not grant challenge nonce/root columns to the key agent. KF23 receives
-- only column-scoped SELECT on authority_key/node_id/challenge_id/consumed_at.
-- Do not grant global privileges (FILE, PROCESS, SUPER, SYSTEM_USER, CREATE USER, DDL).

-- KF23 release-grant issuance also re-checks the live KF17/KF18/KF19 state.
-- Read-only inspection only; the verifier cannot mutate these projections.
GRANT SELECT ON `YOUR_DB`.keel_runtime_activation_heads TO 'kelson_trust_verifier'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_activation_events TO 'kelson_trust_verifier'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_heads TO 'kelson_trust_verifier'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_head_events TO 'kelson_trust_verifier'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_member_events TO 'kelson_trust_verifier'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_serving_nodes TO 'kelson_trust_verifier'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_serving_node_events TO 'kelson_trust_verifier'@'%';
-- KF23 lifecycle writes are limited to enrollment and one-way status changes.
-- Remove broad grants from installations that previously ran an older version
-- of this bootstrap. Do not restore table-wide UPDATE: digests, identities,
-- epochs and validity windows are immutable after enrollment.
REVOKE SELECT, INSERT, UPDATE ON `YOUR_DB`.keel_runtime_hpke_peer_certificates FROM 'kelson_trust_verifier'@'%';
REVOKE SELECT, INSERT, UPDATE ON `YOUR_DB`.keel_runtime_hpke_recipient_keys FROM 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT ON `YOUR_DB`.keel_runtime_hpke_peer_certificates TO 'kelson_trust_verifier'@'%';
GRANT UPDATE (status, revoked_at) ON `YOUR_DB`.keel_runtime_hpke_peer_certificates TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT ON `YOUR_DB`.keel_runtime_hpke_recipient_keys TO 'kelson_trust_verifier'@'%';
GRANT UPDATE (status, revoked_at) ON `YOUR_DB`.keel_runtime_hpke_recipient_keys TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT ON `YOUR_DB`.keel_runtime_hpke_key_agent_grants TO 'kelson_trust_verifier'@'%';
