# KF22.11 — TCG Event-Log Collection and Replay

## Delivered

- New canonical `Tpm2QuoteEvidenceV2` envelope with mandatory standard-base64 `event_log_base64`.
- V1 quote envelopes are not accepted by the V2 verifier path; there is no PCR-only downgrade.
- Event log is bounded to 60 KiB, decoded only after a strict encoded-length check, and must round-trip to canonical base64.
- The exact event log is written into the existing private evidence workspace with exclusive creation and private directory permissions.
- The same digest-pinned `tpm2_checkquote` binary receives `-e <event-log>` alongside the AK, quote, signature, PCR snapshot and challenge qualifier.
- `tpm2_checkquote` performs TCG event-log parsing/replay and compares reconstructed selected PCR values to the supplied quoted PCR values before success.
- The KF21 `runtime_measurement_sha256` claim now commits to both the PCR snapshot digest and the event-log digest using `kelson-kf22-tpm2-replayed-measurement/v1`.
- The software TPM harness emits a minimal Spec ID Event03 crypto-agile log whose replay must match the software TPM's all-zero selected PCR fixture. It then appends a PCR0 event with an intentionally incorrect digest and requires native replay to reject the tampered log.

## Why native replay

The tpm2-tools 5.7 `tpm2_checkquote` source exposes `-e/--eventlog` and, when an event log is provided with PCR data, parses the log and compares recomputed PCR values to the quote values. This avoids maintaining a second TCG event-log parser in Kelson. The exact executable remains digest-pinned as in KF22.

## Hard limit

The inspected tpm2-tools 5.7 implementation loads the event log through a 16-bit read-length variable. KF22.11 therefore caps the input at 60 KiB. It rejects over-limit logs rather than truncating them. This is a conservative compatibility bound, not a claim that PC Client event logs are naturally limited to 60 KiB. A later increment must adopt a reviewed streaming replay engine or an updated native tool interface before supporting larger platform logs.

## What replay proves

Replay establishes that the supplied event log's recorded event digests extend to the selected PCR values carried by the signed TPM Quote. Since quote signature and challenge qualifier verification still run, the replayed state is bound to the current attestation challenge. This is digest-sequence-to-PCR consistency, not full payload authentication.

## What replay does not prove

- It does not appraise each firmware/software event against a TCG PC Client RIM or organization-specific component reference values.
- It does not guarantee fail-closed EventData-to-digest validation. The pinned tpm2-tools 5.7 event-log parser has selective `verify_digests` checks, but its `foreach_event2` call site does not propagate that helper's false return as parse failure. Treat EventData payload bytes as unverified until a hardened parser/appraisal layer is added.
- It does not prove the boot firmware/measurement root itself is uncompromised.
- It does not validate EK certificate chains or run ActivateCredential.
- The software-TPM test fixture proves protocol plumbing only; it does not qualify physical hardware.

## Qualification

Run `scripts/kf22_tpm2_swtpm_qualification.sh` on the KF22 CI runner. The script creates a minimal crypto-agile event log, checks quote and replay via the CLI, confirms an altered PCR0 event is rejected, then invokes the ignored Rust live test with the original event log. This environment does not have Rust, tpm2-tools or swtpm; runtime qualification remains unexecuted here.

## KF22.12 direct EventData digest checks

Before the existing native event-log replay command, the Rust TPM verifier now parses the crypto-agile Spec ID Event03 structure with bounded records and supported hash banks. It fails closed if directly verifiable event data does not match its recorded digest. The enforced event classes are EV_S_CRTM_VERSION, EV_SEPARATOR, EV_EFI_VARIABLE_DRIVER_CONFIG and EV_EFI_GPT_EVENT, with their TCG PC Client PCR placement constraints. EV_SEPARATOR accepts the two defined success values (00000000h and FFFFFFFFh) and rejects the platform error digest marker. EV_NO_ACTION digest fields must be all zero.

The validator deliberately does not hash the metadata for external image/UKI/object measurements as if those bytes were the image. EV_IPL is caller-defined by the TCG PC Client profile; its semantics are not guessed from PCR8/PCR12 conventions, it is rejected on PCR0..3 and PCR5..7, and it remains unappraised pending a signed loader-specific profile. External image/UKI/object events and unhandled event types likewise require signed RIM/reference appraisal. The native checker still replays all recorded event digests and compares selected PCRs against the signed quote. The validator ID (`kelson-tcg-pc-client-eventlog-v2`) and event-count/check-count/unappraised-count summary are also included in the runtime measurement digest, so a change to parsing semantics changes the signed runtime measurement.

This closes the tpm2-tools 5.7 `verify_digests` return-value issue only for these well-defined direct-payload classes. It does not create an end-to-end RIM appraisal service or allow a complete measured-boot claim by itself.
