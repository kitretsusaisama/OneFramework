-- KF23 issuer crash recovery: retain the exact canonical claims for the
-- challenge so a restarted issuer can re-sign the original capability after
-- a COMMIT acknowledgement is lost. The claims are public authorization
-- metadata, not a private key or DEK; they remain protected by the issuer role.
ALTER TABLE eghil_runtime_hpke_key_agent_grants
  ADD COLUMN claims_canonical_json BYTEA;

ALTER TABLE eghil_runtime_hpke_key_agent_grants
  ADD CONSTRAINT ck_kf23_claims_canonical_json_size
  CHECK (claims_canonical_json IS NULL OR octet_length(claims_canonical_json) BETWEEN 2 AND 16384);
