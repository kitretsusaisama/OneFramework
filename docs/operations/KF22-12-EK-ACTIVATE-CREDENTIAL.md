# KF22.12 — EK Certificate Validation and ActivateCredential Enrollment

## Purpose

This procedure establishes evidence that an Attestation Key (AK) is resident in a TPM associated with a certified Endorsement Key (EK). It produces a reviewable enrollment report; it does not write, sign, or install the authoritative KELSON AK enrollment manifest.

## Trust inputs

1. EK leaf certificate followed by any intermediate certificates, PEM encoded. The root certificate must not be embedded in this chain.
2. An offline PEM bundle of approved TPM manufacturer CA roots, separately reviewed and identified by a change/approval reference.
3. The EK context or persistent handle and the AK context or persistent handle from the same TPM.
4. A fresh 32-byte one-time challenge nonce issued by the enrollment control plane; this exact nonce is used as the MakeCredential secret and is never included in the report or command-line arguments.
5. Absolute paths and SHA-256 pins for OpenSSL, `tpm2_readpublic`, `tpm2_makecredential`, and `tpm2_activatecredential`.
6. Optional AK/EK authorization files with owner-only permissions.

The EK certificate validation uses OpenSSL strict path validation (`verify -x509_strict`) and checks the required subset of TCG EK Credential Profile v2.7 implemented by this release: critical BasicConstraints with `CA:FALSE`, critical KeyUsage matching the public-key type, TPM Manufacturer/Model/Version `directoryName` SAN attributes, Authority Key Identifier, and the TCG EK certificate EKU when the extension is present. RSA is limited to 2048–4096 bits; ECC is limited to `prime256v1` and `secp384r1`.

## Execution sequence

1. Verify the change record and manufacturer root bundle out of band. Do not treat a path supplied by the enrolling host as proof that the root is genuine.
2. Resolve every executable to a real absolute non-symlink file. Record package provenance and SHA-256; the utility rechecks these digests before and after every invocation.
3. Obtain a fresh nonce from the enrollment control plane and retain its signed issuance/audit record. The utility accepts the nonce as input and records its SHA-256; it does not contact the control plane or authenticate nonce issuance itself. The enrollment authority must compare the report to the independently recorded challenge before approval.
4. Run the utility with the test or hardware qualification class explicitly selected.
5. The utility validates the certificate chain at the supplied timestamp and parses the EK certificate profile.
6. It reads the EK public key from the TPM and requires exact DER SubjectPublicKeyInfo equality with the EK certificate.
7. It reads the AK public key and TPM Name. The current enrollment profile requires a SHA-256 Name (`0x000b` + 32-byte digest).
8. It uses the exact 32-byte control-plane challenge nonce as the MakeCredential secret (the enforced AK Name algorithm is SHA-256), invokes `tpm2_makecredential` with the EK public key and AK Name, then invokes `tpm2_activatecredential` against the TPM AK/EK contexts. The recovered secret must therefore hash to the challenge nonce digest retained by the control plane.
9. Enrollment succeeds only when the recovered secret matches the challenge nonce using constant-time comparison.
10. The utility writes a mode-0600 JSON report. The report stores digests and public identity metadata; it does not include the secret or raw credential blob.
11. An independent enrollment authority reviews the report and approval evidence, then signs the `enrollment_entry` through the existing `tpm-ak-enrollment` trust-root role. The signed manifest remains the only runtime authority for the `hardware_backed` property.

## Example invocation

Replace the paths, digests, contexts, nonce and change reference with values from the approved enrollment procedure:

```bash
python3 scripts/kf22_tpm2_ek_enroll.py \
  --ek-certificate-chain /secure/enrollment/ek-chain.pem \
  --manufacturer-trust-anchors /secure/trust/tpm-manufacturer-roots.pem \
  --manufacturer-roots-review-ref SEC-CHANGE-2026-001 \
  --qualification-class hardware \
  --ek-context 0x81010001 --ak-context /run/kelson/ak.ctx \
  --openssl /usr/bin/openssl --openssl-sha256 <64-lowercase-hex> \
  --tpm2-readpublic /usr/bin/tpm2_readpublic --tpm2-readpublic-sha256 <64-lowercase-hex> \
  --tpm2-makecredential /usr/bin/tpm2_makecredential --tpm2-makecredential-sha256 <64-lowercase-hex> \
  --tpm2-activatecredential /usr/bin/tpm2_activatecredential --tpm2-activatecredential-sha256 <64-lowercase-hex> \
  --challenge-nonce <64-lowercase-hex> --tcti 'device:/dev/tpmrm0' \
  --output /secure/enrollment/kf22-ek-activation-report.json
```

## Software TPM qualification

`scripts/kf22_tpm2_ek_swtpm_qualification.sh` creates an isolated `swtpm`, a test-only CA and EK certificate, and executes the real `tpm2_readpublic`, MakeCredential and ActivateCredential command sequence. The report must declare `qualification_class=software-test` and `hardware_backed=false`. This verifies integration plumbing only. The test root must never be installed in production trust.

The software TPM harness is included in CI alongside Rust `fmt`, `check`, `test` and `clippy` jobs. It has not been executed in environments without the native TPM toolchain.

## Security boundaries and acceptance

- A certificate chain is trusted only relative to the separately reviewed manufacturer root bundle. If the operator supplies an arbitrary root, cryptographic path validation alone does not establish manufacturer provenance.
- The `--qualification-class hardware` flag is an operator declaration and review workflow input, not hardware proof. The utility emits a candidate record; the dedicated signed enrollment authority is responsible for final promotion.
- A successful ActivateCredential operation demonstrates that the AK credential can be activated using the certified EK context. It does not by itself prove firmware integrity, measured boot correctness, or that the TPM is physically attached to an intended motherboard.
- TPM reset, EK replacement, AK replacement, context reuse, authorization failure and challenge replay require explicit negative integration tests on approved TPM hardware.
- K22-040 through K22-048 track the source and software-TPM coverage. Production acceptance additionally requires approved manufacturer roots, physical TPM execution and independent review of the enrollment authority's signing ceremony.
