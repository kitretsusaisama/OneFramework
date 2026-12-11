-- Restore the pre-KF23 table-wide update grants.
REVOKE UPDATE (status, revoked_at) ON `YOUR_DB`.eghil_runtime_hpke_peer_certificates FROM 'eghil_trust_verifier'@'%';
REVOKE UPDATE (status, revoked_at) ON `YOUR_DB`.eghil_runtime_hpke_recipient_keys FROM 'eghil_trust_verifier'@'%';
GRANT UPDATE ON `YOUR_DB`.eghil_runtime_hpke_peer_certificates TO 'eghil_trust_verifier'@'%';
GRANT UPDATE ON `YOUR_DB`.eghil_runtime_hpke_recipient_keys TO 'eghil_trust_verifier'@'%';
