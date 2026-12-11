-- KF21: retain exact signed provider statement and evidence provenance, not raw evidence.
ALTER TABLE eghil_runtime_fleet_host_attestations
    ADD COLUMN provider_statement_sha256 CHAR(64) NULL,
    ADD COLUMN provider_signed_statement MEDIUMBLOB NULL,
    ADD COLUMN provider_signature_envelope_json TEXT NULL,
    ADD COLUMN evidence_provider_id VARCHAR(64) NULL,
    ADD COLUMN evidence_format VARCHAR(96) NULL,
    ADD COLUMN evidence_sha256 CHAR(64) NULL,
    ADD COLUMN evidence_verifier_id VARCHAR(128) NULL,
    ADD COLUMN evidence_verifier_version VARCHAR(64) NULL,
    ADD CONSTRAINT ck_kf21_provider_evidence_all_or_none CHECK (
        (provider_statement_sha256 IS NULL AND provider_signed_statement IS NULL
         AND provider_signature_envelope_json IS NULL AND evidence_provider_id IS NULL
         AND evidence_format IS NULL AND evidence_sha256 IS NULL
         AND evidence_verifier_id IS NULL AND evidence_verifier_version IS NULL)
        OR
        (provider_statement_sha256 IS NOT NULL AND provider_statement_sha256 REGEXP '^[0-9a-f]{64}$'
         AND provider_signed_statement IS NOT NULL
         AND OCTET_LENGTH(provider_signed_statement) BETWEEN 1 AND 65536
         AND provider_signature_envelope_json IS NOT NULL
         AND CHAR_LENGTH(provider_signature_envelope_json) BETWEEN 1 AND 4096
         AND evidence_provider_id IS NOT NULL AND CHAR_LENGTH(evidence_provider_id) BETWEEN 1 AND 64
         AND evidence_format IS NOT NULL AND CHAR_LENGTH(evidence_format) BETWEEN 1 AND 96
         AND evidence_sha256 IS NOT NULL AND evidence_sha256 REGEXP '^[0-9a-f]{64}$'
         AND evidence_verifier_id IS NOT NULL AND CHAR_LENGTH(evidence_verifier_id) BETWEEN 1 AND 128
         AND evidence_verifier_version IS NOT NULL AND CHAR_LENGTH(evidence_verifier_version) BETWEEN 1 AND 64)
    );
