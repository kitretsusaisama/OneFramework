from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LISTENER = (ROOT / "platform/eghil-runtime-control/src/hpke_key_agent_listener.rs").read_text()
MANIFEST = (ROOT / "platform/eghil-runtime-control/Cargo.toml").read_text()
LIB = (ROOT / "platform/eghil-runtime-control/src/lib.rs").read_text()
WORKFLOW = (ROOT / ".github/workflows/kf20-production-qualification.yml").read_text()
QUALIFICATION = (ROOT / "scripts/kf23_qualification.sh").read_text()
PG_ADAPTER = (ROOT / "crates/adapters/src/database/postgres/hpke_key_agent.rs").read_text()
MYSQL_ADAPTER = (ROOT / "crates/adapters/src/database/mysql/hpke_key_agent.rs").read_text()
SERVER = (ROOT / "platform/eghil-runtime-control/src/hpke_key_agent_server.rs").read_text()
CONTRACTS = (ROOT / "platform/eghil-contracts/src/key_agent.rs").read_text()


def test_listener_builds_mandatory_client_certificate_verifier():
    assert "WebPkiClientVerifier::builder(Arc::new(roots))" in LISTENER
    assert ".with_client_cert_verifier(verifier)" in LISTENER
    assert "builder_with_protocol_versions(&[&rustls::version::TLS13])" in LISTENER


def test_peer_identity_comes_from_verified_tls_certificate_not_http_headers():
    assert ".peer_certificates()" in LISTENER
    assert "hex_sha256(leaf.as_ref())" in LISTENER
    assert "resolve_active_host(&certificate_digest)" in LISTENER
    assert "AuthenticatedKeyAgentPeer::from_verified_mtls" in LISTENER
    assert "x-kf23-host-identity" not in LISTENER


def test_listener_is_fixed_route_http11_and_rejects_ambiguous_transport_headers():
    assert 'const ROUTE: &str = "/v1/hpke/open"' in LISTENER
    assert "request.version() != hyper::Version::HTTP_11" in LISTENER
    assert "headers.get_all(CONTENT_LENGTH).iter().count() != 1" in LISTENER
    assert "headers.contains_key(hyper::header::TRANSFER_ENCODING)" in LISTENER
    assert "headers.contains_key(hyper::header::CONTENT_ENCODING)" in LISTENER
    assert "headers.get_all(CONTENT_TYPE).iter().count() != 1" in LISTENER
    assert "headers.get_all(ACCEPT).iter().count() != 1" in LISTENER


def test_listener_enforces_body_header_connection_and_handshake_budgets():
    assert "MAX_REQUEST_BYTES: usize = 32 * 1024" in LISTENER
    assert "MAX_HEADER_BYTES: usize = 8 * 1024" in LISTENER
    assert "MAX_HEADER_COUNT: usize = 32" in LISTENER
    assert "TLS_HANDSHAKE_TIMEOUT" in LISTENER
    assert "REQUEST_BODY_TIMEOUT" in LISTENER
    assert "CONNECTION_TIMEOUT" in LISTENER
    assert "Limited::new(request.into_body(), MAX_REQUEST_BYTES)" in LISTENER


def test_listener_has_bounded_admission_and_drains_inflight_connections():
    assert "Semaphore::new(config.max_concurrent_connections)" in LISTENER
    assert "try_acquire_owned()" in LISTENER
    assert "drop(socket)" in LISTENER
    assert "while let Some(joined) = connections.join_next().await" in LISTENER


def test_key_material_and_dek_are_not_debug_formatted():
    assert '.field("server_private_key", &"[REDACTED]")' in LISTENER
    assert "opened.as_bytes()" in LISTENER
    assert "format!(\"{opened" not in LISTENER
    assert "RESPONSE_MEDIA_TYPE" in LISTENER
    assert 'headers.insert("cache-control", "no-store"' in LISTENER
    assert 'headers.insert("pragma", "no-cache"' in LISTENER


def test_listener_is_feature_gated_inside_existing_package():
    assert 'key-agent-server = ["encrypted-artifacts"' in MANIFEST
    assert 'pub mod hpke_key_agent_listener;' in LIB
    assert "pub use hpke_key_agent_listener" in LIB
    assert "hyper = { version = \"=1.12.0\"" in MANIFEST
    assert "tokio-rustls = { version = \"=0.26.6\"" in MANIFEST


def test_ci_compiles_tests_and_lints_real_listener_feature():
    assert "--features key-agent-server --all-targets" in WORKFLOW
    assert "cargo test --locked -p eghil-runtime-control --features key-agent-server" in WORKFLOW
    assert "cargo clippy --locked -p eghil-runtime-control --features key-agent-server" in WORKFLOW
    assert "cargo check --locked -p eghil-runtime-control --features key-agent-server --all-targets" in QUALIFICATION


def test_peer_identity_resolver_is_available_without_enabling_http_listener():
    assert "pub trait KeyAgentPeerIdentityResolver" in CONTRACTS
    assert 'pub use hpke_key_agent_server' in LIB
    assert 'KeyAgentPeerIdentityResolver' in LIB
    assert 'key-agent-server = ["encrypted-artifacts"' in MANIFEST


def test_postgres_resolver_uses_dedicated_agent_pool_and_live_credential_state():
    resolver = PG_ADAPTER.split("impl KeyAgentPeerIdentityResolver for PgHpkeKeyAgentStore", 1)[1]
    assert ".fetch_optional(&self.agent_pool)" in resolver
    assert "c.status='active' AND c.revoked_at IS NULL" in resolver
    assert "c.not_before<=clock_timestamp()" in resolver
    assert "c.not_after>clock_timestamp()" in resolver
    assert "i.host_identity_sha256=c.host_identity_sha256" in resolver
    assert "current_user::text='eghil_key_agent'" in resolver
    assert "is_lowercase_sha256(&identity.host_identity_sha256)" in resolver


def test_mysql_resolver_uses_dedicated_agent_pool_and_live_credential_state():
    resolver = MYSQL_ADAPTER.split("impl KeyAgentPeerIdentityResolver for MySqlHpkeKeyAgentStore", 1)[1]
    assert ".fetch_optional(&self.agent_pool)" in resolver
    assert "c.status='active' AND c.revoked_at IS NULL" in resolver
    assert "c.not_before<=UTC_TIMESTAMP(6)" in resolver
    assert "c.not_after>UTC_TIMESTAMP(6)" in resolver
    assert "i.host_identity_sha256=c.host_identity_sha256" in resolver
    assert "SUBSTRING_INDEX(CURRENT_USER(),'@',1)='eghil_key_agent'" in resolver
    assert "is_lowercase_sha256(&identity.host_identity_sha256)" in resolver


def test_database_regression_fixtures_cover_peer_lookup_rotation_revocation():
    assert PG_ADAPTER.count("impl KeyAgentPeerIdentityResolver for PgHpkeKeyAgentStore") == 1
    assert MYSQL_ADAPTER.count("impl KeyAgentPeerIdentityResolver for MySqlHpkeKeyAgentStore") == 1
    test_source = (ROOT / "crates/adapters/tests/kf20_fleet_trust_tests.rs").read_text()
    assert test_source.count("a TLS-verified certificate must resolve only to its current enrolled host identity") == 2
    assert test_source.count("a rotated certificate must stop resolving immediately") == 2
    assert test_source.count("a revoked certificate must stop resolving immediately") == 2


def test_mtls_peer_resolution_carries_database_scope_into_protected_key_lookup():
    assert "pub struct ResolvedKeyAgentPeerIdentity" in CONTRACTS
    assert "pub authority_key: String" in CONTRACTS
    assert "pub node_id: String" in CONTRACTS
    assert "peer.authority_key()" in SERVER
    assert "peer.node_id()" in SERVER
    assert "ResolvedKeyAgentPeerIdentity" in PG_ADAPTER
    assert "SELECT c.authority_key, c.node_id, c.host_identity_sha256" in PG_ADAPTER
    assert "ResolvedKeyAgentPeerIdentity" in MYSQL_ADAPTER
    assert "SELECT c.authority_key, c.node_id, c.host_identity_sha256" in MYSQL_ADAPTER


def test_replay_ledger_cross_checks_authenticated_peer_scope_against_durable_binding():
    pg = PG_ADAPTER.split("impl ArtifactKeyAgentReplayLedger for PgHpkeKeyAgentStore", 1)[1].split("impl ArtifactKeyAgentAudit", 1)[0]
    mysql = MYSQL_ADAPTER.split("impl ArtifactKeyAgentReplayLedger for MySqlHpkeKeyAgentStore", 1)[1].split("impl ArtifactKeyAgentAudit", 1)[0]
    for source in (pg, mysql):
        assert "peer.authority_key() != authority_key" in source
        assert "peer.node_id() != node_id" in source
