-- KF21: retain the exact provider-broker attestation and provenance with the
-- serving-host receipt. Raw native evidence is NOT persisted; only its digest.
ALTER TABLE eghil_runtime_fleet_host_attestations
    ADD COLUMN provider_statement_sha256 CHAR(64),
    ADD COLUMN provider_signed_statement BYTEA,
    ADD COLUMN provider_signature_envelope_json TEXT,
    ADD COLUMN evidence_provider_id VARCHAR(64),
    ADD COLUMN evidence_format VARCHAR(96),
    ADD COLUMN evidence_sha256 CHAR(64),
    ADD COLUMN evidence_verifier_id VARCHAR(128),
    ADD COLUMN evidence_verifier_version VARCHAR(64),
    ADD CONSTRAINT ck_kf21_provider_evidence_all_or_none CHECK (
        (provider_statement_sha256 IS NULL AND provider_signed_statement IS NULL
         AND provider_signature_envelope_json IS NULL AND evidence_provider_id IS NULL
         AND evidence_format IS NULL AND evidence_sha256 IS NULL
         AND evidence_verifier_id IS NULL AND evidence_verifier_version IS NULL)
        OR
        (provider_statement_sha256 IS NOT NULL AND provider_statement_sha256 ~ '^[0-9a-f]{64}$'
         AND provider_signed_statement IS NOT NULL
         AND octet_length(provider_signed_statement) BETWEEN 1 AND 65536
         AND provider_signature_envelope_json IS NOT NULL
         AND length(provider_signature_envelope_json) BETWEEN 1 AND 4096
         AND evidence_provider_id IS NOT NULL AND length(evidence_provider_id) BETWEEN 1 AND 64
         AND evidence_format IS NOT NULL AND length(evidence_format) BETWEEN 1 AND 96
         AND evidence_sha256 IS NOT NULL AND evidence_sha256 ~ '^[0-9a-f]{64}$'
         AND evidence_verifier_id IS NOT NULL AND length(evidence_verifier_id) BETWEEN 1 AND 128
         AND evidence_verifier_version IS NOT NULL AND length(evidence_verifier_version) BETWEEN 1 AND 64)
    );

COMMENT ON COLUMN eghil_runtime_fleet_host_attestations.provider_signed_statement IS
    'KF21 canonical provider identity statement; raw native evidence is intentionally not stored';
COMMENT ON COLUMN eghil_runtime_fleet_host_attestations.evidence_sha256 IS
    'KF21 SHA-256 of exact raw native evidence bytes presented to the provider verifier';
