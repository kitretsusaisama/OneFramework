-- MySQL 8: binary collations preserve exact issuer/subject identity.
CREATE TABLE jwt_subject_revocations (
    issuer VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    subject VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    revoked_before BIGINT NOT NULL,
    updated_at DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    PRIMARY KEY (issuer, subject),
    CONSTRAINT ck_jwt_subject_revocation_threshold CHECK (revoked_before > 0)
) ENGINE=InnoDB ROW_FORMAT=DYNAMIC;
