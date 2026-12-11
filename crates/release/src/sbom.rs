//! KF15.03 SBOM and vulnerability-policy verification.
//!
//! This crate validates produced CycloneDX evidence and a separately signed
//! scanner report. It does not pretend to run a vulnerability scanner; the
//! release pipeline must supply scanner output whose signature is rooted in
//! the security-scanner trust policy.

use eghil_integrity::signature::{SignatureEnvelope, TrustRoot as SignatureTrustRoot};
use kernel::digest::ContentDigest;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnknownLicensePolicy {
    Deny,
    Review,
    Allow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VulnerabilitySeverity {
    None,
    Low,
    Medium,
    High,
    Critical,
}

impl VulnerabilitySeverity {
    fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "none" | "negligible" => Some(Self::None),
            "low" => Some(Self::Low),
            "medium" | "moderate" => Some(Self::Medium),
            "high" => Some(Self::High),
            "critical" => Some(Self::Critical),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VulnerabilityException {
    pub vulnerability_id: String,
    pub component_purl: String,
    pub reason: String,
    pub ticket: String,
    pub approved_by: String,
    pub approved_at_utc: String,
    pub expires_at_utc: String,
    pub approval_key_id: String,
    pub approval_signature: SignatureEnvelope,
}

impl VulnerabilityException {
    /// Approval is signed independently from the scanner report and is
    /// domain-separated to prevent cross-protocol signature reuse.
    pub fn signing_bytes(&self) -> Result<Vec<u8>, SbomPolicyError> {
        #[derive(Serialize)]
        struct Payload<'a> {
            vulnerability_id: &'a str,
            component_purl: &'a str,
            reason: &'a str,
            ticket: &'a str,
            approved_by: &'a str,
            approved_at_utc: &'a str,
            expires_at_utc: &'a str,
            approval_key_id: &'a str,
        }
        let payload = Payload {
            vulnerability_id: &self.vulnerability_id,
            component_purl: &self.component_purl,
            reason: &self.reason,
            ticket: &self.ticket,
            approved_by: &self.approved_by,
            approved_at_utc: &self.approved_at_utc,
            expires_at_utc: &self.expires_at_utc,
            approval_key_id: &self.approval_key_id,
        };
        let mut bytes = b"KELSON-SBOM-EXCEPTION-APPROVAL-V1\0".to_vec();
        bytes.extend(
            serde_json::to_vec(&payload)
                .map_err(|e| SbomPolicyError::ExceptionInvalid(e.to_string()))?,
        );
        Ok(bytes)
    }

    fn verify(
        &self,
        trust: &SignatureTrustRoot,
        now: OffsetDateTime,
    ) -> Result<(), SbomPolicyError> {
        if self.approval_key_id.trim().is_empty()
            || self.approval_signature.key_id != self.approval_key_id
        {
            return Err(SbomPolicyError::ExceptionInvalid(
                "approval key id is missing or does not match the signature".into(),
            ));
        }
        if !trust.is_authorized_for_role("security-exception", &self.approval_key_id) {
            return Err(SbomPolicyError::ExceptionInvalid(format!(
                "key {:?} is not authorized for security-exception role",
                self.approval_key_id
            )));
        }
        let approved =
            parse_time(&self.approved_at_utc).map_err(SbomPolicyError::ExceptionInvalid)?;
        let expires =
            parse_time(&self.expires_at_utc).map_err(SbomPolicyError::ExceptionInvalid)?;
        if approved > now + time::Duration::minutes(5) || expires <= approved {
            return Err(SbomPolicyError::ExceptionInvalid(
                "approval time is in the future or expiry does not follow approval".into(),
            ));
        }
        self.approval_signature
            .verify(trust, &self.signing_bytes()?)
            .map_err(|e| {
                SbomPolicyError::ExceptionInvalid(format!("approval signature rejected: {e}"))
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SbomPolicy {
    pub allowed_licenses: BTreeSet<String>,
    pub denied_licenses: BTreeSet<String>,
    pub unknown_license_policy: UnknownLicensePolicy,
    pub maximum_severity: VulnerabilitySeverity,
    pub maximum_database_age_seconds: u64,
    pub exceptions: Vec<VulnerabilityException>,
    pub require_component_hashes: bool,
}

impl Default for SbomPolicy {
    fn default() -> Self {
        Self {
            allowed_licenses: BTreeSet::new(),
            denied_licenses: BTreeSet::new(),
            unknown_license_policy: UnknownLicensePolicy::Deny,
            maximum_severity: VulnerabilitySeverity::High,
            maximum_database_age_seconds: 24 * 60 * 60,
            exceptions: Vec::new(),
            require_component_hashes: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VulnerabilityFinding {
    pub id: String,
    pub component_purl: String,
    pub severity: String,
    #[serde(default)]
    pub fixed_version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VulnerabilityScanReport {
    pub schema: String,
    pub scanner: String,
    pub scanner_version: String,
    pub generated_at_utc: String,
    pub database_updated_at_utc: String,
    pub sbom_sha256: String,
    pub findings: Vec<VulnerabilityFinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedVulnerabilityScanReport {
    pub report: VulnerabilityScanReport,
    pub signature: SignatureEnvelope,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbomAudit {
    pub component_count: usize,
    pub observed_licenses: BTreeSet<String>,
    pub unknown_license_components: Vec<String>,
    pub sbom_sha256: String,
    pub finding_count: usize,
    pub excepted_findings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SbomPolicyError {
    InvalidSbom(String),
    InvalidReport(String),
    Signature(String),
    DigestMismatch {
        expected: String,
        actual: String,
    },
    UnknownLicense {
        component: String,
    },
    DeniedLicense {
        component: String,
        license: String,
    },
    LicenseNotAllowed {
        component: String,
        license: String,
    },
    SeverityBlocked {
        vulnerability_id: String,
        severity: String,
    },
    StaleDatabase {
        age_seconds: i64,
        maximum_seconds: u64,
    },
    ExceptionInvalid(String),
}

impl std::fmt::Display for SbomPolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSbom(m) => write!(f, "invalid SBOM: {m}"),
            Self::InvalidReport(m) => write!(f, "invalid scanner report: {m}"),
            Self::Signature(m) => write!(f, "scanner report signature rejected: {m}"),
            Self::DigestMismatch { expected, actual } => write!(
                f,
                "SBOM digest mismatch: expected {expected}, actual {actual}"
            ),
            Self::UnknownLicense { component } => {
                write!(f, "component {component:?} has no declared license")
            }
            Self::DeniedLicense { component, license } => {
                write!(f, "component {component:?} uses denied license {license:?}")
            }
            Self::LicenseNotAllowed { component, license } => write!(
                f,
                "component {component:?} uses license {license:?} outside the allowlist"
            ),
            Self::SeverityBlocked {
                vulnerability_id,
                severity,
            } => write!(
                f,
                "vulnerability {vulnerability_id:?} severity {severity:?} exceeds release policy"
            ),
            Self::StaleDatabase {
                age_seconds,
                maximum_seconds,
            } => write!(
                f,
                "vulnerability database is stale: {age_seconds}s > {maximum_seconds}s"
            ),
            Self::ExceptionInvalid(m) => write!(f, "vulnerability exception invalid: {m}"),
        }
    }
}

impl std::error::Error for SbomPolicyError {}

/// Verify CycloneDX structure, component identity/license policy and a signed
/// scanner report bound to the exact SBOM bytes.
pub fn verify_sbom_and_scan(
    sbom_bytes: &[u8],
    signed_report: &SignedVulnerabilityScanReport,
    scanner_trust: &SignatureTrustRoot,
    policy: &SbomPolicy,
    now: OffsetDateTime,
) -> Result<SbomAudit, SbomPolicyError> {
    if scanner_trust.policy_mode() != eghil_integrity::signature::TrustPolicyMode::Enforce {
        return Err(SbomPolicyError::Signature(
            "scanner trust root must use policy mode=enforce".into(),
        ));
    }
    let sbom_sha256 = ContentDigest::of_bytes(sbom_bytes).to_hex();
    let sbom: Value = serde_json::from_slice(sbom_bytes)
        .map_err(|e| SbomPolicyError::InvalidSbom(e.to_string()))?;
    let report = &signed_report.report;
    if report.schema != "kelson.vulnerability-scan/v1" {
        return Err(SbomPolicyError::InvalidReport(format!(
            "unsupported schema {:?}",
            report.schema
        )));
    }
    if report.scanner.trim().is_empty() || report.scanner_version.trim().is_empty() {
        return Err(SbomPolicyError::InvalidReport(
            "scanner name and version are required".into(),
        ));
    }
    if report.sbom_sha256 != sbom_sha256 {
        return Err(SbomPolicyError::DigestMismatch {
            expected: report.sbom_sha256.clone(),
            actual: sbom_sha256,
        });
    }
    if !scanner_trust.is_authorized_for_role("security-scanner", &signed_report.signature.key_id) {
        return Err(SbomPolicyError::Signature(format!(
            "scanner key {:?} is not authorized for security-scanner role",
            signed_report.signature.key_id
        )));
    }
    let report_payload = vulnerability_scan_signing_bytes(report)?;
    signed_report
        .signature
        .verify(scanner_trust, &report_payload)
        .map_err(|e| SbomPolicyError::Signature(e.to_string()))?;

    let generated = parse_time(&report.generated_at_utc).map_err(SbomPolicyError::InvalidReport)?;
    let db_updated =
        parse_time(&report.database_updated_at_utc).map_err(SbomPolicyError::InvalidReport)?;
    if generated > now + time::Duration::minutes(5) || db_updated > now + time::Duration::minutes(5)
    {
        return Err(SbomPolicyError::InvalidReport(
            "report/database timestamp is too far in the future".into(),
        ));
    }
    let age = now - db_updated;
    if age.whole_seconds() < 0 || age.whole_seconds() as u64 > policy.maximum_database_age_seconds {
        return Err(SbomPolicyError::StaleDatabase {
            age_seconds: age.whole_seconds(),
            maximum_seconds: policy.maximum_database_age_seconds,
        });
    }

    if sbom.get("bomFormat").and_then(Value::as_str) != Some("CycloneDX") {
        return Err(SbomPolicyError::InvalidSbom(
            "bomFormat must be CycloneDX".into(),
        ));
    }
    let spec = sbom
        .get("specVersion")
        .and_then(Value::as_str)
        .ok_or_else(|| SbomPolicyError::InvalidSbom("specVersion is missing".into()))?;
    if !matches!(spec, "1.4" | "1.5" | "1.6") {
        return Err(SbomPolicyError::InvalidSbom(format!(
            "unsupported CycloneDX specVersion {spec:?}"
        )));
    }
    let components = sbom
        .get("components")
        .and_then(Value::as_array)
        .ok_or_else(|| SbomPolicyError::InvalidSbom("components must be an array".into()))?;
    let mut refs = BTreeSet::new();
    let mut component_purls = BTreeSet::new();
    let mut observed_licenses = BTreeSet::new();
    let mut unknown_license_components = Vec::new();
    for component in components {
        let name = component
            .get("name")
            .and_then(Value::as_str)
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| SbomPolicyError::InvalidSbom("component is missing name".into()))?;
        let purl = component
            .get("purl")
            .and_then(Value::as_str)
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| {
                SbomPolicyError::InvalidSbom(format!("component {name:?} is missing purl"))
            })?;
        let bom_ref = component
            .get("bom-ref")
            .and_then(Value::as_str)
            .unwrap_or(purl);
        if !refs.insert(bom_ref.to_string()) {
            return Err(SbomPolicyError::InvalidSbom(format!(
                "duplicate component bom-ref {bom_ref:?}"
            )));
        }
        if !component_purls.insert(purl.to_string()) {
            return Err(SbomPolicyError::InvalidSbom(format!(
                "duplicate component purl {purl:?}"
            )));
        }
        if policy.require_component_hashes {
            let hashes = component.get("hashes").and_then(Value::as_array);
            let has_sha256 = hashes.is_some_and(|entries| {
                entries.iter().any(|entry| {
                    entry
                        .get("alg")
                        .and_then(Value::as_str)
                        .is_some_and(|v| v.eq_ignore_ascii_case("SHA-256"))
                        && entry
                            .get("content")
                            .and_then(Value::as_str)
                            .is_some_and(valid_sha256)
                })
            });
            if !has_sha256 {
                return Err(SbomPolicyError::InvalidSbom(format!(
                    "component {name:?} has no valid SHA-256 content hash"
                )));
            }
        }
        let licenses = extract_licenses(component);
        if licenses.is_empty() {
            unknown_license_components.push(name.to_string());
            match policy.unknown_license_policy {
                UnknownLicensePolicy::Deny => {
                    return Err(SbomPolicyError::UnknownLicense {
                        component: name.to_string(),
                    })
                }
                UnknownLicensePolicy::Review | UnknownLicensePolicy::Allow => {}
            }
        }
        for license in licenses {
            observed_licenses.insert(license.clone());
            if policy.denied_licenses.contains(&license) {
                return Err(SbomPolicyError::DeniedLicense {
                    component: name.to_string(),
                    license,
                });
            }
            if !policy.allowed_licenses.is_empty() && !policy.allowed_licenses.contains(&license) {
                return Err(SbomPolicyError::LicenseNotAllowed {
                    component: name.to_string(),
                    license,
                });
            }
        }
    }

    let mut excepted_findings = Vec::new();
    let exceptions = active_exceptions(&policy.exceptions, scanner_trust, now)?;
    let mut finding_ids = BTreeSet::new();
    for finding in &report.findings {
        if finding.id.trim().is_empty() || finding.component_purl.trim().is_empty() {
            return Err(SbomPolicyError::InvalidReport(
                "finding id and component_purl are required".into(),
            ));
        }
        if !finding_ids.insert((finding.id.as_str(), finding.component_purl.as_str())) {
            return Err(SbomPolicyError::InvalidReport(format!(
                "duplicate finding {} for {}",
                finding.id, finding.component_purl
            )));
        }
        if !component_purls.contains(&finding.component_purl) {
            return Err(SbomPolicyError::InvalidReport(format!(
                "finding {} references component absent from SBOM: {}",
                finding.id, finding.component_purl
            )));
        }
        let severity = VulnerabilitySeverity::parse(&finding.severity).ok_or_else(|| {
            SbomPolicyError::InvalidReport(format!("unknown severity {:?}", finding.severity))
        })?;
        if severity > policy.maximum_severity {
            if exceptions.contains(&(finding.id.clone(), finding.component_purl.clone())) {
                excepted_findings.push(finding.id.clone());
            } else {
                return Err(SbomPolicyError::SeverityBlocked {
                    vulnerability_id: finding.id.clone(),
                    severity: finding.severity.clone(),
                });
            }
        }
    }

    Ok(SbomAudit {
        component_count: components.len(),
        observed_licenses,
        unknown_license_components,
        sbom_sha256,
        finding_count: report.findings.len(),
        excepted_findings,
    })
}

fn active_exceptions(
    exceptions: &[VulnerabilityException],
    trust: &SignatureTrustRoot,
    now: OffsetDateTime,
) -> Result<BTreeSet<(String, String)>, SbomPolicyError> {
    let mut active = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for exception in exceptions {
        if exception.vulnerability_id.trim().is_empty()
            || exception.component_purl.trim().is_empty()
            || exception.reason.trim().is_empty()
            || exception.ticket.trim().is_empty()
            || exception.approved_by.trim().is_empty()
        {
            return Err(SbomPolicyError::ExceptionInvalid(
                "vulnerability, purl, reason, ticket and approver are required".into(),
            ));
        }
        let key = (
            exception.vulnerability_id.clone(),
            exception.component_purl.clone(),
        );
        if !seen.insert(key.clone()) {
            return Err(SbomPolicyError::ExceptionInvalid(format!(
                "duplicate exception for {} / {}",
                key.0, key.1
            )));
        }
        exception.verify(trust, now)?;
        let expires =
            parse_time(&exception.expires_at_utc).map_err(SbomPolicyError::ExceptionInvalid)?;
        if expires <= now {
            continue; // a correctly signed but expired exception cannot suppress findings
        }
        active.insert(key);
    }
    Ok(active)
}

/// Canonical scanner-report payload; consumers must sign these exact bytes.
pub fn vulnerability_scan_signing_bytes(
    report: &VulnerabilityScanReport,
) -> Result<Vec<u8>, SbomPolicyError> {
    let mut bytes = b"KELSON-VULNERABILITY-SCAN-REPORT-V1\0".to_vec();
    bytes.extend(
        serde_json::to_vec(report).map_err(|e| SbomPolicyError::InvalidReport(e.to_string()))?,
    );
    Ok(bytes)
}

fn extract_licenses(component: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    if let Some(licenses) = component.get("licenses").and_then(Value::as_array) {
        for item in licenses {
            if let Some(id) = item.pointer("/license/id").and_then(Value::as_str) {
                out.insert(id.to_string());
            } else if let Some(name) = item.pointer("/license/name").and_then(Value::as_str) {
                out.insert(name.to_string());
            } else if let Some(expression) = item.get("expression").and_then(Value::as_str) {
                out.insert(expression.to_string());
            }
        }
    }
    out
}

fn parse_time(value: &str) -> Result<OffsetDateTime, String> {
    OffsetDateTime::parse(value, &Rfc3339)
        .map_err(|e| format!("invalid RFC3339 timestamp {value:?}: {e}"))
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_integrity::signature::SigningKey;

    fn signed_report(
        sbom: &[u8],
        key: &SigningKey,
        key_id: &str,
        now: OffsetDateTime,
    ) -> SignedVulnerabilityScanReport {
        let report = VulnerabilityScanReport {
            schema: "kelson.vulnerability-scan/v1".into(),
            scanner: "grype".into(),
            scanner_version: "0.80.0".into(),
            generated_at_utc: now.format(&Rfc3339).unwrap(),
            database_updated_at_utc: (now - time::Duration::hours(1)).format(&Rfc3339).unwrap(),
            sbom_sha256: ContentDigest::of_bytes(sbom).to_hex(),
            findings: Vec::new(),
        };
        let bytes = vulnerability_scan_signing_bytes(&report).unwrap();
        SignedVulnerabilityScanReport {
            signature: key.sign(key_id, &bytes),
            report,
        }
    }

    fn sbom() -> Vec<u8> {
        br#"{"bomFormat":"CycloneDX","specVersion":"1.5","components":[{"type":"library","bom-ref":"pkg:cargo/serde@1.0.0","name":"serde","version":"1.0.0","purl":"pkg:cargo/serde@1.0.0","hashes":[{"alg":"SHA-256","content":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}],"licenses":[{"license":{"id":"MIT"}}]}]}"#.to_vec()
    }

    fn trust(key: &SigningKey, key_id: &str) -> SignatureTrustRoot {
        SignatureTrustRoot::from_toml(&format!(
            "[roles]\nsecurity-scanner = [\"{key_id}\"]\nsecurity-exception = [\"{key_id}\"]\n\n[[key]]\nid = \"{key_id}\"\npublic_key = \"{}\"\n",
            key.public_key_hex()
        )).unwrap()
    }

    #[test]
    fn signed_fresh_sbom_and_scan_report_pass() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let bytes = sbom();
        let key = SigningKey::from_seed(&[42; 32]).unwrap();
        let report = signed_report(&bytes, &key, "scanner-1", now);
        let policy = SbomPolicy {
            allowed_licenses: BTreeSet::from(["MIT".into()]),
            ..SbomPolicy::default()
        };
        let audit =
            verify_sbom_and_scan(&bytes, &report, &trust(&key, "scanner-1"), &policy, now).unwrap();
        assert_eq!(audit.component_count, 1);
        assert_eq!(audit.finding_count, 0);
    }

    #[test]
    fn sbom_digest_parser_rejects_uppercase_non_canonical_hex() {
        assert!(valid_sha256(&"a".repeat(64)));
        assert!(!valid_sha256(&"A".repeat(64)));
    }

    #[test]
    fn scanner_signature_and_sbom_digest_are_both_bound() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let bytes = sbom();
        let key = SigningKey::from_seed(&[43; 32]).unwrap();
        let mut report = signed_report(&bytes, &key, "scanner-1", now);
        report.report.sbom_sha256 = "0".repeat(64);
        assert!(verify_sbom_and_scan(
            &bytes,
            &report,
            &trust(&key, "scanner-1"),
            &SbomPolicy::default(),
            now
        )
        .is_err());
    }

    #[test]
    fn expired_exception_does_not_hide_a_blocking_vulnerability() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let bytes = sbom();
        let key = SigningKey::from_seed(&[44; 32]).unwrap();
        let mut report = signed_report(&bytes, &key, "scanner-1", now);
        report.report.findings.push(VulnerabilityFinding {
            id: "CVE-2030-0001".into(),
            component_purl: "pkg:cargo/serde@1.0.0".into(),
            severity: "critical".into(),
            fixed_version: None,
        });
        let raw = vulnerability_scan_signing_bytes(&report.report).unwrap();
        report.signature = key.sign("scanner-1", &raw);
        let mut policy = SbomPolicy::default();
        let mut exception = VulnerabilityException {
            vulnerability_id: "CVE-2030-0001".into(),
            component_purl: "pkg:cargo/serde@1.0.0".into(),
            reason: "temporary exception".into(),
            ticket: "SEC-123".into(),
            approved_by: "security-owner".into(),
            approved_at_utc: (now - time::Duration::hours(1)).format(&Rfc3339).unwrap(),
            expires_at_utc: (now - time::Duration::seconds(1)).format(&Rfc3339).unwrap(),
            approval_key_id: "scanner-1".into(),
            approval_signature: key.sign("scanner-1", b"placeholder"),
        };
        exception.approval_signature = key.sign("scanner-1", &exception.signing_bytes().unwrap());
        policy.exceptions.push(exception);
        let result = verify_sbom_and_scan(&bytes, &report, &trust(&key, "scanner-1"), &policy, now);
        assert!(matches!(
            result,
            Err(SbomPolicyError::SeverityBlocked { .. })
        ));
    }
    #[test]
    fn scanner_report_cannot_be_signed_by_a_key_without_scanner_role() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let bytes = sbom();
        let key = SigningKey::from_seed(&[45; 32]).unwrap();
        let mut report = signed_report(&bytes, &key, "scanner-1", now);
        let trust = SignatureTrustRoot::from_toml(&format!(
            "[[key]]\nid = \"scanner-1\"\npublic_key = \"{}\"\n",
            key.public_key_hex()
        ))
        .unwrap();
        let result = verify_sbom_and_scan(&bytes, &report, &trust, &SbomPolicy::default(), now);
        assert!(matches!(result, Err(SbomPolicyError::Signature(_))));
        report.report.findings.clear();
    }

    #[test]
    fn scanner_findings_must_reference_a_component_in_the_sbom() {
        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let bytes = sbom();
        let key = SigningKey::from_seed(&[46; 32]).unwrap();
        let mut report = signed_report(&bytes, &key, "scanner-1", now);
        report.report.findings.push(VulnerabilityFinding {
            id: "CVE-2030-9999".into(),
            component_purl: "pkg:cargo/not-in-sbom@1.0.0".into(),
            severity: "low".into(),
            fixed_version: None,
        });
        report.signature = key.sign(
            "scanner-1",
            &vulnerability_scan_signing_bytes(&report.report).unwrap(),
        );
        let result = verify_sbom_and_scan(
            &bytes,
            &report,
            &trust(&key, "scanner-1"),
            &SbomPolicy::default(),
            now,
        );
        assert!(matches!(result, Err(SbomPolicyError::InvalidReport(_))));
    }
}
