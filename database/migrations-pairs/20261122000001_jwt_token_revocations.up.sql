-- KF09: issuer-scoped JWT revocation tombstones. `jti` remains reusable for
-- ordinary requests until explicit revocation; rows expire with the token.
CREATE TABLE jwt_token_revocations (
    issuer VARCHAR(512) COLLATE "C" NOT NULL,
    jti VARCHAR(128) COLLATE "C" NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (issuer, jti),
    CONSTRAINT ck_jwt_revocation_expiry CHECK (expires_at > revoked_at)
);
CREATE INDEX ix_jwt_token_revocations_expiry
    ON jwt_token_revocations (expires_at, issuer, jti);
