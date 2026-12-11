-- KF23 privilege narrowing for existing installs of 20261127000001.
-- Preserve SELECT/INSERT enrollment duties, but remove table-wide UPDATE and
-- retain only the lifecycle columns needed for one-way status transitions.
REVOKE UPDATE ON eghil_runtime_hpke_peer_certificates,eghil_runtime_hpke_recipient_keys
  FROM eghil_trust_verifier;
GRANT UPDATE (status,revoked_at)
  ON eghil_runtime_hpke_peer_certificates,eghil_runtime_hpke_recipient_keys
  TO eghil_trust_verifier;
