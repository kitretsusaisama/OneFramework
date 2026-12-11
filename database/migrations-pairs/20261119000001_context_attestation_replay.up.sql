-- Cluster-wide replay protection for signed host ExecutionContext attestations.
-- This is global platform security state: it is not tenant-scoped and is only
-- accessible through the dedicated eghil_platform role.

CREATE TABLE IF NOT EXISTS eghil_context_replay_nonces (
    issuer_id  varchar(128) NOT NULL,
    nonce      varchar(32)  NOT NULL,
    expires_at timestamptz  NOT NULL,
    created_at timestamptz  NOT NULL DEFAULT now(),
    CONSTRAINT pk_keel_context_replay_nonces PRIMARY KEY (issuer_id, nonce),
    CONSTRAINT ck_keel_context_replay_issuer CHECK (length(issuer_id) BETWEEN 1 AND 128),
    CONSTRAINT ck_keel_context_replay_nonce CHECK (nonce ~ '^[0-9a-f]{32}$')
);

CREATE INDEX IF NOT EXISTS ix_keel_context_replay_expiry
    ON eghil_context_replay_nonces (expires_at);

ALTER TABLE eghil_context_replay_nonces ENABLE ROW LEVEL SECURITY;
ALTER TABLE eghil_context_replay_nonces FORCE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS platform_only_context_replay_nonces ON eghil_context_replay_nonces;
CREATE POLICY platform_only_context_replay_nonces
    ON eghil_context_replay_nonces
    USING (current_user = 'eghil_platform')
    WITH CHECK (current_user = 'eghil_platform');

REVOKE ALL ON eghil_context_replay_nonces FROM PUBLIC;
GRANT SELECT, INSERT, UPDATE, DELETE ON eghil_context_replay_nonces TO eghil_platform;
