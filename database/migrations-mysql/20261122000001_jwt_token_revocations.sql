-- MySQL 8: binary collations preserve exact issuer/JTI identity.
CREATE TABLE jwt_token_revocations (
    issuer VARCHAR(512) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    jti VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
    expires_at DATETIME(6) NOT NULL,
    revoked_at DATETIME(6) NOT NULL,
    PRIMARY KEY (issuer, jti),
    KEY ix_jwt_token_revocations_expiry (expires_at),
    CONSTRAINT ck_jwt_revocation_expiry CHECK (expires_at > revoked_at)
) ENGINE=InnoDB ROW_FORMAT=DYNAMIC;
