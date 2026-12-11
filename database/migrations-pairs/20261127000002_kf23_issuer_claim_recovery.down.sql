-- Stop issuer instances first. This removes persisted claim snapshots and
-- reverts to exact-claims-only reconciliation for pre-existing grants.
ALTER TABLE eghil_runtime_hpke_key_agent_grants
  DROP CONSTRAINT IF EXISTS ck_kf23_claims_canonical_json_size;
ALTER TABLE eghil_runtime_hpke_key_agent_grants
  DROP COLUMN IF EXISTS claims_canonical_json;
