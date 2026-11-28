# KF22.12 Patch Instructions — EK Validation, ActivateCredential and EventData Digest Checks

## Baseline

Apply this increment only to the exact `KELSON_KF22_11_EVENTLOG_REPLAY.zip` workspace. This patch is based on the KF22.11 TCG Event-Log Collection and Replay package, not the original KF22 or KF21-only workspace.

## Contents

- Adds direct EventData digest verification for explicitly supported PC Client event classes and a crypto-agile multi-bank regression.
- Adds strict EK certificate-chain and EK-profile validation against a separately supplied manufacturer trust-anchor bundle.
- Matches the EK certificate SubjectPublicKeyInfo to the EK public key read from the TPM.
- Reads the AK public key and TPM Name, then performs MakeCredential/ActivateCredential with the TPM AK/EK contexts and constant-time secret comparison.
- Produces a private, secret-free candidate report for the existing signed `tpm-ak-enrollment` authority. It does not sign or install trust policy.
- Adds test-only software-TPM command qualification and CI unit tests; software TPMs always remain `hardware_backed=false`.
- Adds negative certificate-profile and pinned-tool replacement tests.
- Updates the qualification matrix, architecture, runbooks, CI and implementation report.
- No files are deleted by this increment.

## Apply

Extract the exact KF22.11 baseline, then extract `KELSON_KF22_12_INCREMENTAL_PATCH.zip` over the same directory with overwrite enabled. The patch retains the `kelson_nrb_next/` top-level directory. Review the file-level diff before committing.

## Verify

From the workspace root:

```bash
python3 scripts/kf22_source_guard.py
python3 scripts/kf21_source_guard.py
python3 scripts/kf20_source_guard.py
python3 scripts/kf19_source_guard.py
python3 scripts/kf18_source_guard.py
python3 -m py_compile scripts/kf22_tpm2_ek_enroll.py scripts/test_kf22_tpm2_ek_enroll.py
python3 -m unittest discover -s scripts -p 'test_kf22_tpm2_ek_enroll.py' -v
bash -n scripts/kf22_tpm2_swtpm_qualification.sh scripts/kf22_tpm2_ek_swtpm_qualification.sh
cargo fmt --all -- --check
cargo check --locked -p keel-runtime-control --features fleet-attestation-tpm2 --all-targets
cargo test --locked -p keel-runtime-control --features fleet-attestation-tpm2
cargo clippy --locked -p keel-runtime-control --features fleet-attestation-tpm2 --all-targets -- -D warnings
scripts/kf22_tpm2_swtpm_qualification.sh
scripts/kf22_tpm2_ek_swtpm_qualification.sh
```

The Rust and swtpm commands require a native Rust toolchain, tpm2-tools, swtpm and swtpm-tools. Hardware acceptance requires an independently approved physical TPM, reviewed manufacturer trust anchors, EK certificate interoperability and enrollment-authority approval. Software TPM success is not hardware acceptance. Full measured-boot approval also requires RIM/reference-value appraisal of event types classified as unappraised.

## Integrity

`KF22-SHA256-MANIFEST.txt` contains SHA-256 digests for every workspace file except the manifest itself. Verify the manifest before applying or promoting this package.
