# KF20 — Production Qualification and Fleet Trust Enforcement

## Implementation result

KF20 adds an enforceable host-attestation path and the supporting production-qualification harness to the KF19 workspace:

- Two separately pinned Ed25519 trust roots: `serving-host` and `host-identity`.
- Canonical JSON signing bytes and strict `deny_unknown_fields` statement schemas.
- Single-use, database-issued nonce challenges bound to the exact trust-policy epoch, both root digests, operator-pinned host identity and identity epoch.
- Provider-broker signed identity statements bound to the challenge nonce and serving public key.
- Durable append-only attestation receipts and transactional challenge consumption in PostgreSQL and MySQL.
- Admission and activation gates that require a fresh receipt matching current policy, identity mapping, node incarnation, protocol, capabilities and runtime measurement constraints.
- A dedicated `kelson_trust_verifier` database principal. Ordinary `kelson_platform` is read-only for trust projections and cannot update policy, read challenges or write receipts.
- Required `RuntimeFleetTrustAdminAuthorizer` dependency for policy initialization/rotation and identity bind/rebind. There is no allow-all implementation.
- CI workflow, live database race/grant tests, source-static guards, root templates, least-privilege MySQL provisioning template and security/rollout/qualification documentation.

## Verification performed in this environment

| Check | Result |
|---|---:|
| KF20 source-static invariants | 41/41 |
| KF19 compatibility source guard | 48/48 |
| KF18 compatibility source guard | 17/17 |
| Python guard syntax | Passed |
| Bash qualification script syntax | Passed |
| Cargo/workspace and migration-manifest TOML parsing | Passed |
| CI workflow YAML parsing | Passed |
| PostgreSQL migration mirror | Byte-identical |
| MySQL migration mirror | Byte-identical |
| Full workspace ZIP CRC | Verified in packaging step |
| Incremental patch reconstruction | Verified in packaging step |

These are source and packaging checks. They are not a substitute for compilation or live system tests.

## Not executed here

Rust tooling (`cargo`, `rustc`, `rustfmt`), PostgreSQL, MySQL and Docker are unavailable in this container. A local Rust toolchain bootstrap attempt timed out. Therefore `cargo fmt`, `cargo check`, `cargo test`, Clippy, actual migration application/rollback, live concurrency, RLS/grant behavior and multi-host failure injection remain unverified in this environment. The CI workflow has been authored and YAML-validated but was not executed from this workspace.

## Production blockers that cannot be truthfully marked complete

1. **Real trust roots:** The examples in `trust/fleet-*.production.example.toml` contain placeholders and are intentionally unusable. A two-person key ceremony must install actual reviewed serving-host and identity-provider public roots with `mode = "enforce"`.
2. **Organization admin authorization:** The manager refuses to construct without `RuntimeFleetTrustAdminAuthorizer`; an organization-specific implementation must validate IAM/RBAC, MFA, expiry, replay and change-approval policy.
3. **Native identity evidence:** The in-tree verifier validates a canonical broker-signed identity projection. It does not parse raw AWS/GCP/Azure identity documents, TPM quotes or confidential-compute reports. The provider broker must perform those checks and be independently qualified.
4. **Service integration:** The deployment must wire the trust manager to authenticated enrollment/attestation endpoints, host key custody and rotation. The database admission/activation gates fail closed until the corresponding receipts exist.
5. **Target-topology evidence:** Complete Q-001 through Q-025 in `docs/operations/KF20-PRODUCTION-QUALIFICATION.md`, retaining signed raw evidence from the production OS, database, cloud/hypervisor, network and orchestrator topology.

## Security position

The production trust path is fail-closed. Record-only roots, missing role assignments, stale policy epochs, changed host identity mappings, replayed/expired challenges, noncanonical statements, wrong-role signatures, missing database principals, and stale/mismatched receipts are rejected. Do not enable production serving based on source guards alone.


## Integrity manifest

`KF20-SHA256-MANIFEST.txt` contains SHA-256 hashes for every workspace file except the manifest itself. `KF20-PATCH-INSTRUCTIONS.md` explains how to overlay the incremental patch onto the KF19 baseline.
