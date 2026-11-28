# KF15 Release Signing and Recovery Runbook

## 1. Release preparation

1. Build from a clean, immutable source revision with `Cargo.lock` committed.
2. Record the exact builder image, OS/architecture, Rust/Cargo versions, target triple, build arguments and dependency lock digest.
3. Generate the canonical CycloneDX SBOM with `cargo xtask sbom`; immediately run `--verify` against the same locked graph.
4. Run a vulnerability scanner against the exact SBOM. Keep the raw scanner output, scanner version, database timestamp and configuration. Sign the normalized scanner report with the dedicated scanner identity. A scanner not run is a release blocker.
5. Generate in-toto/SLSA v1 provenance using `cargo xtask provenance`. Do not set or infer a reproducibility result. Reproducibility requires an independent rebuild and byte comparison.
6. Construct schema-v2 release manifest with every target artifact, dependency digest, migration/runtime compatibility bounds, SBOM reference and provenance reference.

## 2. Signing isolation

- Build jobs must not receive release-signing private keys or tokens capable of invoking the signing service.
- Use a protected release-signing environment with required human reviewers, a dedicated ephemeral runner or KMS/HSM signer, strict artifact-download allowlists and write-only signing permissions.
- Sign only the artifact/evidence bundle produced by an approved immutable source revision. Verify its source digest and workflow identity before signing.
- The signing job must produce detached Ed25519 signatures, verify them against the production trust root, and publish the signed bundle as a separate immutable artifact.
- Never store private keys in the repository, build cache, artifact bundle, workflow logs or installer image.

## 3. Trust root and key rotation

1. Production trust root uses enforcement mode and explicit `root`, `release`, `security-scanner`, `security-exception`, `timestamp`, `snapshot`, `targets`, `uninstall`, and `channel-approval` role assignments as required by policy. The non-deployable template is `trust/examples/release-signing.production.example.toml`.
2. Provision each key with a unique immutable key ID, algorithm Ed25519, activation time and optional expiry. Never reuse a key ID for new material.
3. Rotate by adding the new pin before activating it, test dual-signature/quorum verification, then retire the old key with a fixed UTC timestamp.
4. Revocation requires a root-role-signed, monotonically increasing CRL. An unsigned CRL or stale/replayed CRL must be rejected.
5. Keep root recovery keys offline and test trust-root restore independently of release publication.

## 4. Channel promotion

1. Create a promotion request binding channel, release version, monotonic sequence, artifact/manifest/SBOM/provenance/compatibility digests and requester identity.
2. Obtain distinct actor and key approvals for each required role. Each approval signature covers the request digest, actor identity, role, key ID and approval timestamp. Approvals must be current and the keys must be explicitly assigned to those roles in the trust root.
3. Verify approval signatures locally before channel publication.
4. Store the complete approval bundle by content digest before compare-and-swap of the channel head.
5. Never decrease a channel sequence or rebind an existing sequence/version to different evidence.
6. Promote preview first; stable/LTS promotion is an independent approval decision. Do not reuse an approval bundle for a different digest.

## 5. Installer execution and crash recovery

- Installer adapter must preflight disk, target OS/architecture, privileges, service availability and migration compatibility before staging.
- Stage into a fresh versioned directory; verify archive, manifest, SBOM, provenance, signatures and file digests before writing activation intent.
- Atomically switch active release using expected-current compare-and-swap. The adapter must report the actual active release after any uncertain syscall result.
- Health-check the candidate before committing the journal. Any failed/unavailable mandatory probe triggers rollback to the recorded prior release.
- After a crash, inspect the journal and active release. If target is active, rerun health check and commit or resume a persisted rollback intent. If prior is active, finalize a durable rollback or fail/clean up without reactivating. If an unrelated release is active, stop and require an operator; never overwrite it.
- Journal `*.guard` files are fail-closed. Confirm the owning process is gone and inspect the last journal write before manually removing a stale guard.

## 6. Uninstall and repair

- Verify the publisher signature over the ownership manifest before any privileged operation.
- Stop only service identities that match the signed manifest. Stop must be idempotent.
- Delete only declared owned paths. Never recursively delete an installation root. Preserve every listed data/config/credential path and any descendant/ancestor overlap.
- Reject traversal, symlink and reparse points. Use OS handle-relative deletion with no-follow semantics to close path replacement races.
- Verify file digest when supplied; on mismatch, preserve the file and stop for review.
- Checkpoint each completed file/service action. Resume only against the identical ownership-manifest digest.
- Repair reuses the installer staging and verification path; it must not overwrite customer data or reset secrets.

## 7. Operator escalation

Escalate instead of guessing when: the active release is not the journal's target or previous release; journal JSON is corrupt; a guard file is orphaned; trust root is missing/invalid; key status is ambiguous; SBOM/provenance bytes differ; uninstall ownership digest changes; or a service/path identity differs from the signed manifest.

## 8. Current repository readiness note

The current repository trust root is intentionally development-only (`record-only`) and must not authorize a production release. Strict install/TUF/SBOM/CRL/channel/uninstall paths require enforcing policy and role-specific keys. This runbook describes the required deployment posture; it does not claim production secrets, provider-specific KMS/HSM, service-manager adapters, handle-relative uninstall, object-lock retention, or clean-machine test evidence are configured in this source archive.


## Installer manifest signatures

The release process must publish `install-manifest.json.sig` alongside `install-manifest.json`. The detached Ed25519 envelope signs the exact manifest bytes and its key ID must be assigned to the `release` trust-root role. The `cargo xtask provenance --sign-key ... --key-id ...` command emits both the SLSA statement signature and the installer-manifest signature. Strict verification refuses a missing sidecar, an unpinned signer, a non-Ed25519 envelope, or any post-signing byte change.


## Bootstrap installer configuration

Provision a local `KELSON_RELEASE_TRUST_DIR` out of band. It must be a real directory containing one OpenSSL PEM Ed25519 public key per release-role key, named `<key_id>.pem`. The shell/PowerShell installers do not download trust material and refuse a missing or symlinked trust key. Python 3 and OpenSSL are required for detached signature verification. SLSA provenance is mandatory by default; it may be disabled only for a non-HTTPS staging origin, never a production HTTPS release.
