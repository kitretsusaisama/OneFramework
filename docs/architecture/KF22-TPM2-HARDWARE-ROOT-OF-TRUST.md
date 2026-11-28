# KF22 — TPM 2.0 Hardware Root of Trust

## 1. Purpose

KF22 introduces a concrete TPM 2.0 provider adapter for the KF21 native evidence broker. It verifies a TPM Quote against a pinned Attestation Key (AK), the exact KF21 challenge, a signed AK enrollment policy and signed PCR snapshot reference values.

The adapter is opt-in behind `fleet-attestation-tpm2`. It does not change the generic fleet identity or serving activation authority and does not create a parallel leader, identity or serving-state system. KF22.11 requires a canonical V2 evidence envelope with a TCG PC Client event log and uses the pinned native checker to replay it.

## 2. Trust flow

1. The KF21 broker issues a single-use challenge for a known authority, node, host-identity epoch and serving public key.
2. The node requests a TPM Quote over the policy-selected PCR bank and PCR indices.
3. The attester supplies a canonical `Tpm2QuoteEvidenceV2` envelope containing the exact AK PEM, quote message, TPM signature, serialized PCR snapshot, base64 TCG event log, a 16-byte boot-session label and issue time.
4. KF22 verifies that the AK PEM digest is present in an enforcing signed AK enrollment manifest and that the operator-pinned host identity digest matches.
5. KF22 computes domain-separated `qualifyingData` from the full challenge/identity/serving-key context and calls the digest-pinned `tpm2_checkquote` executable with the expected qualifying data.
6. `tpm2_checkquote` validates the AK signature, quote message, qualifying data and PCR snapshot.
7. The same pinned binary receives `-e <event-log>` and replays the log, comparing reconstructed PCR values with the PCR values selected in the signed Quote.
8. KF22 checks the exact serialized PCR snapshot digest against a separate enforcing signed PCR-reference manifest.
9. KF22 returns verified claims to KF21. The runtime-measurement digest is a domain-separated commitment to both the PCR snapshot and event-log digests. KF21 applies the active fleet trust policy, signs the provider identity statement through its configured remote signer, and persists the receipt through its existing durable path.

## 3. Cryptographic bindings

The qualification value is SHA-256 over a domain separator and length-/fixed-width encoded fields:

- authority key;
- node ID;
- identity epoch;
- exact 16-byte KF21 challenge nonce;
- serving key ID;
- exact 32-byte serving public-key digest;
- 16-byte boot-session label;
- quote issue timestamp.

The qualifier is a 32-byte value passed to `tpm2_checkquote` as lowercase hexadecimal. Changing the nonce, node, epoch, serving key, boot-session label or timestamp changes the expected qualifier and invalidates the quote.

Host identity is pinned using the existing KF20 host-identity digest domain and the SHA-256 digest of the exact canonical AK PEM bytes. Enrollment requires the exact AK PEM representation to be used consistently; re-encoding a key produces a different identity digest and requires an explicit identity rebind.

## 4. Signed policy inputs

### 4.1 AK enrollment manifest

- Canonical JSON with `deny_unknown_fields`.
- Signed by a key authorized for `tpm-ak-enrollment` in an enforcing trust root.
- Its trust-root document and signing key ID must be distinct from the PCR-reference authority.
- Contains a monotonic epoch, validity window and a bounded set of AK entries.
- Each entry pins the exact SHA-256 digest of AK public PEM bytes.
- Revoked keys are rejected.
- `hardware_backed=true` requires the enrollment method `ek-certificate-and-activate-credential` and both EK-chain and ActivateCredential record digests.
- Software/unverified enrollment must use `operator-pinned-software-or-unverified` and cannot carry EK proof digests.

The runtime verifier does not itself perform X.509 EK-chain validation or ActivateCredential. KF22.12 adds `scripts/kf22_tpm2_ek_enroll.py` as a host-local enrollment client: it verifies the EK chain to an offline manufacturer-root bundle using strict OpenSSL path validation, checks the EK certificate profile and exact public-key match to the TPM EK object, reads the AK public key and SHA-256 TPM Name, uses the exact 32-byte one-time challenge nonce as the MakeCredential secret, runs MakeCredential and ActivateCredential on the local TPM, and compares the recovered secret in constant time. It emits a bounded provenance report and an enrollment-entry candidate; it never signs or installs the trust manifest. The trusted enrollment authority must independently review manufacturer-root approval and sign the candidate. A signer authorized for this role is therefore a high-trust administrative principal.

### 4.2 PCR reference manifest

- Canonical JSON with `deny_unknown_fields`.
- Signed under the separate `tpm-pcr-reference-values` role and an enforcing trust root, with a different root document and signer key ID from AK enrollment.
- Contains a monotonic epoch, validity window and exact SHA-256 allowlist of serialized PCR snapshot bytes.
- Snapshot digest values are exact byte-level references, not generic measurements that can be compared across different selections or serialization formats.

Minimum accepted AK-manifest and PCR-manifest epochs are supplied in verifier configuration and must come from a durable, anti-rollback deployment authority. A local config file that can be rolled back by an attacker is not sufficient.

## 5. Executable boundary

The adapter invokes a configured absolute path to `tpm2_checkquote`:

- no shell is used;
- arguments are fixed and passed individually;
- environment is cleared except `LC_ALL=C`;
- stdout, stderr and stdin are disconnected;
- AK, quote, signature and PCR files are written with exclusive creation into a private temporary directory;
- the executable is a bounded regular non-symlink file, its SHA-256 is pinned and checked before and after invocation;
- on Unix, it must be executable and not group/world writable;
- the child process is killed on monotonic timeout;
- a local fail-fast semaphore caps concurrent TPM processes at eight, independently of the KF21 broker's own request cap.

The deployment must still mount the executable from a root-owned, immutable or read-only image path. Digest checks are defense in depth; they do not turn a writable package directory into a trusted supply-chain boundary.

## 6. Measurement semantics and limitations

KF22.11 upgrades the evidence envelope to `Tpm2QuoteEvidenceV2` and makes a TCG PC Client crypto-agile event log mandatory. The same digest-pinned `tpm2_checkquote` executable verifies the Quote signature and qualifying data, then parses/replays the event log and compares the reconstructed selected PCR values with the PCR snapshot carried by the Quote. The event-log bytes and PCR-snapshot bytes are both committed into the KF21 `runtime_measurement_sha256` receipt digest.

The accepted event log is conservatively capped at 60 KiB because the inspected tpm2-tools 5.7 loader narrows its file-read length to 16 bits. The adapter rejects larger inputs rather than allowing truncation. KF22.11 does **not** appraise individual event contents against a TCG PC Client Reference Integrity Manifest (RIM) or an organization-specific software/firmware baseline.

There was a second, narrower limitation in the KF22.11 baseline: tpm2-tools 5.7 replays the digest values recorded in the event log and compares reconstructed PCR values with the quote, but its `foreach_event2` call site does not propagate the `verify_digests` return value as a parser failure. KF22.12 closes that specific failure path for event types whose EventData digest is directly defined and implemented by the reviewed upstream verifier. KELSON now performs those checks itself and returns a fatal error on mismatch before native PCR replay. The upstream helper's return-value limitation remains in the pinned binary; KELSON does not rely on that return value for the covered types.

The KELSON parser directly verifies raw EventData digests for `EV_S_CRTM_VERSION`, `EV_SEPARATOR`, `EV_EFI_VARIABLE_DRIVER_CONFIG` and `EV_EFI_GPT_EVENT`, and enforces their PCR placement requirements; it does not infer `EV_IPL` payload semantics because the TCG PC Client profile leaves that event caller-defined. It validates zero digests on `EV_NO_ACTION`, rejects malformed crypto-agile structures, unsupported hash algorithms, duplicate algorithms, out-of-range PCR indices, truncated records and trailing bytes. Other event types—including external image/UKI/object measurements—are counted as **unappraised** rather than incorrectly hashing their descriptive EventData as though it were the measured object. Those events still participate in native PCR replay but require signed RIM/reference-value appraisal for content approval. This closes K22-039 for the explicitly covered direct-payload event classes; it does **not** provide complete RIM appraisal or end-to-end measured-boot integrity.

The PC Client event-log parser currently accepts SHA-1, SHA-256, SHA-384 and SHA-512 crypto-agile banks, caps the Spec ID algorithm list at 16 and the log at 60 KiB, and caps post-header records at 4,096. SHA-1 is accepted only to validate a legacy TCG PCR bank; it is not used for signatures, trust roots, host identities, manifest digests or policy decisions. Unsupported banks fail closed rather than being silently ignored. The 60 KiB limit remains because the inspected tpm2-tools 5.7 native loader narrows its file-read length to 16 bits.

The `boot_session_id_hex` is a random 16-byte per-attestation label bound into qualifying data. It is not an OS boot identifier read from trusted firmware and must not be described as one.

## 7. Threat model

KF22 is intended to resist:

- replay of a previously captured quote against a new KF21 nonce;
- substitution of a quote from another node, identity epoch or serving key;
- use of an un-enrolled or revoked AK;
- use of an unsigned, non-enforcing, expired or below-minimum-epoch AK/PCR policy;
- PCR snapshots outside the signed allowlist;
- event logs that do not replay to the selected quoted PCR values;
- caller-supplied provider labels or hardware provenance claims;
- post-configuration replacement of the `tpm2_checkquote` binary detectable through executable digest checks;
- unbounded evidence input and unbounded verifier process execution.

KF22 does not by itself resist a compromised firmware/RTM measurement chain, malicious enrollment authority, compromised root signing keys, host kernel subversion after measurement, or a false `hardware_backed` assertion by an authorized enrollment signer. Those require independent trust anchors, operational controls and event-log appraisal.

## 8. Integration contract

The verifier implements `RuntimeNativeHostEvidenceVerifier`. Its output is consumed by `RuntimeFleetAttestationBroker`; the broker remains responsible for active fleet policy, provider statement signing, challenge consumption and durable provenance. KF22 must not write fleet membership, node leases or serving activation state directly.

## 9. Normative and implementation references

- `tpm2_checkquote` verifies the quote signature and, when supplied, qualifying data and PCR values. It accepts serialized PCR output without a separate PCR list; see the [tpm2-tools manual](https://tpm2-tools.readthedocs.io/en/latest/man/tpm2_checkquote.1/).
- The IETF's [RFC 9683](https://www.rfc-editor.org/rfc/rfc9683.html) describes the combined use of TPM PCRs, a Quote and an event log. KF22.11 implements Quote validation and event-log replay, but not full RIM appraisal.
- The [tpm2-tools 5.7 `tpm2_checkquote` source](https://github.com/tpm2-software/tpm2-tools/blob/5.7/tools/misc/tpm2_checkquote.c) implements `-e/--eventlog`, replays the log and compares computed PCRs against the PCR data supplied with the quote.

## 10. KF22.12 EK certificate and ActivateCredential enrollment

The operator enrollment utility is `scripts/kf22_tpm2_ek_enroll.py`. It requires absolute, SHA-256-pinned, regular non-symlink paths for OpenSSL, `tpm2_readpublic`, `tpm2_makecredential` and `tpm2_activatecredential`. Each tool is re-hashed before and after execution, invoked directly without a shell, with a sanitized environment and bounded deadline. The TCTI value is passed only through `TPM2TOOLS_TCTI`.

The EK certificate bundle must contain the leaf first and then zero or more intermediates; roots are supplied separately as an offline manufacturer trust-anchor bundle. The utility applies `openssl verify -x509_strict` at the selected Unix time and checks the currently published TCG EK Credential Profile v2.7 subset used by this deployment: a critical `BasicConstraints CA:FALSE`, critical Key Usage appropriate to RSA/ECC EK use, required `directoryName` SAN TPMManufacturer/TPMModel/TPMVersion attributes, Authority Key Identifier, and the TCG EK certificate EKU if an EKU extension is present. This implementation intentionally limits RSA to 2048–4096 bits and ECC to prime256v1/secp384r1.

The leaf certificate SPKI DER must exactly match the public key read from the TPM EK context. The AK public key and its TPM Name are read from the same TPM; the current enrollment profile requires a SHA-256 Name (algorithm ID 0x000b, 32-byte digest). The exact fresh 32-byte enrollment challenge nonce is passed as the `tpm2_makecredential` secret with the TPM EK public key and AK Name. Because the AK Name is constrained to SHA-256, the secret length fits the digest-sized credential response. The resulting credential blob is then passed to `tpm2_activatecredential` using the AK and EK contexts. Enrollment succeeds only when the returned secret exactly matches the exact challenge nonce. Optional AK/EK authorization values are read from owner-only files and passed through tpm2-tools `file:` authorization syntax.

The output JSON has mode 0600 and contains no secret or raw credential blob. It records chain, EK, AK Name, challenge, credential-blob, activated-secret and tool digests, plus a domain-separated activation-record digest. It provides an `enrollment_entry` matching `Tpm2AkEnrollmentEntryV1`; the existing dedicated `tpm-ak-enrollment` authority remains responsible for reviewing and signing it. `--qualification-class software-test` always emits `hardware_backed=false`; `--qualification-class hardware` requires an explicit production change/approval reference and a manufacturer-root review. The CLI flag is an operator declaration, not hardware proof by itself: only approved manufacturer roots and a correctly operated enrollment authority can promote the candidate.

The `scripts/kf22_tpm2_ek_swtpm_qualification.sh` workflow exercises the native MakeCredential/ActivateCredential path with a generated test-only CA. It must always emit `hardware_backed=false` and its test root must never be added to production trust. This validates command and certificate plumbing, not a physical hardware root of trust.

## 11. KF22.12 security boundaries

- EK certificate chain validity is tied to the supplied offline manufacturer-root set and explicit review reference. Compromise or misprovisioning of those roots invalidates the hardware-origin assertion.
- ActivateCredential demonstrates that the credentialed AK and the certified EK are resident on the same TPM instance for the activation operation; the challenge nonce digest and report digest make the enrollment transaction correlatable to the control plane’s separately recorded challenge. The utility does not fetch or authenticate the challenge from the control plane; the enrollment authority must verify that correlation before signing.
- The utility is host-local. It does not provide remote TPM command transport, does not import EK certificates into a trust database and does not sign the manifest.
- TPM owner/endorsement hierarchy authorization and AK authorization must be supplied through protected files when the device requires them. Secrets are copied into a mode-0700 temporary directory and removed when the process exits.
- Software TPM qualification cannot satisfy `hardware_backed=true`.


## 12. KF22.12 implementation status and acceptance

The host-local enrollment utility and the software-TPM CI harness are implementation artifacts, not an automatic hardware trust-root enrollment service. The utility creates an evidence report only. The AK enrollment authority must independently review the actual manufacturer-root provenance, approval/change reference, executable provenance, EK/AK identity match and ActivateCredential result before signing an enrollment entry. `hardware_backed=true` remains an authority-controlled property.

The certificate checks implement a strict deployment subset of the TCG EK Credential Profile v2.7. Manufacturer-specific certificate variants must be tested against approved real vendor chains before rollout. The software TPM uses a generated test CA and is required to produce `hardware_backed=false`; it cannot satisfy a hardware-required policy. The enrollment tool and its Python tests are wired into the KF22 qualification workflow.
