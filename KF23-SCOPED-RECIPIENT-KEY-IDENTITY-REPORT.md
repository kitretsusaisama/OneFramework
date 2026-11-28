# KF23 scoped recipient-key identity hardening

**Date:** 27 November 2026

## Change

The protected HPKE provider port now receives four identity/binding inputs before cryptographic inputs: `authority_key`, `node_id`, `recipient_key_id`, and `recipient_public_key_sha256`. The key-agent service supplies authority and node scope from the database-backed mTLS peer identity. The resolver returns the certificate row's authority, node, and host-identity digest only after matching it to the current expected-host identity. The mock provider checks the expected scope. The protocol and status documents now describe the actual mTLS listener and database-backed certificate resolver, and clarify that recipient key IDs are scoped rather than globally unique.

## Why

The recipient-key table is keyed by `(authority_key, node_id, recipient_key_id)`. The prior provider API supplied only `recipient_key_id` and public-key digest. A provider could not safely resolve an HSM/TEE object from the key ID alone without either imposing an undocumented global uniqueness requirement or searching across fleet scopes. The updated contract makes the actual database identity explicit.

## Security boundary

The provider must use all three scope identifiers to resolve the protected key object, compare the enrolled public-key digest to the actual public key associated with that object, enforce active key lifecycle state, and perform the pinned RFC 9180 suite within the protected boundary. The digest supplied to the provider is an expected binding, not proof by itself.

## Verification limitations

This is source-level interface hardening. Rust compilation, unit tests, Clippy, RFC 9180 known-answer vectors, live database tests, and HSM/TEE operations were not run. The repository environment lacks Cargo/Rust and live database/HSM services. No production qualification is claimed.

## Additional enforcement added

The peer resolver now returns a typed `ResolvedKeyAgentPeerIdentity` containing the authority key, node ID and host identity digest. The TLS listener stores this only in `AuthenticatedKeyAgentPeer`, whose constructor remains crate-private. Before grant consumption, both PostgreSQL and MySQL replay-ledger adapters compare the peer authority/node pair with the authority/node pair returned by the live current-binding validation transaction. Only after that comparison and the atomic consume/audit transaction succeeds does the service pass the peer scope to the protected HPKE provider. This prevents the HSM provider from resolving a recipient handle outside the exact fleet-member scope authenticated by the client certificate.

The provider must still independently resolve the recipient key using all three identifiers, compare the actual protected key's public digest, enforce current lifecycle state, and execute the pinned RFC 9180 suite. No such concrete provider is included in this change.
