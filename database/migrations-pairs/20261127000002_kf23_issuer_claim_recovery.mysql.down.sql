-- Stop issuer instances first. This removes persisted claim snapshots and
-- reverts to exact-claims-only reconciliation for pre-existing grants.
ALTER TABLE eghil_runtime_hpke_key_agent_grants
  DROP CHECK ck_kf23_claims_canonical_json_size,
  DROP COLUMN claims_canonical_json;
