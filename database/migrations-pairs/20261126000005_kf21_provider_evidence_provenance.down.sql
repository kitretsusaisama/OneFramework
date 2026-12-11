ALTER TABLE eghil_runtime_fleet_host_attestations
    DROP CONSTRAINT IF EXISTS ck_kf21_provider_evidence_all_or_none,
    DROP COLUMN IF EXISTS evidence_verifier_version,
    DROP COLUMN IF EXISTS evidence_verifier_id,
    DROP COLUMN IF EXISTS evidence_sha256,
    DROP COLUMN IF EXISTS evidence_format,
    DROP COLUMN IF EXISTS evidence_provider_id,
    DROP COLUMN IF EXISTS provider_signature_envelope_json,
    DROP COLUMN IF EXISTS provider_signed_statement,
    DROP COLUMN IF EXISTS provider_statement_sha256;
