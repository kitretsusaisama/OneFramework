# KF20 Verification Results

## Local source checks

| Check | Result |
|---|---:|
| KF20 source-static invariant guard | 41/41 |
| KF19 compatibility source guard | 48/48 |
| KF18 compatibility source guard | 17/17 |
| Python source-guard syntax | Passed |
| Cargo/workspace TOML parsing | Passed |
| Migration manifest TOML parsing | Passed |
| CI workflow YAML parsing | Passed |
| PostgreSQL migration mirror equality | Passed |
| MySQL migration mirror equality | Passed |
| Shell qualification script syntax | Passed |

These are source and packaging checks, not Rust or live database qualification.

## Not executed in this container

- `cargo fmt`, `cargo check`, `cargo test`, and Clippy: Rust toolchain unavailable; attempted local package installation timed out.
- PostgreSQL/MySQL migration apply, rollback, live concurrency and grants: database services unavailable.
- AWS/GCP/Azure instance identity, TPM quote, confidential-compute, HSM/KMS or real provider-broker test: no provider credentials or lab.
- Multi-host partition, clock skew, DB failover and stale process ingress tests: no fleet lab/orchestrator.

## CI qualification lanes authored

`.github/workflows/kf20-production-qualification.yml` provisions disposable PostgreSQL 16 and MySQL 8 services; provisions the restricted PostgreSQL roles and test-only MySQL principals; formats/parses Rust; runs KF20 manager/contract tests; builds both adapter feature sets; runs Clippy for both dialects; and applies the full migration chain before the live challenge-consumption/grant tests.

The workflow file was validated as YAML locally but was not executed from this workspace. Do not report its steps as passed until a CI run completes and stores raw logs.

## Security blockers before production authorization

1. Install real, separately reviewed `serving-host` and `host-identity` public roots. The repository examples are deliberately invalid placeholders and the global release root remains record-only.
2. Wire a real `RuntimeFleetTrustAdminAuthorizer` to IAM/RBAC, MFA and change approval. The manager requires this port and has no allow-all fallback; no organization-specific authorizer implementation is included.
3. Implement and qualify the actual cloud/TPM/confidential-compute provider adapter. The in-tree verifier accepts only a canonical broker-signed projection; it does not parse or validate raw provider-native evidence.
4. Connect the trust manager to authenticated enrollment/orchestration endpoints and the deployment's host key custody/rotation path.
5. Complete Q-001 through Q-025 in `KF20-PRODUCTION-QUALIFICATION.md` with signed evidence from the target database, OS, hypervisor, provider, network and fleet topology.

KF20 therefore represents implemented source contracts, persistence, gates and qualification harnesses—not production approval.
