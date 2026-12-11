//! D25: the attestation surfaces — the capability diff and the compliance
//! audit.
//!
//! Both are read-only and both are *comparisons*: the capability diff
//! compares what the project asks for with what a release attests it ships,
//! and the compliance audit compares what the project claims to enforce with
//! what the compiled graph actually publishes. A claim without the wiring
//! behind it is a finding, never a pass.

use std::path::Path;
use std::process::ExitCode;

use eghil_registry::PlatformGraph;

/// One thing the comparison found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttestFinding {
    pub code: &'static str,
    pub message: String,
}

impl AttestFinding {
    fn new(code: &'static str, message: impl Into<String>) -> AttestFinding {
        AttestFinding {
            code,
            message: message.into(),
        }
    }
}

/// Compare a project's declared feature set with a release's attested one.
///
/// The release's install manifest is the attestation unit: its `features` are
/// the fused crate's feature set, and its `capabilities` map is what the
/// release says it attests. A feature the project enables that the release
/// does not ship is a finding: that project cannot run against that release.
pub fn capability_diff(root: &Path, manifest_path: &str, json: bool) -> anyhow::Result<ExitCode> {
    use eghil_deployment::install::read_install_manifest;

    let manifest = read_install_manifest(Path::new(manifest_path))
        .map_err(|e| anyhow::anyhow!("doctor --capabilities: {e}"))?;
    let project_features = project_features(root);
    let release_features: Vec<String> = manifest.features.clone();
    let (missing, extra) = diff_features(&project_features, &release_features);
    let mut findings = Vec::new();
    for feature in &missing {
        findings.push(AttestFinding::new(
            "CAP-FEATURE-MISSING",
            format!(
                "the project enables feature {feature:?}, which release {} does not ship",
                manifest.version
            ),
        ));
    }

    if json {
        let report = serde_json::json!({
            "release": manifest.version,
            "tag": manifest.tag,
            "project_features": project_features,
            "release_features": release_features,
            "missing": missing,
            "extra": extra,
            "attested_capabilities": manifest.capabilities,
            "findings": findings
                .iter()
                .map(|finding| serde_json::json!({
                    "code": finding.code,
                    "message": finding.message,
                }))
                .collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        println!(
            "capability diff: project {} feature(s) vs release {} ({})",
            project_features.len(),
            release_features.len(),
            manifest.version
        );
        for finding in &findings {
            println!("  [!!] {} - {}", finding.code, finding.message);
        }
        if !extra.is_empty() {
            println!(
                "  the release ships {} feature(s) this project does not use: {}",
                extra.len(),
                extra.join(", ")
            );
        }
        if let Some(budget) = &manifest.external_budget {
            println!(
                "  the release attests {} external dependencies (budget {})",
                budget.used, budget.budget
            );
        }
    }
    Ok(if findings.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// The difference between the features a project enables and the features a
/// release ships.
///
/// `missing` is the half that matters: the project asks for a feature the
/// release does not carry, so that project cannot run against that release.
pub fn diff_features(
    project_features: &[String],
    release_features: &[String],
) -> (Vec<String>, Vec<String>) {
    let mut missing: Vec<String> = project_features
        .iter()
        .filter(|feature| !release_features.contains(feature))
        .cloned()
        .collect();
    missing.sort();
    let mut extra: Vec<String> = release_features
        .iter()
        .filter(|feature| !project_features.contains(feature))
        .cloned()
        .collect();
    extra.sort();
    (missing, extra)
}

/// The features the project enables on its `kelson` dependency.
///
/// Read from the manifest, not from memory: the pin is the fact.
fn project_features(root: &Path) -> Vec<String> {
    let Ok(raw) = std::fs::read_to_string(root.join("Cargo.toml")) else {
        return Vec::new();
    };
    let Ok(doc) = raw.parse::<toml::Value>() else {
        return Vec::new();
    };
    let mut features: Vec<String> = Vec::new();
    for table in ["dependencies", "dev-dependencies", "build-dependencies"] {
        let Some(deps) = doc.get(table).and_then(toml::Value::as_table) else {
            continue;
        };
        for (name, spec) in deps {
            if name != "kelson" && name != "kelson-framework" {
                continue;
            }
            if let Some(list) = spec.get("features").and_then(toml::Value::as_array) {
                features.extend(
                    list.iter()
                        .filter_map(toml::Value::as_str)
                        .map(str::to_string),
                );
            }
        }
    }
    if features.is_empty() {
        if let Some(deps) = doc
            .get("workspace")
            .and_then(|w| w.get("dependencies"))
            .and_then(toml::Value::as_table)
        {
            for (name, spec) in deps {
                if name != "kelson" && name != "kelson-framework" {
                    continue;
                }
                if let Some(list) = spec.get("features").and_then(toml::Value::as_array) {
                    features.extend(
                        list.iter()
                            .filter_map(toml::Value::as_str)
                            .map(str::to_string),
                    );
                }
            }
        }
    }
    features.sort();
    features.dedup();
    features
}

/// What the project claims to enforce, read from `eghil.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComplianceClaims {
    pub consent: bool,
    pub phi_read_audit: bool,
    /// The project declares no compliance section at all.
    pub declared: bool,
}

/// The project profile file, preferring `eghil.toml` (ADR-0054 §3.1).
///
/// `kelson.toml` is what a project created before the rename carries. It is a
/// file the *user* authored, so it resolves until the one-release window closes
/// instead of failing the project outright.
fn profile_path(root: &Path) -> Option<std::path::PathBuf> {
    ["eghil.toml", "kelson.toml"]
        .iter()
        .map(|name| root.join(name))
        .find(|candidate| candidate.is_file())
}

/// Read the project's compliance claims.
pub fn read_claims(root: &Path) -> ComplianceClaims {
    // ADR-0054 section 3.1: prefer eghil.toml, fall back to the kelson.toml a
    // not-yet-upgraded project still carries. The console does not link the
    // configuration crate (D-62 dependency budget), so the two-name probe lives
    // here rather than in `eghil_configuration::project_profile_path`.
    let Some(profile) = profile_path(root) else {
        return ComplianceClaims {
            consent: false,
            phi_read_audit: false,
            declared: false,
        };
    };
    let Ok(raw) = std::fs::read_to_string(&profile) else {
        return ComplianceClaims {
            consent: false,
            phi_read_audit: false,
            declared: false,
        };
    };
    let Ok(doc) = raw.parse::<toml::Value>() else {
        return ComplianceClaims {
            consent: false,
            phi_read_audit: false,
            declared: false,
        };
    };
    let Some(compliance) = doc.get("compliance") else {
        return ComplianceClaims {
            consent: false,
            phi_read_audit: false,
            declared: false,
        };
    };
    ComplianceClaims {
        consent: compliance
            .get("consent")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false),
        phi_read_audit: compliance
            .get("phi-read-audit")
            .and_then(toml::Value::as_bool)
            .unwrap_or(false),
        declared: true,
    }
}

/// Audit the compliance wiring against the compiled graph.
///
/// * consent capture claimed → the graph must publish the consent
///   operations (`consent.record` and `consent.status`);
/// * a PHI read-audit trail claimed → no READ capability may declare its
///   audit `Forbidden` (that is the opt-out a control must not have).
pub fn compliance_audit(graph: &PlatformGraph, claims: ComplianceClaims) -> Vec<AttestFinding> {
    let mut findings = Vec::new();
    let mut consent_ops: Vec<String> = Vec::new();
    let mut unaudited_reads: Vec<String> = Vec::new();

    for module in &graph.modules {
        for (capability, spec) in &module.capabilities {
            if capability == "consent.record" || capability == "consent.status" {
                consent_ops.push(capability.clone());
            }
            if spec.profile == eghil_foundation::ExecutionProfileKind::Read
                && spec.audit == eghil_registry::Requirement::Forbidden
            {
                unaudited_reads.push(format!("{}.{}", module.name(), capability));
            }
        }
    }
    consent_ops.sort();
    consent_ops.dedup();

    if claims.declared && claims.consent {
        for required in ["consent.record", "consent.status"] {
            if !consent_ops.iter().any(|op| op == required) {
                findings.push(AttestFinding::new(
                    "COMPLIANCE-CONSENT-MISSING",
                    format!(
                        "the project claims consent capture, but the graph publishes no {required} operation"
                    ),
                ));
            }
        }
    }
    if claims.declared && claims.phi_read_audit {
        for capability in &unaudited_reads {
            findings.push(AttestFinding::new(
                "COMPLIANCE-AUDIT-OPT-OUT",
                format!(
                    "{capability} is a READ that declares its audit Forbidden, but the project claims a PHI read-audit trail"
                ),
            ));
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_registry::ModuleManifest;

    fn manifest_with(consent: bool, audit_forbidden: bool) -> ModuleManifest {
        let audit = if audit_forbidden {
            "audit = \"forbidden\""
        } else {
            "audit = \"required\""
        };
        let consent_capability = if consent {
            "\"consent.record\" = { profile = \"COMMAND\" }\n\"consent.status\" = { profile = \"READ\", audit = \"required\" }\n"
        } else {
            ""
        };
        let raw = format!(
            r#"
[module]
name = "notes"
version = "0.1.0"
api = 1
maturity = "L0"
plane = "tenant"
description = "notes"

[capabilities]
read = {{ profile = "READ", {audit} }}
{consent_capability}
[dependencies]
contracts = []

[[routes]]
method = "GET"
path = "/api/v1/notes"
operation = "read"
capability = "read"
name = "read"
"#
        );
        ModuleManifest::from_toml(&raw).expect("the fixture manifest parses")
    }

    fn graph(manifest: ModuleManifest) -> PlatformGraph {
        PlatformGraph::compile(vec![manifest]).expect("the fixture graph compiles")
    }

    #[test]
    fn a_project_feature_the_release_does_not_ship_is_a_finding() {
        let project = vec!["web-core".to_string(), "wasm".to_string()];
        let release = vec!["web-core".to_string(), "ai".to_string()];
        let (missing, extra) = diff_features(&project, &release);
        assert_eq!(missing, vec!["wasm".to_string()]);
        assert_eq!(extra, vec!["ai".to_string()]);
    }

    #[test]
    fn a_claimed_consent_control_without_the_operations_is_a_finding() {
        let graph = graph(manifest_with(false, false));
        let claims = ComplianceClaims {
            consent: true,
            phi_read_audit: false,
            declared: true,
        };
        let findings = compliance_audit(&graph, claims);
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(findings
            .iter()
            .all(|finding| finding.code == "COMPLIANCE-CONSENT-MISSING"));
    }

    #[test]
    fn a_wired_consent_control_passes() {
        let graph = graph(manifest_with(true, false));
        let claims = ComplianceClaims {
            consent: true,
            phi_read_audit: true,
            declared: true,
        };
        assert!(compliance_audit(&graph, claims).is_empty());
    }

    #[test]
    fn a_read_that_opts_out_of_the_audit_is_a_finding() {
        let graph = graph(manifest_with(true, true));
        let claims = ComplianceClaims {
            consent: true,
            phi_read_audit: true,
            declared: true,
        };
        let findings = compliance_audit(&graph, claims);
        assert!(
            findings
                .iter()
                .any(|finding| finding.code == "COMPLIANCE-AUDIT-OPT-OUT"),
            "{findings:?}"
        );
    }

    #[test]
    fn a_project_that_claims_nothing_is_not_a_finding() {
        let graph = graph(manifest_with(false, true));
        let claims = ComplianceClaims {
            consent: false,
            phi_read_audit: false,
            declared: false,
        };
        assert!(compliance_audit(&graph, claims).is_empty());
    }
}
