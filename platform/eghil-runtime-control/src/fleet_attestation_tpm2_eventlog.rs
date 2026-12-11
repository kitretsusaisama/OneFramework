//! Strict TCG PC Client crypto-agile event-log parser and payload-digest checks.
//!
//! PCR replay remains the responsibility of the independently pinned
//! `tpm2_checkquote -e` process. This module closes the tpm2-tools 5.7
//! `verify_digests` return-value gap for event classes whose TCG profile defines
//! the EventData bytes (or a defined subrange) as the measured payload.
//! Event types that measure an external object are reported as opaque and must
//! be appraised against a RIM/reference-value source; their EventData is not
//! incorrectly hashed as if it were the measured object. Caller-defined
//! EV_IPL entries also require a signed loader-specific appraisal profile.
//! external image/UKI/object events are not raw-hashed as their descriptors.

use std::collections::{BTreeMap, BTreeSet};

use eghil_foundation::AppError;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};

pub const KF22_TPM2_EVENTLOG_VALIDATOR_ID: &str = "kelson-tcg-pc-client-eventlog-v2";
pub const KF22_TPM2_MAX_EVENT_COUNT: usize = 4096;
pub const KF22_TPM2_MAX_SPEC_ALGORITHMS: usize = 16;
pub const TCG_EV_NO_ACTION: u32 = 0x0000_0003;
pub const TCG_EV_SEPARATOR: u32 = 0x0000_0004;
pub const TCG_EV_ACTION: u32 = 0x0000_0005;
pub const TCG_EV_EVENT_TAG: u32 = 0x0000_0006;
pub const TCG_EV_S_CRTM_CONTENTS: u32 = 0x0000_0007;
pub const TCG_EV_S_CRTM_VERSION: u32 = 0x0000_0008;
pub const TCG_EV_IPL: u32 = 0x0000_000d;
pub const TCG_EV_EFI_VARIABLE_DRIVER_CONFIG: u32 = 0x8000_0001;
pub const TCG_EV_EFI_GPT_EVENT: u32 = 0x8000_0006;
pub const TCG_EV_EFI_ACTION: u32 = 0x8000_0007;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TcgEventLogValidationSummary {
    pub event_count: usize,
    pub payload_digest_checked_events: usize,
    pub unappraised_events: usize,
    pub no_action_events: usize,
    pub hash_algorithms: Vec<String>,
    pub event_log_sha256: String,
}

#[derive(Debug, Clone, Copy)]
struct HashSpec {
    name: &'static str,
    digest_size: usize,
}

fn hash_spec(algorithm: u16) -> Result<HashSpec, AppError> {
    match algorithm {
        0x0004 => Ok(HashSpec {
            name: "sha1",
            digest_size: 20,
        }),
        0x000b => Ok(HashSpec {
            name: "sha256",
            digest_size: 32,
        }),
        0x000c => Ok(HashSpec {
            name: "sha384",
            digest_size: 48,
        }),
        0x000d => Ok(HashSpec {
            name: "sha512",
            digest_size: 64,
        }),
        _ => Err(AppError::denied(
            "TCG event log contains an unsupported hash algorithm",
        )),
    }
}

fn hash_payload(algorithm: u16, bytes: &[u8]) -> Result<Vec<u8>, AppError> {
    let digest = match algorithm {
        0x0004 => Sha1::digest(bytes).to_vec(),
        0x000b => Sha256::digest(bytes).to_vec(),
        0x000c => Sha384::digest(bytes).to_vec(),
        0x000d => Sha512::digest(bytes).to_vec(),
        _ => {
            return Err(AppError::denied(
                "TCG event log contains an unsupported hash algorithm",
            ))
        }
    };
    Ok(digest)
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn take(&mut self, length: usize, field: &'static str) -> Result<&'a [u8], AppError> {
        let end = self
            .offset
            .checked_add(length)
            .ok_or_else(|| AppError::validation("TCG event-log offset overflow"))?;
        if end > self.bytes.len() {
            return Err(AppError::validation(format!(
                "TCG event log is truncated while reading {field}"
            )));
        }
        let value = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(value)
    }

    fn u8(&mut self, field: &'static str) -> Result<u8, AppError> {
        Ok(self.take(1, field)?[0])
    }

    fn u16(&mut self, field: &'static str) -> Result<u16, AppError> {
        let bytes = self.take(2, field)?;
        Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&mut self, field: &'static str) -> Result<u32, AppError> {
        let bytes = self.take(4, field)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }
}

/// Validates a crypto-agile PC Client event log before invoking native PCR replay.
/// It verifies digest semantics for event types whose measured payload is
/// directly present in EventData, checks EV_NO_ACTION zero digests, and rejects
/// malformed/trailing/ambiguous structures. Opaque image/object events are
/// counted, not falsely authenticated from their descriptive EventData.
pub fn validate_pc_client_event_log_payloads(
    event_log: &[u8],
) -> Result<TcgEventLogValidationSummary, AppError> {
    if event_log.len() < 32 || event_log.len() > 60 * 1024 {
        return Err(AppError::validation(
            "TCG event log is empty, too short or exceeds the strict 60 KiB bound",
        ));
    }

    // TCG_PCR_EVENT legacy header which carries the Spec ID Event03 descriptor.
    let mut reader = Reader::new(event_log);
    let first_pcr = reader.u32("Spec ID PCR index")?;
    let first_type = reader.u32("Spec ID event type")?;
    let first_digest = reader.take(20, "Spec ID legacy digest")?;
    let spec_size = reader.u32("Spec ID event size")? as usize;
    if first_pcr != 0
        || first_type != TCG_EV_NO_ACTION
        || first_digest.iter().any(|byte| *byte != 0)
    {
        return Err(AppError::denied(
            "TCG event log does not begin with a valid EV_NO_ACTION Spec ID record",
        ));
    }
    if spec_size > reader.remaining() || spec_size < 33 {
        return Err(AppError::validation(
            "TCG Spec ID descriptor size is invalid",
        ));
    }
    let spec_bytes = reader.take(spec_size, "Spec ID descriptor")?;
    let mut spec = Reader::new(spec_bytes);
    if spec.take(16, "Spec ID signature")? != b"Spec ID Event03\0" {
        return Err(AppError::denied(
            "TCG event log is not the required crypto-agile Spec ID Event03 format",
        ));
    }
    let _platform_class = spec.u32("platform class")?;
    let _minor = spec.u8("Spec ID minor version")?;
    let major = spec.u8("Spec ID major version")?;
    let _errata = spec.u8("Spec ID errata")?;
    let uintn_size = spec.u8("Spec ID UINTN size")?;
    if major != 2 || !matches!(uintn_size, 1 | 2) {
        return Err(AppError::denied(
            "TCG Spec ID version or UINTN size is outside the supported TPM 2.0 profile",
        ));
    }
    let algorithm_count = spec.u32("Spec ID algorithm count")? as usize;
    if algorithm_count == 0 || algorithm_count > KF22_TPM2_MAX_SPEC_ALGORITHMS {
        return Err(AppError::validation(
            "TCG Spec ID algorithm count is outside strict bounds",
        ));
    }
    let mut algorithms = BTreeMap::new();
    for _ in 0..algorithm_count {
        let algorithm = spec.u16("Spec ID algorithm ID")?;
        let size = spec.u16("Spec ID digest size")? as usize;
        let expected = hash_spec(algorithm)?;
        if size != expected.digest_size || algorithms.insert(algorithm, expected).is_some() {
            return Err(AppError::denied(
                "TCG Spec ID contains a duplicate algorithm or non-standard digest size",
            ));
        }
    }
    let vendor_size = spec.u8("Spec ID vendor-info size")? as usize;
    spec.take(vendor_size, "Spec ID vendor-info")?;
    if spec.remaining() != 0 {
        return Err(AppError::validation(
            "TCG Spec ID descriptor contains trailing bytes",
        ));
    }

    let mut event_count = 0usize;
    let mut payload_digest_checked_events = 0usize;
    let mut unappraised_events = 0usize;
    let mut no_action_events = 0usize;

    while reader.remaining() > 0 {
        event_count = event_count.saturating_add(1);
        if event_count > KF22_TPM2_MAX_EVENT_COUNT {
            return Err(AppError::validation(
                "TCG event log exceeds the maximum event count",
            ));
        }
        let pcr_index = reader.u32("event PCR index")?;
        let event_type = reader.u32("event type")?;
        if pcr_index >= 24 {
            return Err(AppError::denied(
                "TCG PC Client event references a PCR outside 0..23",
            ));
        }
        let digest_count = reader.u32("event digest count")? as usize;
        if digest_count == 0 || digest_count > algorithms.len() {
            return Err(AppError::validation(
                "TCG event digest count is outside the Spec ID algorithm set",
            ));
        }
        let mut digests = Vec::with_capacity(digest_count);
        let mut seen_algorithms = BTreeSet::new();
        for _ in 0..digest_count {
            let algorithm = reader.u16("event digest algorithm")?;
            let spec = algorithms.get(&algorithm).ok_or_else(|| {
                AppError::denied("TCG event uses an algorithm absent from the Spec ID descriptor")
            })?;
            if !seen_algorithms.insert(algorithm) {
                return Err(AppError::denied(
                    "TCG event contains a duplicate digest algorithm",
                ));
            }
            let digest = reader.take(spec.digest_size, "event digest")?.to_vec();
            digests.push((algorithm, digest));
        }
        let event_size = reader.u32("event data size")? as usize;
        if event_size > reader.remaining() {
            return Err(AppError::validation(
                "TCG event data size exceeds the remaining log bytes",
            ));
        }
        let event_data = reader.take(event_size, "event data")?;

        match event_type {
            TCG_EV_NO_ACTION => {
                no_action_events = no_action_events.saturating_add(1);
                if pcr_index != 0
                    || digests
                        .iter()
                        .any(|(_, digest)| digest.iter().any(|byte| *byte != 0))
                {
                    return Err(AppError::denied(
                        "TCG EV_NO_ACTION event has a non-zero digest or invalid PCR index",
                    ));
                }
            }
            TCG_EV_SEPARATOR => {
                if pcr_index > 7 {
                    return Err(AppError::denied(
                        "TCG EV_SEPARATOR is only valid for PCR0..PCR7",
                    ));
                }
                let expected_error_digest = digests.iter().all(|(algorithm, recorded)| {
                    hash_payload(*algorithm, &[1, 0, 0, 0])
                        .map(|calculated| calculated.as_slice() == recorded.as_slice())
                        .unwrap_or(false)
                });
                if expected_error_digest {
                    return Err(AppError::denied(
                        "TCG EV_SEPARATOR records the platform error condition",
                    ));
                }
                if event_data.len() != 4
                    || !(matches!(event_data, [0, 0, 0, 0])
                        || matches!(event_data, [0xff, 0xff, 0xff, 0xff]))
                {
                    return Err(AppError::denied(
                        "TCG EV_SEPARATOR payload is neither 00000000h nor FFFFFFFFh",
                    ));
                }
                verify_raw_event_payload(&digests, event_data, &mut payload_digest_checked_events)?;
            }
            TCG_EV_S_CRTM_VERSION => {
                if pcr_index != 0 {
                    return Err(AppError::denied(
                        "TCG EV_S_CRTM_VERSION is only valid for PCR0",
                    ));
                }
                verify_raw_event_payload(&digests, event_data, &mut payload_digest_checked_events)?;
            }
            TCG_EV_EFI_VARIABLE_DRIVER_CONFIG => {
                if !matches!(pcr_index, 1 | 3 | 5 | 7) {
                    return Err(AppError::denied("TCG EV_EFI_VARIABLE_DRIVER_CONFIG is only valid for PCR1, PCR3, PCR5 or PCR7"));
                }
                verify_raw_event_payload(&digests, event_data, &mut payload_digest_checked_events)?;
            }
            TCG_EV_EFI_GPT_EVENT => {
                if pcr_index != 5 {
                    return Err(AppError::denied(
                        "TCG EV_EFI_GPT_EVENT is only valid for PCR5",
                    ));
                }
                verify_raw_event_payload(&digests, event_data, &mut payload_digest_checked_events)?;
            }
            TCG_EV_IPL => {
                // TCG PFP 1.06 defines EV_IPL as caller-specified event data and
                // deprecates firmware use. It prohibits PCR0..3 and PCR5..7.
                // There is no portable PCR8/PCR12 extraction rule; loader-specific
                // semantics require a signed event profile/RIM.
                if matches!(pcr_index, 0 | 1 | 2 | 3 | 5 | 6 | 7) {
                    return Err(AppError::denied(
                        "TCG EV_IPL is not permitted in PCR0..PCR3 or PCR5..PCR7",
                    ));
                }
                unappraised_events = unappraised_events.saturating_add(1);
            }
            _ => {
                // These event types are replayed by the native checker but this
                // validator does not infer a raw EventData preimage. External
                // image/UKI/object events need a signed RIM/reference policy. A signed RIM
                // or event-type-specific appraisal policy is required.
                unappraised_events = unappraised_events.saturating_add(1);
            }
        }
    }

    let event_log_sha256 = Sha256::digest(event_log);
    let hash_algorithms = algorithms
        .values()
        .map(|spec| spec.name.to_owned())
        .collect();
    Ok(TcgEventLogValidationSummary {
        event_count: event_count + 1,
        payload_digest_checked_events,
        unappraised_events,
        no_action_events: no_action_events + 1,
        hash_algorithms,
        event_log_sha256: event_log_sha256
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    })
}

fn verify_raw_event_payload(
    digests: &[(u16, Vec<u8>)],
    payload: &[u8],
    checked_events: &mut usize,
) -> Result<(), AppError> {
    for (algorithm, recorded) in digests {
        let calculated = hash_payload(*algorithm, payload)?;
        if calculated.as_slice() != recorded.as_slice() {
            return Err(AppError::denied(
                "TCG event digest does not match its directly measurable EventData payload",
            ));
        }
    }
    *checked_events = checked_events.saturating_add(1);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_log(events: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
        let mut log = Vec::new();
        let spec = [
            b"Spec ID Event03\0".as_slice(),
            &0u32.to_le_bytes(),
            &[0, 2, 2, 2],
            &1u32.to_le_bytes(),
            &0x000bu16.to_le_bytes(),
            &32u16.to_le_bytes(),
            &[0],
        ]
        .concat();
        log.extend_from_slice(&0u32.to_le_bytes());
        log.extend_from_slice(&TCG_EV_NO_ACTION.to_le_bytes());
        log.extend_from_slice(&[0u8; 20]);
        log.extend_from_slice(&(spec.len() as u32).to_le_bytes());
        log.extend_from_slice(&spec);
        for (pcr, event_type, payload) in events {
            log.extend_from_slice(&pcr.to_le_bytes());
            log.extend_from_slice(&event_type.to_le_bytes());
            log.extend_from_slice(&1u32.to_le_bytes());
            log.extend_from_slice(&0x000bu16.to_le_bytes());
            let digest = if *event_type == TCG_EV_NO_ACTION {
                vec![0u8; 32]
            } else {
                Sha256::digest(payload).to_vec()
            };
            log.extend_from_slice(&digest);
            log.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            log.extend_from_slice(payload);
        }
        log
    }

    #[test]
    fn verifies_all_supported_crypto_agile_digest_banks() {
        let payload = b"multi-bank firmware version";
        let banks = [
            (0x0004u16, 20usize),
            (0x000bu16, 32usize),
            (0x000cu16, 48usize),
            (0x000du16, 64usize),
        ];
        let mut spec = Vec::new();
        spec.extend_from_slice(b"Spec ID Event03\0");
        spec.extend_from_slice(&0u32.to_le_bytes());
        spec.extend_from_slice(&[0, 2, 2, 2]);
        spec.extend_from_slice(&(banks.len() as u32).to_le_bytes());
        for (algorithm, size) in banks {
            spec.extend_from_slice(&algorithm.to_le_bytes());
            spec.extend_from_slice(&(size as u16).to_le_bytes());
        }
        spec.push(0);
        let mut log = Vec::new();
        log.extend_from_slice(&0u32.to_le_bytes());
        log.extend_from_slice(&TCG_EV_NO_ACTION.to_le_bytes());
        log.extend_from_slice(&[0u8; 20]);
        log.extend_from_slice(&(spec.len() as u32).to_le_bytes());
        log.extend_from_slice(&spec);
        // PCR 0: `EV_S_CRTM_VERSION` describes the core root-of-trust
        // measurement and the validator correctly refuses it on any other PCR
        // (`rejects_wrong_pcr_for_event_type` pins that refusal with pcr=1).
        // This test is about crypto-agile DIGEST BANKS, so the event must be
        // legal before the bank handling it exercises is ever reached.
        log.extend_from_slice(&0u32.to_le_bytes());
        log.extend_from_slice(&TCG_EV_S_CRTM_VERSION.to_le_bytes());
        log.extend_from_slice(&(banks.len() as u32).to_le_bytes());
        for (algorithm, _) in banks {
            log.extend_from_slice(&algorithm.to_le_bytes());
            log.extend_from_slice(&hash_payload(algorithm, payload).unwrap());
        }
        log.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        log.extend_from_slice(payload);

        let summary = validate_pc_client_event_log_payloads(&log).unwrap();
        assert_eq!(summary.payload_digest_checked_events, 1);
        assert_eq!(
            summary.hash_algorithms,
            vec![
                "sha1".to_owned(),
                "sha256".to_owned(),
                "sha384".to_owned(),
                "sha512".to_owned()
            ]
        );
    }

    #[test]
    fn accepts_valid_spec_id_only_log_for_zero_event_software_tpm_fixture() {
        let log = build_log(&[]);
        let summary = validate_pc_client_event_log_payloads(&log).unwrap();
        assert_eq!(summary.event_count, 1);
        assert_eq!(summary.no_action_events, 1);
        assert_eq!(summary.payload_digest_checked_events, 0);
    }

    #[test]
    fn accepts_canonical_no_action_and_action_payloads() {
        let log = build_log(&[
            (0, TCG_EV_NO_ACTION, b"informational".to_vec()),
            (0, TCG_EV_S_CRTM_VERSION, b"firmware-version-1".to_vec()),
        ]);
        let summary = validate_pc_client_event_log_payloads(&log).unwrap();
        assert_eq!(summary.event_count, 3);
        assert_eq!(summary.payload_digest_checked_events, 1);
        assert_eq!(summary.no_action_events, 2);
        assert_eq!(summary.unappraised_events, 0);
    }

    #[test]
    fn rejects_event_data_tampering_even_if_pcr_digest_is_left_unchanged() {
        let mut log = build_log(&[(
            0,
            TCG_EV_S_CRTM_VERSION,
            b"approved firmware version".to_vec(),
        )]);
        let changed = b"tampered firmware version";
        // The Action EventData begins after the 32-byte legacy header, 37-byte
        // Spec ID descriptor, then the event header and 34-byte digest tuple.
        let spec_size = u32::from_le_bytes(log[28..32].try_into().unwrap()) as usize;
        let event_data_size_offset = 32 + spec_size + 4 + 4 + 4 + 2 + 32;
        let event_data_offset = event_data_size_offset + 4;
        let old_size = u32::from_le_bytes(
            log[event_data_size_offset..event_data_size_offset + 4]
                .try_into()
                .unwrap(),
        ) as usize;
        assert_eq!(old_size, changed.len());
        log[event_data_offset..event_data_offset + old_size].copy_from_slice(changed);
        assert!(validate_pc_client_event_log_payloads(&log).is_err());
    }

    #[test]
    fn rejects_nonzero_no_action_digest() {
        let mut log = build_log(&[(0, TCG_EV_NO_ACTION, b"informational".to_vec())]);
        let spec_size = u32::from_le_bytes(log[28..32].try_into().unwrap()) as usize;
        let digest_offset = 32 + spec_size + 8 + 4 + 2;
        log[digest_offset] = 0x01;
        assert!(validate_pc_client_event_log_payloads(&log).is_err());
    }

    #[test]
    fn opaque_event_is_counted_instead_of_raw_hashed() {
        // A UEFI image event's EventData describes a loaded image; the measurement
        // digest represents the image bytes, not this metadata structure.
        let log = build_log(&[(4, 0x8000_0003, b"opaque image metadata".to_vec())]);
        let summary = validate_pc_client_event_log_payloads(&log).unwrap();
        assert_eq!(summary.unappraised_events, 1);
        assert_eq!(summary.payload_digest_checked_events, 0);
    }

    #[test]
    fn caller_defined_ipl_event_data_requires_profile_appraisal() {
        for pcr in [4, 8, 12] {
            let log = build_log(&[(pcr, TCG_EV_IPL, b"loader-defined opaque payload".to_vec())]);
            let summary = validate_pc_client_event_log_payloads(&log).unwrap();
            assert_eq!(summary.payload_digest_checked_events, 0);
            assert_eq!(summary.unappraised_events, 1);
        }
        let forbidden_pcr = build_log(&[(1, TCG_EV_IPL, b"profile-forbidden-pcr".to_vec())]);
        assert!(validate_pc_client_event_log_payloads(&forbidden_pcr).is_err());
    }

    #[test]
    fn enforces_tcg_pcr_placement_for_direct_event_types() {
        let variable = build_log(&[(
            3,
            TCG_EV_EFI_VARIABLE_DRIVER_CONFIG,
            b"uefi-variable-data".to_vec(),
        )]);
        assert_eq!(
            validate_pc_client_event_log_payloads(&variable)
                .unwrap()
                .payload_digest_checked_events,
            1
        );
        let variable_wrong_pcr = build_log(&[(
            2,
            TCG_EV_EFI_VARIABLE_DRIVER_CONFIG,
            b"uefi-variable-data".to_vec(),
        )]);
        assert!(validate_pc_client_event_log_payloads(&variable_wrong_pcr).is_err());

        let gpt = build_log(&[(5, TCG_EV_EFI_GPT_EVENT, b"uefi-gpt-data".to_vec())]);
        assert_eq!(
            validate_pc_client_event_log_payloads(&gpt)
                .unwrap()
                .payload_digest_checked_events,
            1
        );
        let gpt_wrong_pcr = build_log(&[(4, TCG_EV_EFI_GPT_EVENT, b"uefi-gpt-data".to_vec())]);
        assert!(validate_pc_client_event_log_payloads(&gpt_wrong_pcr).is_err());

        let version_wrong_pcr =
            build_log(&[(1, TCG_EV_S_CRTM_VERSION, b"firmware-version".to_vec())]);
        assert!(validate_pc_client_event_log_payloads(&version_wrong_pcr).is_err());
    }

    #[test]
    fn rejects_error_separator_and_accepts_success_separator() {
        let zero_success = build_log(&[(0, TCG_EV_SEPARATOR, vec![0, 0, 0, 0])]);
        assert!(validate_pc_client_event_log_payloads(&zero_success).is_ok());
        let ff_success = build_log(&[(7, TCG_EV_SEPARATOR, vec![0xff, 0xff, 0xff, 0xff])]);
        assert!(validate_pc_client_event_log_payloads(&ff_success).is_ok());
        let failure = build_log(&[(0, TCG_EV_SEPARATOR, vec![1, 0, 0, 0])]);
        assert!(validate_pc_client_event_log_payloads(&failure).is_err());
        let invalid_pcr = build_log(&[(8, TCG_EV_SEPARATOR, vec![0, 0, 0, 0])]);
        assert!(validate_pc_client_event_log_payloads(&invalid_pcr).is_err());
    }

    #[test]
    fn rejects_unknown_hash_algorithms_and_trailing_bytes() {
        let mut log = build_log(&[(1, TCG_EV_ACTION, b"action".to_vec())]);
        let last = log.len();
        log.push(0);
        assert!(validate_pc_client_event_log_payloads(&log).is_err());
        log.truncate(last);
        // Mutate the Spec ID algorithm identifier to an unsupported value.
        let alg_offset = 32 + 16 + 4 + 4 + 1 + 1 + 1 + 1 + 4;
        log[alg_offset] = 0xff;
        log[alg_offset + 1] = 0x7f;
        assert!(validate_pc_client_event_log_payloads(&log).is_err());
    }
}
