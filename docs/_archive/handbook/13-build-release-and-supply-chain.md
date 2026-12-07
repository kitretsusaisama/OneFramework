# 13. Build, release, signing and software supply chain

## 13.1 Release artifacts

A release is more than a binary. The release surface includes:

- version and release channel;
- application/module descriptors and dependency graph;
- executable and WASM artifacts with content digests;
- schema and migration compatibility declaration;
- signatures and key identifiers;
- SBOM and vulnerability scan evidence;
- provenance/attestation for the build inputs and process;
- trust-root and revocation material;
- install, activation, rollout and rollback metadata.

`crates/release` contains release manifest schemas (including v1/v2/v3), artifact/dependency descriptors, migration compatibility, signatures, SBOM scan policy, in-toto/SLSA-style provenance models and trust-root verification.

## 13.2 Build and change planning

`crates/build` includes graph/planner/trace primitives for semantic change planning and build observation. The tooling and automation packages provide repository analysis, generation and command workflows. The existence of build trace models is not proof that the system has a complete, tamper-resistant no-rebuild or hermetic build observer on every supported OS. Runtime process evidence must come from a qualified observer.

## 13.3 Release validation pipeline

A disciplined pipeline should execute:

1. Repository-integrity and architecture-policy gates.
2. Formatting, compile, test, lint and public API surface validation.
3. Database migration/compatibility and upgrade tests.
4. WASM target build and guest/host ABI conformance.
5. SBOM generation and license/vulnerability policy evaluation.
6. Build provenance generation and signature verification.
7. Release manifest canonicalization and signature validation.
8. Artifact digest and storage immutability verification.
9. Staging environment integration and trust evidence.
10. Canary rollout with health/telemetry thresholds.
11. Durable promotion/activation and post-rollout reconciliation.
12. Rollback rehearsal and operator sign-off.

The release should be blocked by an unverified signature, missing provenance, unknown artifact digest, incompatible migration, revoked key, unqualified target or failed policy check.

## 13.4 Signing and trust roots

Use separate keys/roles for different trust domains (for example release signing, serving-host attestation, provider identity and KF23 artifact key release). Do not reuse a signing key across roles because it is administratively convenient. A verifier must pin the correct trust root, check the signer role/key status, canonical bytes, signature algorithm, issuer/audience and revocation state.

Private signing keys must reside in an HSM/KMS/TEE or another explicitly approved protected store for production. A key-provider trait or in-memory test provider is not an HSM implementation. Key generation, enrollment, rotation, backup, recovery and revocation are operational procedures with evidence requirements.

## 13.5 Provenance and SBOM

A provenance statement should bind the built subject digest to source revision, builder identity, build recipe/parameters, dependency resolution, and output. The verifier must validate the provenance signature and expected builder/policy—not merely parse the JSON.

The SBOM should correspond to the actual release artifact. Vulnerability and license scans should have timestamped source feeds, policies, exceptions, expiry and responsible approvers. A scan report detached from the artifact digest is insufficient.

## 13.6 Compatibility and migration promotion

Release compatibility includes API/ABI, application/module dependency versions, runtime requirements, configuration schema, policy semantics and database migrations. Use expand/contract migrations and support a rollback path. A binary rollback is unsafe if the database or external state has crossed a non-reversible boundary; the rollout plan must record that condition.

## 13.7 Installation and updates

`install/`, `platform/keel-deployment` and `tooling/kelson-cli` contain install/update/upgrade/verify concepts and scripts. Inspect the exact script and target OS before using it. Installation must verify signatures and digests before execution, apply least privilege, write only approved paths, preserve recovery metadata and fail without replacing a known-good version when verification fails.

## 13.8 Release operator checklist

- Correct source revision and build environment recorded.
- Toolchain pinned and clean builds repeatable.
- No unexpected dependency or package policy drift.
- All release artifacts hashed and signed.
- Signature role/root/key status valid.
- Provenance and SBOM verify against exact artifact digest.
- Migrations and compatibility checks pass for the current deployment state.
- Trust/attestation evidence fresh and policy compliant.
- Canary health thresholds met.
- Activation fence and node acknowledgements recorded.
- Rollback assets and operator steps tested.
- Release evidence retained and independently verifiable.
