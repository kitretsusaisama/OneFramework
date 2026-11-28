-- KF23 MySQL key-agent least-privilege account provisioning.
-- Prerequisite: MySQL 8.0.22+ / InnoDB. Inject the password through the
-- deployment secret manager; do not reuse trust-verifier or platform credentials.
-- Replace YOUR_DB and the password placeholder before execution.

CREATE USER IF NOT EXISTS 'kelson_key_agent'@'%' IDENTIFIED BY '<INJECT_FROM_SECRET_MANAGER>';
REVOKE ALL PRIVILEGES, GRANT OPTION FROM 'kelson_key_agent'@'%';

-- Read-only authority snapshot. FOR SHARE is SELECT-only on MySQL 8.0.22+.
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_host_attestations TO 'kelson_key_agent'@'%';
GRANT SELECT (authority_key,node_id,challenge_id,consumed_at)
  ON `YOUR_DB`.keel_runtime_fleet_attestation_challenges TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_trust_policies TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_expected_host_identities TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_heads TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_head_events TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_members TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_fleet_member_events TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_activation_heads TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_activation_events TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_serving_nodes TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_serving_node_events TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_serving_admission_leases TO 'kelson_key_agent'@'%';

-- MySQL cannot express lock-only RLS. This one metadata column is writable only
-- so the agent can take FOR UPDATE on the FK parent identity row; never grant
-- UPDATE(identity_epoch), host_identity_sha256, or any other security field.
GRANT UPDATE (updated_at) ON `YOUR_DB`.keel_runtime_fleet_expected_host_identities TO 'kelson_key_agent'@'%';

-- KF23 key registry and single-use grant: the agent can consume, not issue.
GRANT SELECT ON `YOUR_DB`.keel_runtime_hpke_peer_certificates TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_hpke_recipient_keys TO 'kelson_key_agent'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_hpke_key_agent_grants TO 'kelson_key_agent'@'%';
GRANT UPDATE (consumed_at) ON `YOUR_DB`.keel_runtime_hpke_key_agent_grants TO 'kelson_key_agent'@'%';
GRANT INSERT ON `YOUR_DB`.keel_runtime_hpke_key_agent_audit TO 'kelson_key_agent'@'%';

-- KF20's earlier bootstrap grants table-wide UPDATE on these tables. Revoke
-- those broad rights before granting the KF23 lifecycle-only columns; MySQL
-- privileges are additive, so a column grant alone does not narrow a table grant.
REVOKE SELECT, INSERT, UPDATE ON `YOUR_DB`.keel_runtime_hpke_peer_certificates FROM 'kelson_trust_verifier'@'%';
REVOKE SELECT, INSERT, UPDATE ON `YOUR_DB`.keel_runtime_hpke_recipient_keys FROM 'kelson_trust_verifier'@'%';
-- The trust verifier may enroll/rotate credentials and may update only status
-- and revoked_at for existing rows. Identity, key digest, public-key digest,
-- epoch and validity fields remain immutable to this principal.
GRANT SELECT, INSERT ON `YOUR_DB`.keel_runtime_hpke_peer_certificates TO 'kelson_trust_verifier'@'%';
GRANT UPDATE (status, revoked_at) ON `YOUR_DB`.keel_runtime_hpke_peer_certificates TO 'kelson_trust_verifier'@'%';
GRANT SELECT, INSERT ON `YOUR_DB`.keel_runtime_hpke_recipient_keys TO 'kelson_trust_verifier'@'%';
GRANT UPDATE (status, revoked_at) ON `YOUR_DB`.keel_runtime_hpke_recipient_keys TO 'kelson_trust_verifier'@'%';

-- The trust verifier writes lifecycle event receipts; platform audit readers inspect them.
GRANT SELECT, INSERT ON `YOUR_DB`.keel_runtime_hpke_key_lifecycle_events TO 'kelson_trust_verifier'@'%';
GRANT SELECT ON `YOUR_DB`.keel_runtime_hpke_key_lifecycle_events TO 'kelson_platform'@'%';
REVOKE ALL PRIVILEGES ON `YOUR_DB`.keel_runtime_hpke_key_lifecycle_events FROM 'kelson_key_agent'@'%';
