# KF22 Implementation Report — TPM 2.0 Quote Verification

## Status

KF22 adds an opt-in TPM 2.0 quote verifier to the KF21 native evidence broker. KF22.11 added mandatory TCG PC Client event-log collection and native replay. KF22.12 adds direct EventData digest validation for supported event classes, plus a host-local EK certificate and ActivateCredential enrollment utility with software-TPM qualification coverage. The implementation is source-complete for these increments, but it is **not** production-qualified and does not claim a physical TPM test, approved manufacturer trust-root provisioning, complete RIM appraisal, cloud-provider identity or production KMS/HSM integration.

## Delivered

1. `fleet-attestation-tpm2` feature-gated adapter in `platform/keel-runtime-control`.
2. Canonical, bounded `Tpm2QuoteEvidenceV2` input carrying the AK public PEM, quote message, TPM signature, serialized PCR snapshot, base64 TCG event log, boot-session label and issue time.
3. Domain-separated SHA-256 `qualifyingData` bound to authority, node, identity epoch, one-time challenge nonce, serving key ID, serving public-key digest, boot-session label and issue time.
4. Pinned `tpm2_checkquote` invocation. The executable is pinned by SHA-256, checked at construction and before/after execution, invoked without a shell, with an empty environment, private temporary inputs and a monotonic process deadline.
5. Signed AK enrollment manifest using the dedicated `tpm-ak-enrollment` role.
6. Separate signed PCR snapshot reference manifest using `tpm-pcr-reference-values`.
7. Revocation, manifest time bounds, canonical JSON, anti-rollback minimum epochs and strict evidence/component bounds.
8. `hardware_backed` comes only from an enforcing signed enrollment record. The verifier never infers hardware origin from a TPM quote or from the provider ID.
9. Durable receipt provenance includes a verifier ID containing the exact `tpm2_checkquote` executable digest and a verifier-version suffix containing the AK/PCR manifest epochs.
10. An independent fail-fast semaphore limits each provider instance to eight active TPM subprocesses, even if it is called outside the KF21 broker.
11. Source-level tests plus an ignored live integration test and `swtpm` qualification script.
12. Negative `swtpm` qualification case that appends a PCR0 event with a deliberately mismatching digest and requires native event-log replay to reject it.
13. Strict Spec ID Event03 parser with bounded record and digest-bank validation, zero-digest EV_NO_ACTION checks, and fail-closed direct-payload digest checks.
14. Direct payload verification for EV_S_CRTM_VERSION, EV_SEPARATOR, EV_EFI_VARIABLE_DRIVER_CONFIG and EV_EFI_GPT_EVENT, plus TCG profile PCR-placement and EV_SEPARATOR success/error checks; caller-defined EV_IPL and unappraised image/object events remain explicit profile/RIM blockers.
15. Runtime measurement digest now binds event-log validator ID and summary counters, in addition to PCR and event-log hashes.
16. Strict PC Client event parser has a multi-bank regression for SHA-1, SHA-256, SHA-384 and SHA-512; SHA-1 is restricted to legacy PCR-bank payload validation, not signatures or trust decisions; executable Rust validation remains pending.
17. Host-local EK enrollment utility validates manufacturer certificate chain, EK certificate profile, exact EK public-key match, AK Name and MakeCredential/ActivateCredential challenge-secret equality.
18. Tool binaries are path/digest pinned; optional TPM authorization values are supplied by owner-only files; the enrollment report is atomically written as mode 0600 and excludes secrets.
19. Explicit hardware vs software-test classification ensures the software-TPM path emits `hardware_backed=false`.
20. Python unit tests cover certificate chain/profile validation, mandatory AKI and critical BasicConstraints/KeyUsage, public-key mismatch, secret mismatch, trust-root rejection, pinned-tool replacement, test-class enforcement and output handling; a swtpm E2E command harness is included.
21. KF22 CI runs the Python enrollment suite, shell syntax checks, native Rust quality gates, the quote/event-log swtpm harness and the EK/ActivateCredential swtpm harness.

## Boundaries and non-claims

- The runtime verifier validates the TPM Quote signature, qualifying data and PCR snapshot using `tpm2_checkquote`, requires `tpm2_checkquote -e` to replay the TCG event log, and independently validates direct payload digests for supported event classes. This is not a complete RIM/event-level measured-boot appraisal.
- Current event-log support is limited to 60 KiB to stay below tpm2-tools 5.7's 16-bit event-log file read limit. Larger logs are rejected and require a streaming verifier increment.
- The boot-session UUID is a challenge-bound per-attestation label. It is **not** independently read from or proven to be the operating system boot ID.
- A signed AK enrollment entry may assert `hardware_backed=true` only when its authorized issuer records the EK certificate-chain digest and ActivateCredential record digest. The KF22.12 host-local utility performs strict chain validation and ActivateCredential against TPM contexts, but its report is only an enrollment candidate. The independent enrollment authority must review the manufacturer root approval and sign the final manifest; the utility does not sign or install trust.
- The minimum enrollment and PCR policy epochs must be sourced from a durable anti-rollback configuration authority. This adapter does not itself persist the high-water marks.
- The `swtpm` job validates plumbing and cryptographic quote flow using a software TPM. It must report `hardware_backed=false` and cannot satisfy a hardware-required production policy.
- The pinned tpm2-tools 5.7 path proves event-digest replay to quoted PCRs. Its selective payload-digest verifier return is not propagated as a parser failure; KELSON independently closes that mismatch path for the event types enumerated in KF22.12. Full RIM appraisal remains an open blocker for unappraised image/object events.

## Verification class

Static source guards, Python and shell syntax checks can be run in this environment. Rust compilation, Cargo tests, Clippy, TPM tools, swtpm, hardware TPM tests and real boot-event-log appraisal require a Rust/Linux qualification runner and are not reported as passed here.

## Acceptance gates

- `cargo fmt --all -- --check`
- `cargo check --locked -p keel-runtime-control --features fleet-attestation-tpm2 --all-targets`
- `cargo test --locked -p keel-runtime-control --features fleet-attestation-tpm2`
- `cargo clippy --locked -p keel-runtime-control --features fleet-attestation-tpm2 --all-targets -- -D warnings`
- `python -m unittest discover -s scripts -p 'test_kf22_tpm2_ek_enroll.py'`
- `scripts/kf22_tpm2_swtpm_qualification.sh`
- `scripts/kf22_tpm2_ek_swtpm_qualification.sh`
- Separate hardware-TPM qualification on approved hardware, including AK enrollment and independent EK/ActivateCredential verification.
- Full event-level RIM/reference-value appraisal before claiming end-to-end measured-boot integrity.

## KF22.12 deliverables

- `scripts/kf22_tpm2_ek_enroll.py` validates the EK certificate chain and profile, matches certificate SPKI to the TPM EK, reads the AK Name, and performs MakeCredential/ActivateCredential.
- `scripts/test_kf22_tpm2_ek_enroll.py` exercises generated X.509 fixtures and failure paths, including wrong EK identity, failed secret recovery, untrusted root, malformed certificate profile and pinned-tool replacement.
- `scripts/kf22_tpm2_ek_swtpm_qualification.sh` performs the native TPM command sequence with a test-only software TPM.
- `docs/operations/KF22-12-EK-ACTIVATE-CREDENTIAL.md` defines the enrollment and approval ceremony.

The CI workflow is configured to run these tests, but a remote CI execution has not yet been observed in this session.
