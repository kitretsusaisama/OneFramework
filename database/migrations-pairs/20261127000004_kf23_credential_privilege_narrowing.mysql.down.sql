-- Restore the pre-KF23 table-wide update grants.
REVOKE UPDATE (status, revoked_at) ON `YOUR_DB`.keel_runtime_hpke_peer_certificates FROM 'kelson_trust_verifier'@'%';
REVOKE UPDATE (status, revoked_at) ON `YOUR_DB`.keel_runtime_hpke_recipient_keys FROM 'kelson_trust_verifier'@'%';
GRANT UPDATE ON `YOUR_DB`.keel_runtime_hpke_peer_certificates TO 'kelson_trust_verifier'@'%';
GRANT UPDATE ON `YOUR_DB`.keel_runtime_hpke_recipient_keys TO 'kelson_trust_verifier'@'%';
