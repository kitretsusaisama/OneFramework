-- KF23 MySQL rollback. Stop the issuer/key-agent and drain all live grants first.
REVOKE SELECT ON `YOUR_DB`.keel_runtime_fleet_host_attestations FROM 'kelson_key_agent'@'%';
REVOKE SELECT (authority_key,node_id,challenge_id,consumed_at) ON `YOUR_DB`.keel_runtime_fleet_attestation_challenges FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_fleet_trust_policies FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_fleet_expected_host_identities FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_fleet_heads FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_fleet_head_events FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_fleet_members FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_fleet_member_events FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_activation_heads FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_activation_events FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_serving_nodes FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_serving_node_events FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_serving_admission_leases FROM 'kelson_key_agent'@'%';
REVOKE UPDATE (updated_at) ON `YOUR_DB`.keel_runtime_fleet_expected_host_identities FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_hpke_peer_certificates FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_hpke_recipient_keys FROM 'kelson_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.keel_runtime_hpke_key_agent_grants FROM 'kelson_key_agent'@'%';
REVOKE UPDATE (consumed_at) ON `YOUR_DB`.keel_runtime_hpke_key_agent_grants FROM 'kelson_key_agent'@'%';
REVOKE INSERT ON `YOUR_DB`.keel_runtime_hpke_key_agent_audit FROM 'kelson_key_agent'@'%';

DROP TRIGGER IF EXISTS trg_kf23_key_agent_audit_no_delete;
DROP TRIGGER IF EXISTS trg_kf23_key_agent_audit_no_update;
DROP TRIGGER IF EXISTS trg_kf23_grant_consume_once;
DROP TABLE IF EXISTS keel_runtime_hpke_key_agent_audit;
DROP TABLE IF EXISTS keel_runtime_hpke_key_agent_grants;
DROP TABLE IF EXISTS keel_runtime_hpke_recipient_keys;
DROP TABLE IF EXISTS keel_runtime_hpke_peer_certificates;
