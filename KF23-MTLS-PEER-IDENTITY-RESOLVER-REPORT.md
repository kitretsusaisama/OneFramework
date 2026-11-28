# KF23 mTLS Peer-Identity Resolver — Implementation Report

**Date:** 27 November 2026  
**Scope:** Close the concrete peer-identity lookup gap in the existing KF23 mTLS listener.  
**Package policy:** No new Cargo package, workspace member, Cargo manifest, external dependency, migration, or KF milestone ID.

## Implemented

1. Added `KeyAgentPeerIdentityResolver` to the encrypted-artifact server core (`hpke_key_agent_server.rs`) rather than defining it in the HTTP listener. The PostgreSQL/MySQL persistence adapters can implement the port while depending only on `encrypted-artifacts`; they do not need to enable HTTP/TLS server features.
2. Implemented the port on the existing `PgHpkeKeyAgentStore` and `MySqlHpkeKeyAgentStore` types. Both use only their dedicated `agent_pool`, never the more privileged issuer pool.
3. Both lookups require the authenticated DB principal to be `kelson_key_agent`.
4. Both lookups require an exact lowercase 64-character SHA-256 certificate fingerprint, active credential status, a null revocation timestamp, and a live `not_before` / `not_after` interval evaluated using database time.
5. Both queries join the certificate record to the current `keel_runtime_fleet_expected_host_identities` row and require the recorded host identity digest to match the current digest. Unknown, rotated, retired, revoked, expired, future-dated, stale-host, malformed, and wrong-role cases fail closed.
6. Added ignored live PostgreSQL/MySQL integration-test scenarios for successful resolution, unknown and uppercase digest rejection, successful mapping after certificate rotation, rejection of the retired predecessor, and rejection after revocation.
7. Added Python source regressions and three new static source invariants.

## Security and operational properties

- No HTTP header or request JSON is involved in mapping a TLS peer to a host identity.
- The mTLS listener still obtains the leaf certificate directly from the completed rustls session, hashes its DER representation, and calls the resolver before constructing the authenticated peer context.
- The resolver performs no cache lookup. Each new TLS connection performs a database-backed current-state lookup, so a revocation/rotation is not hidden behind a process-local cache.
- A later authorization path independently validates the exact certificate and current authority binding again before DEK release. The initial resolver is not treated as a substitute for grant validation or its final live-binding checks.
- No SQL privilege was broadened. PostgreSQL uses the existing key-agent RLS read policies and MySQL uses the existing key-agent `SELECT` grants.

## Verification performed

- KF23 pytest source/workflow regressions: **45 passed**.
- Python `unittest` workflow checks: **6 passed**.
- KF23 source guard: **139 invariants passed**.
- Python bytecode compilation: passed.
- `bash -n scripts/kf23_qualification.sh`: passed.
- All GitHub Actions workflow YAML files parsed successfully.
- **173** TOML files parsed successfully (excluding the existing template files).
- Repository invariants: **102** Cargo manifest paths, **79** workspace members, and **475** locked package/version tuples remain unchanged against the available baseline.

These are source-structure and repository-integrity checks. They are not Rust compilation or runtime proof.

## Not verified

The current environment has no `cargo`, `rustc`, `rustfmt`, PostgreSQL client/server, MySQL client/server, Docker, or Podman. Therefore:

- Rust formatting, compilation, unit tests and Clippy have not run.
- The ignored PostgreSQL/MySQL integration tests have not run.
- No real TLS handshake, trust-chain failure, client-certificate absence, concurrent certificate revocation, or end-to-end DEK release has been observed.
- The RFC 9180 HPKE implementation/provider and protected recipient-key custody remain unimplemented/blocked.
- HSM/TEE/PKCS#11/KMS, physical TPM, load, chaos, penetration, gateway, and disaster-recovery qualification remain outstanding.

## Disposition

The database-backed certificate-to-current-host mapping source implementation is now present for PostgreSQL and MySQL. This closes one explicit source gap in KF23.07, but KF23.07 remains **PARTIAL** and production enablement remains blocked. The next cryptographic priority is a reviewed RFC 9180 provider with published known-answer vectors and protected recipient-key custody; a hand-rolled unqualified HPKE implementation is not acceptable.
