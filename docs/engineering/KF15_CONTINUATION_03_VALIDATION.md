# KF15 Continuation 03 — Validation Evidence

**Disposition:** `IMPLEMENTATION_CANDIDATE_NOT_ACCEPTED`

This continuation hardens the source implementation in the canonical KF15 release-trust scope (`KF15.01`–`KF15.07`). It does not claim production acceptance.

## Changes in this increment

- Channel promotion sequence advancement is contiguous. The governance service and file-backed compare-and-swap store both require `n + 1`, reject skipped sequences and reject integer overflow.
- Channel, TUF, release-manifest, provenance, SBOM and uninstall SHA-256 values use canonical lowercase hexadecimal representation. Comparisons no longer normalize digest strings during verification.
- Release JSON schemas require canonical lowercase SHA-256 fields.
- Rust SLSA parsing now uses a recursive strict JSON deserializer that rejects duplicate object members at all depths before typed validation, matching the installer-side Python verifier.
- Regression tests were added for channel sequence gaps, uppercase digest encodings, and duplicate nested SLSA members.
- Backlog, implementation map and source guard were updated to preserve the distinction between source verification and production acceptance.

## Executed checks

| Check | Result |
|---|---:|
| Repository Python unittest discovery | **122/122 passed** |
| KF15 static source-contract guard | **32/32 passed** |
| JSON Schema Draft 2020-12 metaschema validation | **6/6 passed** |
| Python bytecode compilation for changed Python files | **Passed** |
| `bash -n install/install.sh install/tests/run.sh` | **Passed** |

The 122 Python tests include the installer signature/provenance cases. The focused Rust regression tests are source additions and were not executed.

## Not run / not accepted

The following executables were absent from this environment: `cargo`, `rustc`, `rustfmt`, `powershell`, `pwsh` and `shellcheck`.

Therefore, the following gates remain **NOT RUN**:

- Rust formatting, compilation, Clippy, unit tests, integration tests and doc tests.
- `cargo xtask` manifest/provenance generation and signed installer integration.
- Windows PowerShell installer execution.
- Linux/Windows least-privilege install, upgrade, rollback, uninstall and crash-injection tests.
- Real KMS/HSM signing, provider-side key policy, production key rotation and disaster recovery.
- Live vulnerability scanner execution against a current advisory database.
- Privileged handle-relative/no-follow uninstall adapter and service manager integration.
- Multi-host transactional TUF/channel state and regulated WORM/object-lock evidence retention.

A passing static guard does not establish runtime correctness. KF15 must remain unaccepted until these gates execute in the supported native CI and target operating systems, and their evidence is retained.
