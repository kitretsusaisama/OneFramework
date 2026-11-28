-- KF23 MySQL privilege narrowing for existing installations.
-- Remove table-wide UPDATE inherited from the older KF20 bootstrap. Preserve
-- SELECT/INSERT grants and permit only one-way lifecycle status columns.
REVOKE UPDATE ON `YOUR_DB`.keel_runtime_hpke_peer_certificates FROM 'kelson_trust_verifier'@'%';
REVOKE UPDATE ON `YOUR_DB`.keel_runtime_hpke_recipient_keys FROM 'kelson_trust_verifier'@'%';
GRANT UPDATE (status, revoked_at) ON `YOUR_DB`.keel_runtime_hpke_peer_certificates TO 'kelson_trust_verifier'@'%';
GRANT UPDATE (status, revoked_at) ON `YOUR_DB`.keel_runtime_hpke_recipient_keys TO 'kelson_trust_verifier'@'%';
