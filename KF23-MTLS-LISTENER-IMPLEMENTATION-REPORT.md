# KF23 Mandatory-mTLS Key-Agent Listener — Implementation Report

## Scope

Implemented a feature-gated HTTPS/mTLS listener inside the existing
`platform/keel-runtime-control` Cargo package. No Cargo package, workspace
member, KF milestone, or database migration was added.

Feature:
- `key-agent-server`

Source:
- `platform/keel-runtime-control/src/hpke_key_agent_listener.rs`

## Implemented behavior

1. Builds a rustls server configuration with TLS 1.3 only.
2. Requires client certificates using `WebPkiClientVerifier` and explicit
   client CA roots.
3. Reads the authenticated leaf certificate from the completed rustls TLS
   session, hashes its DER bytes with SHA-256, and resolves that fingerprint
   through `KeyAgentPeerIdentityResolver`.
4. Constructs `AuthenticatedKeyAgentPeer` only after certificate validation
   and active certificate-to-host resolution. Request headers and JSON never
   provide authenticated host identity.
5. Exposes only `POST /v1/hpke/open` over HTTP/1.1.
6. Rejects duplicate grant/content-length/content-type/accept headers,
   transfer-encoding, content-encoding, wrong media types, wrong route/method,
   non-HTTP/1.1 requests, and mismatched content length.
7. Enforces a 32 KiB request body cap, 8 KiB header budget, 32-header limit,
   5-second TLS handshake timeout, 10-second body timeout, 30-second
   connection timeout, and a configurable bounded concurrent-connection
   semaphore (1–4096).
8. Closes new sockets when admission is saturated and drains accepted
   connections after shutdown.
9. Returns the fixed 32-byte DEK response with grant/envelope correlation
   headers and `Cache-Control: no-store` / `Pragma: no-cache`.
10. Maps service errors to bounded HTTP statuses without returning internal
    error detail.

## Verification performed in this environment

- 41 KF23 pytest source/workflow regression tests passed.
- 6 Python unittest workflow checks passed.
- 136 KF23 static source invariants passed.
- 173 TOML files parsed.
- All GitHub Actions YAML files parsed.
- Qualification shell script passed `bash -n`.
- 102 Cargo manifests unchanged.
- 79 workspace members unchanged.
- 475 locked package/version tuples unchanged.
- No new Cargo package or KF milestone.

## Not verified

The environment has no `cargo`, `rustc`, `rustfmt`, PostgreSQL, MySQL,
Docker, or Podman executable. Therefore this report does not claim:

- Rust compilation, Rust unit-test execution, rustfmt, or Clippy success.
- A live TLS handshake or client-certificate integration test.
- A concrete database-backed `KeyAgentPeerIdentityResolver`.
- RFC 9180 HPKE known-answer tests or a production HPKE implementation.
- HSM/TEE/PKCS#11-backed recipient private-key operations.
- HSM-backed TLS server signing. The current listener accepts `PrivateKeyDer`
  and rustls may hold the server private key in process memory.
- End-to-end DEK delivery, allocator-level response-buffer zeroization,
  performance, chaos, penetration, or hardware qualification.

The HTTP response requires a transient `Bytes` transport buffer. The
`KeyAgentOpenResult` itself is zeroizing, but allocator-level zeroization of
the HTTP transport copy is not guaranteed. This is explicitly retained as a
qualification risk.

## Next required work

1. Implement PostgreSQL and MySQL `KeyAgentPeerIdentityResolver` adapters using
   live credential status/epoch checks and exact certificate-to-host binding.
2. Execute `cargo check`, `cargo test`, and Clippy for `key-agent-server` in CI.
3. Add real TLS integration tests: trusted client, untrusted client, missing
   client certificate, revoked certificate, wrong host mapping, oversized
   request, timeout, and graceful shutdown.
4. Implement and qualify the RFC 9180 provider against known-answer vectors.
5. Integrate the provider with HSM/TEE/PKCS#11 protected key custody.
6. Prove the complete mTLS -> host mapping -> capability -> durable replay ->
   HPKE open -> terminal audit -> 32-byte response path.

## Milestone disposition

- KF23.07 remains PARTIAL: listener source now exists, but the DB-backed peer
  resolver, HPKE implementation, protected key custody, and composed runtime
  qualification remain incomplete.
- KF23.12 remains BLOCKED: source guards pass, but live TLS, cryptographic,
  database, chaos, load, and adversarial runtime qualification has not passed.
- KF23.15 remains PARTIAL: the dedicated mTLS listener source exists; edge
  listener separation and H2/H3/edge qualification remain outstanding.
