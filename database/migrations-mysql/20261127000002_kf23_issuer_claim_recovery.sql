-- KF23 issuer crash recovery: retain the exact canonical claims for the
-- challenge so a restarted issuer can re-sign the original capability after
-- a COMMIT acknowledgement is lost. This stores public claims, never key bytes.
ALTER TABLE eghil_runtime_hpke_key_agent_grants
  ADD COLUMN claims_canonical_json LONGBLOB NULL,
  ADD CONSTRAINT ck_kf23_claims_canonical_json_size
    CHECK (claims_canonical_json IS NULL OR OCTET_LENGTH(claims_canonical_json) BETWEEN 2 AND 16384);
