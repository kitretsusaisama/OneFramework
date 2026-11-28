-- KF09: subject-wide JWT invalidation after password reset or credential compromise.
CREATE TABLE jwt_subject_revocations (
    issuer VARCHAR(512) COLLATE "C" NOT NULL,
    subject VARCHAR(128) COLLATE "C" NOT NULL,
    revoked_before BIGINT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    PRIMARY KEY (issuer, subject),
    CONSTRAINT ck_jwt_subject_revocation_threshold CHECK (revoked_before > 0)
);
