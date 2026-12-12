//! Capability-aware conformance matrix builder (`KF12.04`).
//!
//! Manifest declarations are deliberately emitted as NOT_RUN until raw
//! provider-contract evidence is attached. A declared case is not a pass.

use std::collections::BTreeMap;
use std::path::Path;

use eghil_foundation::AppError;
use serde::{Deserialize, Serialize};

use crate::contract::{CredentialRotationSpec, OperationSemantics, ResilienceSpec};
use crate::manifest::{AdapterManifest, CapabilityValue, LifecycleSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CaseEvidenceStatus {
    NotRun,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum QualificationStatus {
    NotRun,
    SourceDeclarationOnly,
    Qualified,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeQualification {
    pub status: QualificationStatus,
    pub rust_native: QualificationStatus,
    pub provider_integration: QualificationStatus,
    pub adversarial_failure_modes: QualificationStatus,
    pub shutdown_under_load: QualificationStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterEvidenceRecord {
    pub id: String,
    pub version: String,
    pub harness: String,
    pub modes: Vec<String>,
    pub declared_capabilities: Vec<String>,
    pub declared_cases: Vec<String>,
    pub skipped_cases: Vec<String>,
    pub tenant_isolation: String,
    pub secret_handling: String,
    pub operations: BTreeMap<String, OperationSemantics>,
    pub resilience: ResilienceSpec,
    pub credential_rotation: CredentialRotationSpec,
    pub lifecycle: LifecycleSpec,
    pub case_statuses: BTreeMap<String, CaseEvidenceStatus>,
    pub qualification: RuntimeQualification,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConformanceEvidence {
    pub schema_version: String,
    pub adapter_count: usize,
    pub adapters: BTreeMap<String, AdapterEvidenceRecord>,
}

/// Builds a versioned matrix without upgrading declarations into test evidence.
pub fn build_evidence(manifests: &[AdapterManifest]) -> Result<ConformanceEvidence, AppError> {
    let mut adapters = BTreeMap::new();
    for manifest in manifests {
        manifest.validate()?;
        let id = manifest.adapter.id.clone();
        if adapters.contains_key(&id) {
            return Err(AppError::validation(format!(
                "duplicate adapter manifest identity: {id}"
            )));
        }
        let declared_capabilities = manifest
            .capabilities
            .iter()
            .filter_map(|(key, value)| {
                matches!(value, CapabilityValue::Bool(true)).then_some(key.clone())
            })
            .collect();
        let mut case_statuses = BTreeMap::new();
        for case in &manifest.conformance.declared_cases {
            case_statuses.insert(case.clone(), CaseEvidenceStatus::NotRun);
        }
        for case in &manifest.conformance.skipped_cases {
            case_statuses.insert(case.clone(), CaseEvidenceStatus::Unsupported);
        }
        let resilience = manifest.resilience.clone().ok_or_else(|| {
            AppError::validation(format!("adapter {id} has no resilience contract"))
        })?;
        let credential_rotation = manifest.credentials.clone().ok_or_else(|| {
            AppError::validation(format!("adapter {id} has no credential contract"))
        })?;
        let record = AdapterEvidenceRecord {
            id: id.clone(),
            version: manifest.adapter.version.clone(),
            harness: manifest.conformance.harness.clone(),
            modes: manifest.adapter.modes.clone(),
            declared_capabilities,
            declared_cases: manifest.conformance.declared_cases.clone(),
            skipped_cases: manifest.conformance.skipped_cases.clone(),
            tenant_isolation: manifest.security.tenant_isolation.clone(),
            secret_handling: manifest.security.secret_handling.clone(),
            operations: manifest.operations.clone(),
            resilience,
            credential_rotation,
            lifecycle: manifest.lifecycle.clone(),
            case_statuses,
            qualification: RuntimeQualification {
                status: QualificationStatus::SourceDeclarationOnly,
                rust_native: QualificationStatus::NotRun,
                provider_integration: QualificationStatus::NotRun,
                adversarial_failure_modes: QualificationStatus::NotRun,
                shutdown_under_load: QualificationStatus::NotRun,
            },
        };
        adapters.insert(id, record);
    }
    Ok(ConformanceEvidence {
        schema_version: "2".to_string(),
        adapter_count: adapters.len(),
        adapters,
    })
}

/// Discover and load all `adapters/*/adapter.toml` manifests under `workspace_root`.
pub fn load_workspace_manifests(workspace_root: &Path) -> Result<Vec<AdapterManifest>, AppError> {
    let adapters_dir = workspace_root.join("adapters");
    let entries = std::fs::read_dir(&adapters_dir)
        .map_err(|e| AppError::internal(format!("read adapters dir: {e}")))?;
    let mut manifests = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| AppError::internal(format!("read dir entry: {e}")))?;
        let manifest_path = entry.path().join("adapter.toml");
        if manifest_path.is_file() {
            let raw = std::fs::read_to_string(&manifest_path).map_err(|e| {
                AppError::internal(format!("read {}: {e}", manifest_path.display()))
            })?;
            manifests.push(AdapterManifest::parse_toml(&raw)?);
        }
    }
    manifests.sort_by(|a, b| a.adapter.id.cmp(&b.adapter.id));
    Ok(manifests)
}

/// Rebuild the checked-in matrix. The file is a source-derived declaration
/// ledger; runtime qualification must update statuses only with raw evidence.
pub fn write_workspace_evidence(workspace_root: &Path) -> Result<ConformanceEvidence, AppError> {
    let manifests = load_workspace_manifests(workspace_root)?;
    let evidence = build_evidence(&manifests)?;
    let evidence_path = workspace_root.join("conformance/evidence/adapters.json");
    if let Some(parent) = evidence_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::internal(format!("create evidence dir: {e}")))?;
    }
    let json = serde_json::to_string_pretty(&evidence)
        .map_err(|e| AppError::internal(format!("serialize adapter evidence: {e}")))?;
    std::fs::write(&evidence_path, format!("{json}\n"))
        .map_err(|e| AppError::internal(format!("write adapter evidence: {e}")))?;
    Ok(evidence)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrix_is_deterministic_and_never_promotes_manifest_declarations_to_passes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let manifests = load_workspace_manifests(root).unwrap();
        assert!(manifests.len() >= 14);
        let evidence = build_evidence(&manifests).unwrap();
        assert_eq!(evidence.adapter_count, manifests.len());
        for adapter in evidence.adapters.values() {
            assert_eq!(
                adapter.qualification.status,
                QualificationStatus::SourceDeclarationOnly
            );
            assert_eq!(
                adapter.qualification.rust_native,
                QualificationStatus::NotRun
            );
            assert!(adapter.case_statuses.values().all(|status| matches!(
                status,
                CaseEvidenceStatus::NotRun | CaseEvidenceStatus::Unsupported
            )));
        }
        let disk_raw =
            std::fs::read_to_string(root.join("conformance/evidence/adapters.json")).unwrap();
        let disk: ConformanceEvidence = serde_json::from_str(&disk_raw).unwrap();
        assert_eq!(
            disk, evidence,
            "conformance/evidence/adapters.json is stale; regenerate from adapter.toml manifests"
        );
    }

    #[test]
    fn duplicate_manifest_ids_are_rejected_instead_of_silently_overwritten() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let mut manifests = load_workspace_manifests(root).unwrap();
        manifests.push(manifests[0].clone());
        assert!(build_evidence(&manifests).is_err());
    }
}
