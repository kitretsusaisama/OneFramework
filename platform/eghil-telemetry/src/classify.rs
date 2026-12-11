//! Classification + redaction vocabulary (Sentinel S5 §10/§20). Sensitivity is
//! attached to events by the classify processor and consumed by policy/redact.

use serde::{Deserialize, Serialize};

/// Kernel default sensitive field names (never emitted in clear; mirrors the
/// S1 redaction list so behaviour carries over).
pub const DEFAULT_SECRET_FIELDS: &[&str] = &[
    "password",
    "secret",
    "jwt_secret",
    "authorization",
    "cookie",
    "token",
    "api_key",
    "otp",
    "ssn",
    "credit_card",
    "phi",
];

/// Field names carrying personal data (redacted outside incident capture).
pub const DEFAULT_PII_FIELDS: &[&str] = &["email", "phone", "address", "date_of_birth", "name"];

/// Field names carrying protected health information (MNC-042).
///
/// HIPAA's identifiers as they appear as *field names* in this tree — the
/// appointments model stores the patient's name under `patient`, so a
/// vocabulary that stops at `name` misses the one field that matters. The last
/// group is the rendered message: a body carries whatever the body says, so a
/// body is PHI by construction and cannot be cleaned by key-matching alone.
///
/// `message` is deliberately absent: it is the log line's own text, and
/// masking it would blind the log it is meant to protect.
pub const DEFAULT_PHI_FIELDS: &[&str] = &[
    // identity
    "patient",
    "patient_id",
    "patient_name",
    "mrn",
    "dob",
    "birth_date",
    "date_of_birth",
    "first_name",
    "last_name",
    "full_name",
    "given_name",
    "family_name",
    "email",
    "email_address",
    "phone",
    "phone_number",
    "address",
    "street_address",
    "postal_code",
    "zip_code",
    "ssn",
    // coverage and clinical
    "insurance_id",
    "member_id",
    "policy_number",
    "beneficiary_id",
    "diagnosis",
    "icd_code",
    "prescription",
    "medication",
    "allergy",
    // the rendered message
    "body",
    "text",
    "html",
    "template",
    "subject",
];

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Sensitivity {
    Public,
    #[default]
    Internal,
    Sensitive,
    Secret,
}

/// True when `field` matches a secret keyword (case-insensitive substring on
/// word-ish boundaries, same spirit as the S1 line redactor).
pub fn is_secret_field(field: &str) -> bool {
    let lower = field.to_ascii_lowercase();
    // Treat separators interchangeably (X-Api-Key == x_api_key == xapikey).
    let squashed: String = lower.chars().filter(|c| *c != '-' && *c != '_').collect();
    DEFAULT_SECRET_FIELDS
        .iter()
        .any(|s| lower == *s || lower.contains(s) || squashed.contains(&s.replace('_', "")))
}

pub fn is_pii_field(field: &str) -> bool {
    let lower = field.to_ascii_lowercase();
    DEFAULT_PII_FIELDS
        .iter()
        .any(|s| lower == *s || lower.ends_with(s))
        || is_phi_field(field)
}

/// True when `field` names protected health information (MNC-042).
///
/// Matching is on whole words, never on a loose substring: `patient_name`,
/// `patientName` and `patient` all match `patient`, while `filename`,
/// `username` and `context` match nothing — a substring rule would mask a
/// file name because it ends in `name`, and a log full of `[REDACTED]` file
/// names is a log nobody reads.
pub fn is_phi_field(field: &str) -> bool {
    let lower = field.to_ascii_lowercase();
    if DEFAULT_PHI_FIELDS.iter().any(|p| lower == *p) {
        return true;
    }
    // The words come from the ORIGINAL spelling: lowercasing first would
    // fold `patientName` into one word and lose the hump that splits it.
    let words = words_of(field);
    DEFAULT_PHI_FIELDS
        .iter()
        .any(|p| words.iter().any(|w| w == p))
}

/// The words of a field name: split on separators and on camelCase humps.
fn words_of(field: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut previous_was_lower = false;
    for c in field.chars() {
        if !c.is_ascii_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            previous_was_lower = false;
            continue;
        }
        if c.is_ascii_uppercase() && previous_was_lower {
            words.push(std::mem::take(&mut current));
        }
        current.push(c.to_ascii_lowercase());
        previous_was_lower = c.is_ascii_lowercase();
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// Classify a field bag: presence of secret-named keys escalates to Secret,
/// PII keys to Sensitive, otherwise Internal.
pub fn classify_fields(fields: &serde_json::Map<String, serde_json::Value>) -> Sensitivity {
    let mut max = Sensitivity::Internal;
    for key in fields.keys() {
        if is_secret_field(key) {
            return Sensitivity::Secret;
        }
        if is_pii_field(key) && max < Sensitivity::Sensitive {
            max = Sensitivity::Sensitive;
        }
    }
    max
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn secret_fields_detect() {
        assert!(is_secret_field("password"));
        assert!(is_secret_field("X-Api-Key"));
        assert!(!is_secret_field("user_id"));
    }

    #[test]
    fn classify_escalates() {
        let m = json!({"user": 1}).as_object().unwrap().clone();
        assert_eq!(classify_fields(&m), Sensitivity::Internal);
        let m = json!({"email": "a@b.c"}).as_object().unwrap().clone();
        assert_eq!(classify_fields(&m), Sensitivity::Sensitive);
        let m = json!({"password": "x"}).as_object().unwrap().clone();
        assert_eq!(classify_fields(&m), Sensitivity::Secret);
    }

    #[test]
    fn the_phi_vocabulary_covers_the_appointments_model() {
        // The one field that matters: the appointments model stores the
        // patient's name under `patient`, and a vocabulary that stops at
        // `name` misses it.
        assert!(is_phi_field("patient"));
        assert!(is_phi_field("patient_name"));
        assert!(is_phi_field("patientName"));
        assert!(is_phi_field("mrn"));
        assert!(is_phi_field("text"));
        assert!(is_phi_field("subject"));
        // Whole words only: a substring rule would mask a file name because it
        // ends in `name`, and `message` is the log line's own text.
        assert!(!is_phi_field("username"));
        assert!(!is_phi_field("filename"));
        assert!(!is_phi_field("context"));
        assert!(!is_phi_field("message"));
        assert!(!is_phi_field("appointment_slot"));
        // A compound name that still carries the word is still PHI.
        assert!(is_phi_field("patient_id_note"));
    }

    #[test]
    fn a_phi_field_escalates_the_classification() {
        let m = json!({"patient": "Jane Doe"}).as_object().unwrap().clone();
        assert_eq!(classify_fields(&m), Sensitivity::Sensitive);
    }
}
