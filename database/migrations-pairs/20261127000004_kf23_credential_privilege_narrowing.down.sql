-- Roll back to the broader grant made by 20261127000001.
REVOKE UPDATE (status,revoked_at)
  ON keel_runtime_hpke_peer_certificates,keel_runtime_hpke_recipient_keys
  FROM eghil_trust_verifier;
GRANT UPDATE ON keel_runtime_hpke_peer_certificates,keel_runtime_hpke_recipient_keys
  TO eghil_trust_verifier;
