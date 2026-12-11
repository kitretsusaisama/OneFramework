-- KF23 MySQL rollback. Stop the issuer/key-agent and drain all live grants first.
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_fleet_host_attestations FROM 'eghil_key_agent'@'%';
REVOKE SELECT (authority_key,node_id,challenge_id,consumed_at) ON `YOUR_DB`.eghil_runtime_fleet_attestation_challenges FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_fleet_trust_policies FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_fleet_expected_host_identities FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_fleet_heads FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_fleet_head_events FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_fleet_members FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_fleet_member_events FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_activation_heads FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_activation_events FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_serving_nodes FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_serving_node_events FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_serving_admission_leases FROM 'eghil_key_agent'@'%';
REVOKE UPDATE (updated_at) ON `YOUR_DB`.eghil_runtime_fleet_expected_host_identities FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_hpke_peer_certificates FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_hpke_recipient_keys FROM 'eghil_key_agent'@'%';
REVOKE SELECT ON `YOUR_DB`.eghil_runtime_hpke_key_agent_grants FROM 'eghil_key_agent'@'%';
REVOKE UPDATE (consumed_at) ON `YOUR_DB`.eghil_runtime_hpke_key_agent_grants FROM 'eghil_key_agent'@'%';
REVOKE INSERT ON `YOUR_DB`.eghil_runtime_hpke_key_agent_audit FROM 'eghil_key_agent'@'%';

DROP TRIGGER IF EXISTS trg_kf23_key_agent_audit_no_delete;
DROP TRIGGER IF EXISTS trg_kf23_key_agent_audit_no_update;
DROP TRIGGER IF EXISTS trg_kf23_grant_consume_once;
DROP TABLE IF EXISTS eghil_runtime_hpke_key_agent_audit;
DROP TABLE IF EXISTS eghil_runtime_hpke_key_agent_grants;
DROP TABLE IF EXISTS eghil_runtime_hpke_recipient_keys;
DROP TABLE IF EXISTS eghil_runtime_hpke_peer_certificates;
