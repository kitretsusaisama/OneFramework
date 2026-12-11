# KF15 — Release Trust, Installation and Channel Governance

**Status:** source implementation candidate; not production accepted.

## Scope and package boundaries

KF15 is the release-trust phase in `KF07_KF20_IMPLEMENTATION_MASTER_PLAN.md`.
It is not the unrelated `conformance/phase-15` fleet/generation matrix.

| Package | Canonical implementation | Acceptance boundary |
|---|---|---|
| KF15.01 Manifest contract | `crates/release/src/manifest/`, `platform/eghil-deployment/src/install.rs`, `specs/release/` | Signed release-manifest v1/v2 plus the separate line-compatible installer-manifest v1 and Ed25519 envelope schemas; schema v2 requires target/architecture, dependency digests, migration compatibility, runtime generation, SBOM and provenance references. The installer parser rejects unknown fields, incomplete target matrices, URL/artifact identity drift, duplicate targets/features/capabilities, invalid budgets and unsafe evidence names. |
| KF15.02 Build provenance | `crates/release/src/provenance/`, `xtask/src/provenance.rs` | in-toto Statement v1 / SLSA provenance v1; complete source/build environment/dependency/artifact declarations; detached Ed25519 signature. A `reproducible_claim` is not proof of reproducibility. |
| KF15.03 SBOM/security gate | `crates/release/src/sbom.rs`, `xtask/src/sbom.rs` | CycloneDX 1.4–1.6 validation, component hashes, license policy, signed scanner report bound to SBOM SHA-256 and `security-scanner` role, freshness, component-to-finding binding, and independently signed `security-exception` approvals. This validates scanner evidence; it does not run Trivy/Grype itself. |
| KF15.04 Trust and revocation | `crates/release/src/trust_root.rs`, `platform/eghil-integrity/src/signature.rs`, `platform/eghil-deployment/src/tuf.rs` | Ed25519-only signatures, mandatory signer roles and key validity, signed root-role CRLs, monotonic revocation version, key-ID immutability, TUF role/expiry/version/hash-chain checks and persisted version+digest anti-rollback state. |
| KF15.05 Installer transaction | `platform/eghil-deployment/src/transaction.rs` | Durable revision-CAS journal, preflight/stage/verify/activation intent/health/commit, expected-active CAS, and recovery from uncertain activation. OS-level installer backend is a required composition adapter. |
| KF15.06 Uninstall/repair | `platform/eghil-deployment/src/uninstall.rs` | Signed ownership manifest, protected-path overlap checks, digest-pinned owned files, symlink/reparse rejection, service stop/remove ports and resumable journal. OS-specific handle-relative deletion and service adapters remain mandatory for production. |
| KF15.07 Channel governance | `platform/eghil-deployment/src/channel_governance.rs` | Domain-separated promotion approvals bind request digest, actor, role, key and time; trust-root role assignments, distinct actor/key quorum, monotonic channel sequence and semantic version, content-addressed approval evidence and CAS head publication. Regulated WORM retention requires an object-lock-backed evidence adapter. |

## Security invariants

1. No release authorization from a non-empty signature string. Only valid Ed25519 signatures against pinned keys are accepted.
2. Signatures bind the complete release manifest metadata and artifact identities. Schema v2 cannot omit runtime, compatibility, SBOM or provenance references.
3. CRL input cannot mutate release trust unless the CRL signature verifies under a key explicitly assigned to the `root` role.
4. TUF metadata roles must match their position in the timestamp → snapshot → targets chain. Expiry is exclusive and metadata versions must strictly advance after first acceptance.
5. Install activation is preceded by a durable journal intent and uses expected-active compare-and-swap. Recovery observes the active release before deciding whether to commit, roll back or stop for operator intervention.
6. Uninstall accepts only ownership manifests signed by an `uninstall`-role key under an enforcing trust root. A protected user-data path may not equal, contain, or be contained by an owned path. File digest mismatch blocks deletion.
7. Channel approvals bind request digest, actor, role, key and timestamp. Configured role quorum, trust-root role assignment, distinct actor/key constraints and approval time windows are enforced before head publication.
8. Build workers never receive release-signing private keys. Signing is performed in a protected, separately permissioned job/runner.
9. A scanner result is not inferred from SBOM generation. Scanner reports must be signed, fresh and bound to the exact SBOM digest.
10. A release claim is not acceptance evidence until native tests, clean-machine tests, crash injection and the target OS/database matrix are run and retained.

## Important implementation boundaries

- `FilePromotionLock` uses atomic `create_new` and ownership tokens. An orphan operation-guard file is fail-closed and requires operator inspection; it is not silently stolen.
- Journal and channel file stores use cross-process operation guard files, atomic replacement, and revision checks. Their filesystem durability and Windows replacement semantics still need target-OS integration tests.
- `TransactionalInstaller` orchestrates the protocol but does not implement elevation/UAC, service manager integration, package extraction, disk reservation, atomic symlink/rename activation or platform health probes. Implement `InstallRuntime` in the actual deployment composition root.
- `FilesystemUninstaller` validates no symlink/reparse paths at each step, but production deployment must use a handle-relative/no-follow filesystem adapter to close the residual path-swap TOCTOU window. Do not wire direct untrusted path deletion into a privileged service.
- `UninstallServicePort` must make stop/remove idempotent and must verify service identity (not only display name) before unregistering.
- `FileTufStateStore` persists TUF metadata versions and exact metadata digests with CAS, so process restart does not reset the anti-rollback floor. It is a local-host adapter; multi-host deployments require a shared transactional state store.
- `FileChannelEvidenceStore` is content-addressed and never overwrites a digest path. A local filesystem is not regulated WORM storage; production must supply an immutable object-lock/retention backend.
- `trust/release-signing.toml` is the existing development/module trust root (`record-only`) and is not a production KF15 signing root. Strict install, TUF, SBOM, CRL, channel promotion and uninstall reject record-only mode. `trust/examples/release-signing.production.example.toml` is intentionally invalid until real key IDs and public keys are provisioned. Do not copy development keys into production.
- Release signature verification requires a signature role and a key explicitly pinned for that role. `ExternalEd25519Signer` is the KMS/HSM integration port; a provider-specific KMS implementation and separate protected signing environment must still be wired by the deployment owner.

## Native acceptance commands

Run on the declared Rust 1.92 toolchain (workspace `rust-version = 1.92`) in a clean checkout:

```bash
cargo metadata --locked --format-version 1
cargo fmt --all -- --check
cargo check -p release -p eghil-integrity -p eghil-deployment --all-targets --locked
cargo test -p release -p eghil-integrity -p eghil-deployment --all-features --locked
cargo clippy -p release -p eghil-integrity -p eghil-deployment --all-targets --all-features --locked -- -D warnings
cargo xtask sbom --lock Cargo.lock --version "$(python3 -c 'import tomllib;print(tomllib.load(open("Cargo.toml","rb"))["workspace"]["package"]["version"])')" --out target/release/sbom.cdx.json
cargo xtask sbom --lock Cargo.lock --version "$(python3 -c 'import tomllib;print(tomllib.load(open("Cargo.toml","rb"))["workspace"]["package"]["version"])')" --out target/release/sbom.cdx.json --verify
```

Also run and retain:

- scanner policy tests against a fresh signed Trivy/Grype report and a deliberately stale DB;
- signature tamper, manifest-field tamper, SBOM substitution, provenance subject omission, revoked/expired key, unsigned CRL and TUF role/replay tests;
- install crash injection after every journal phase and after the activation syscall but before the journal acknowledgement;
- upgrade/rollback from at least two prior versions, including a schema migration and a running job compatibility gate;
- uninstall traversal, symlink, Windows reparse point, unexpected file digest, preserved data directory, service mismatch, crash/restart and repeated resume tests;
- channel concurrent CAS, sequence replay, same version/different digest, wrong role, expired approval, duplicate actor/key and tampered approval bundle tests;
- clean Windows and Linux VM runs under least privilege, plus offline/proxy/TLS failure cases.

A static or Python pass does not substitute for these native and machine-level tests.

- Strict install verification authenticates both `install-manifest.json.sig` and SLSA provenance `.sig` using the pinned `release` role. The manifest sidecar signs exact bytes and protects archive URLs/digests. `cargo xtask provenance --sign-key ... --key-id ...` writes both signatures.
- `install/install.sh` and `install/install.ps1` require `EGHIL_RELEASE_TRUST_DIR`, an out-of-band directory containing `<key-id>.pem` files for keys assigned to the release role. The helper requires a non-symlink/non-junction trust root, refuses writable trust material on POSIX, opens bounded regular-file snapshots, and verifies the exact manifest bytes before either installer parses the manifest. It also rejects duplicate JSON members, unknown manifest fields, incomplete/duplicate target matrices, invalid URL/artifact identity, evidence filename collisions, malformed digests, capability drift and invalid external budgets. Signed SLSA provenance is required by default. The provenance verifier checks the statement/predicate structure, builder/run metadata, release identity, internal manifest/SBOM references, resolved dependencies and the exact subject set for all seven archives. The provenance gate can be disabled only for explicitly non-HTTPS staging origins; manifest signatures and structural validation remain mandatory. The verifier requires Python 3 and OpenSSL and never downloads trust keys with release content.


## KF15 continuation — signed installer and provenance validation

The installer verifier now accepts `--validate-install-manifest` when verifying the manifest sidecar and `--slsa-manifest <path>` when verifying the provenance sidecar. Both flags are used by the shipped Unix and Windows installers. The SLSA path verifies every subject against the signed manifest, not only the host platform archive. It checks all seven supported platform targets, the SBOM digest, the exact install-manifest digest, and predicate-level identity/reference consistency. The focused Python tests cover valid evidence, missing/duplicate/unexpected subjects, unsupported build type, tampering, duplicate JSON members, path/symlink attacks and unsafe trust-file permissions.

The native Rust release verifier now parses an in-toto Statement v1 with typed fields and checks `buildDefinition`, external and internal parameters, the two resolved dependencies, builder identity, invocation metadata and exact subject set. A recursive strict JSON deserializer rejects duplicate object keys at every level before the typed parse, keeping Rust interpretation aligned with the Unix/Windows Python verifier. A manifest may not reuse one filename for its SBOM and one of its install archives. SHA-256 values are canonical lowercase hex at the release manifest, provenance, SBOM, TUF, channel and uninstall boundaries; signatures over non-canonical digest representations are rejected rather than normalized during comparison. Channel sequence advancement is contiguous and checked for integer overflow in both promotion orchestration and the file CAS store. Rust compilation and the `cargo xtask` installer integration remain unexecuted in environments without the declared Rust toolchain.

## KF15 continuation 03 — canonical identity and parser parity

Channel promotion and the file-backed channel-head CAS now require contiguous sequence advancement (`n` to `n+1`); skipped values and exhausted `u64` sequence space fail closed. Release, TUF, SBOM, provenance, channel and uninstall SHA-256 values are canonical lowercase hexadecimal. The JSON Schemas were aligned with that representation. The Rust SLSA verifier now parses the entire document with a recursive duplicate-key-rejecting deserializer before converting to typed statement data, preventing a duplicate nested key from being interpreted differently by the Rust and Python installer verifiers.

Validation details and unrun gates are recorded in `docs/engineering/KF15_CONTINUATION_03_VALIDATION.md`. The Rust regressions are authored but remain unexecuted while Cargo/rustc are unavailable.
