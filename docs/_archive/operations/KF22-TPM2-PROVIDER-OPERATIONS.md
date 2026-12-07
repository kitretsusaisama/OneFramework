# KF22 TPM 2.0 Provider Operations

## 1. Production prerequisites

- A supported TPM 2.0 implementation and approved host firmware configuration.
- `tpm2-tools` installed from a reviewed package source.
- `tpm2_checkquote` mounted from a read-only/root-owned image path.
- A reviewed AK enrollment authority and private signing key protected by an approved KMS/HSM or controlled offline signing ceremony.
- A separate PCR reference-value authority.
- Durable anti-rollback storage for minimum AK-enrollment and PCR-reference epochs.
- An independent process that validates the EK certificate chain and successfully performs TPM ActivateCredential before marking an AK hardware-backed.
- A measured-boot event-log collection and appraisal service for any production claim about full boot integrity.

Do not place private signing keys or raw KMS/HSM credentials in the workspace or example files.

## 2. Separate trust roots

Two example templates are provided. The verifier rejects byte-identical trust-root documents, reuse of the same signer key ID, and reuse of the same Ed25519 public key across the two manifests. Generate and govern the key material independently.

- `trust/tpm-ak-enrollment.production.example.toml`
- `trust/tpm-pcr-reference-values.production.example.toml`

They are intentionally invalid until reviewed key IDs and 32-byte Ed25519 public keys are installed. The runtime adapter requires enforcing mode and the exact dedicated role. Do not reuse `release-signing.toml` as a substitute for either provider policy root.

## 3. Enrolling an AK

1. Provision/inspect the TPM and create or load an AK using the approved TPM profile.
2. Export the canonical AK public key as PEM. Do not normalize/rewrite it after digest calculation.
3. Compute its SHA-256 digest and KF20 host identity digest:

   ```bash
   python3 scripts/kf22_tpm2_identity_digest.py /secure/enrollment/ak-public.pem
   ```

4. Pin that identity digest in the existing KF19 host-identity binding under issuer `urn:kelson:attestation:tpm2-ak-sha256:v1`.
5. For hardware-backed enrollment, independently validate the EK certificate chain, run a successful ActivateCredential exchange, retain the audit transcript securely, and record only the transcript digest in the enrollment manifest.
6. The trusted enrollment authority signs the canonical AK manifest under the `tpm-ak-enrollment` role.
7. Persist the manifest bytes, signature envelope, trust-root version, issuer, epoch and audit artifacts in immutable deployment storage.

If EK validation or ActivateCredential is not independently completed, enroll the key as software/unverified. Do not set `hardware_backed=true`.

## 4. PCR reference values

The PCR-reference authority signs an allowlist of exact SHA-256 digests over the serialized PCR snapshot bytes returned by the approved quote collection profile. The selected PCR bank, PCR indices, TPM firmware profile, boot configuration and serialization toolchain are operational inputs and must be documented alongside the signed reference manifest. KF22.11 additionally requires a TCG PC Client event log; the pinned `tpm2_checkquote` verifier replays it and compares reconstructed selected PCR values against the quote's PCR snapshot.

A PCR change must not be silently accepted by adding a new digest. Require a reviewed change record, signed new manifest epoch, rollout plan and rollback criteria. Do not use the snapshot digest as a substitute for event-log replay.

## 5. Configure the verifier

Build with:

```bash
cargo check --locked -p keel-runtime-control --features fleet-attestation-tpm2
```

Construct `Tpm2ToolsEvidenceVerifier` with:

- absolute path to `tpm2_checkquote`;
- SHA-256 digest of the exact executable bytes;
- verifier package version (maximum 28 ASCII bytes; the receipt adds AK/PCR policy epochs);
- signed AK manifest JSON and signature envelope;
- enforcing AK enrollment trust-root TOML;
- signed PCR reference manifest JSON and signature envelope;
- enforcing PCR reference trust-root TOML;
- minimum AK and PCR policy epochs retrieved from a durable anti-rollback authority.

The provider emits a verifier ID containing the exact executable SHA-256 and a verifier-version suffix containing the AK and PCR manifest epochs. Keep the corresponding signed manifest artifacts available in immutable storage for audit.

## 6. Evidence envelope

`Tpm2QuoteEvidenceV2` is canonical JSON with:

- schema `https://kelson.dev/attestation/tpm2-quote/v2`;
- exact AK public PEM bytes encoded as UTF-8;
- `boot_session_id_hex`, exactly 16 bytes of lowercase hex;
- `quote_message_hex`, raw TPM quote message bytes as lowercase hex;
- `quote_signature_hex`, raw TPM signature bytes as lowercase hex;
- `pcr_snapshot_hex`, serialized PCR snapshot bytes as lowercase hex;
- `event_log_base64`, the complete TCG PC Client crypto-agile event log encoded with canonical standard base64;
- `issued_at_unix_ms`.

The entire envelope is bounded by the KF21 256 KiB limit. The event log is limited to 60 KiB because tpm2-tools 5.7's event-log loader uses a 16-bit read length; the provider rejects larger logs rather than risking truncation. The verifier applies additional bounds to each component, a five-minute maximum evidence age and a fail-fast limit of eight concurrent TPM processes per verifier instance. It passes the log using `tpm2_checkquote -e`; native replay failure denies the attestation.

**Payload-integrity limitation:** tpm2-tools 5.7 replays recorded digest values to PCRs, but its selective EventData digest-check helper is not propagated as a fail-closed parser result by the event iteration call site. Do not treat `EventData` bytes as authenticated by KF22.11. Full event-payload digest verification and RIM appraisal remain mandatory before a production measured-boot claim.

## 7. Qualification with a software TPM

Run:

```bash
scripts/kf22_tpm2_swtpm_qualification.sh
```

Prerequisites: Rust 1.92+, Python 3, `swtpm`, `tpm2-tools`, and the normal workspace native build prerequisites.

The script creates an ephemeral `swtpm`, creates an EK and AK, signs a quote over selected PCRs and the KF22 qualifying data, creates a minimal TCG crypto-agile log for the all-zero selected PCR fixture, independently invokes `tpm2_checkquote -e`, then runs the ignored Rust integration test. This proves replay plumbing; it is not a representative measured boot log. It cleans up the software TPM state at exit.

**This proves software-TPM protocol plumbing only.** The generated AK is explicitly enrolled as non-hardware-backed and the test asserts that claim. It cannot qualify hardware identity.

## 8. Revocation and rotation

- Revoke a compromised AK by issuing a new signed enrollment manifest containing its `revoked_at_unix_ms`, with a higher epoch.
- Rotate a PCR reference manifest through a higher signed epoch and require a reviewed change approval.
- Advance durable anti-rollback minimum epochs before permitting new evidence under the new manifest.
- Rebind the KF19 host identity using the existing privileged identity-binding path; do not silently substitute a new AK under an old identity digest.
- Preserve old signed manifest artifacts and signatures for audit, subject to the applicable retention and confidentiality policies.

## 9. Incident response

When quote verification fails, capture only safe diagnostics and the attestation correlation ID. Do not log raw evidence bytes, private keys, KMS credentials, full host identity secrets or TPM authorization values. Treat a tool digest mismatch, invalid quote signature, wrong nonce, revoked AK or unapproved PCR snapshot as a hard denial. Investigate tool/package drift separately from device compromise.

## 8. EK certificate and ActivateCredential enrollment

### 8.1 Prepare reviewed trust inputs

1. Obtain the EK certificate chain from the TPM manufacturer or an approved enterprise TPM credential provider. The PEM chain must be leaf first and must not include its root certificate.
2. Obtain the manufacturer EK CA roots through the organization’s out-of-band trust-root process. Never trust a root merely because it arrived beside the EK certificate.
3. Record the root-review/change approval reference. In hardware mode, it must be a production reference and must not contain `TEST`, `SIM` or `SWTPM`.
4. Provision the TPM EK and AK contexts on the same TPM. The AK Name must be read directly from that TPM.
5. If AK or EK authorization is configured, put each authorization in a separate owner-only file (mode 0600). Do not place secrets on the command line.

### 8.2 Pin tool executables

Resolve each executable to its actual file path (not a symlink), inspect package provenance, and calculate SHA-256. The utility rejects relative paths, symlinks, group/world-writable executables, changed binaries and unbounded outputs.

Example command (replace all paths, digests, contexts and approval references):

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

Use `--ak-auth-file` and/or `--ek-auth-file` for protected authorization files when required. The paths are copied to private temporary files and passed using tpm2-tools `file:` authorization references.

### 8.3 Review and sign

The script does not sign or install policy. Review the JSON report, verify the manufacturer-root approval reference and all executable hashes, and then sign only the `enrollment_entry` through the existing `tpm-ak-enrollment` trust-root role. Retain the complete report as enrollment audit evidence. The signed manifest entry requires the exact `ak_public_pem_sha256`, `hardware_backed=true`, `enrollment_method=ek-certificate-and-activate-credential`, `ek_certificate_chain_sha256` and `ek_activation_record_sha256`.

Do not use `--qualification-class hardware` with a software TPM, a locally generated root, a self-signed EK certificate, or an unreviewed enterprise CA. The `software-test` mode requires a test-labelled approval reference and always emits a non-hardware enrollment entry.

## 9. Event-log payload verification

Before native PCR replay, the adapter now invokes `validate_pc_client_event_log_payloads`. It parses the Spec ID Event03 header and records, validates digest-bank sizes and duplicates, checks `EV_NO_ACTION` zero digests, and verifies direct EventData digests for EV_S_CRTM_VERSION, EV_SEPARATOR, EV_EFI_VARIABLE_DRIVER_CONFIG, EV_EFI_GPT_EVENT, and enforces the PC Client PCR placement for these event classes. EV_IPL remains caller-defined and is not independently appraised without a loader-specific signed profile. Any mismatch is fatal. Other event types and externally measured image/UKI/object records are counted as unappraised and require signed RIM/reference appraisal. The parser’s version and summary counters are bound into `runtime_measurement_sha256` and the verifier version records the `e2` parser revision.

The direct-payload checks close K22-039 for covered event classes, but full measured-boot acceptance remains blocked until the expected RIM and component reference values are available and appraised. Unsupported TCG digest algorithms fail closed; current parser support is SHA-1, SHA-256, SHA-384 and SHA-512. SHA-1 support exists only for legacy PCR-bank event digest checking and must not be reused for signatures, trust roots, identity keys or policy digests.
