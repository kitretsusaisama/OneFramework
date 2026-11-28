use super::slsa_predicate::SlsaPredicate;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvenanceSubject {
    pub name: String,
    pub digest: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InTotoStatement {
    pub r#type: String,
    pub predicate_type: String,
    pub subject: Vec<ProvenanceSubject>,
    pub predicate: SlsaPredicate,
}

impl InTotoStatement {
    pub fn new(
        subject_name: impl Into<String>,
        sha256_hex: impl Into<String>,
        predicate: SlsaPredicate,
    ) -> Self {
        let mut digest = std::collections::BTreeMap::new();
        digest.insert("sha256".to_string(), sha256_hex.into());

        let artifact_name = subject_name.into();
        let artifact_digest = digest.get("sha256").cloned().unwrap_or_default();
        let mut predicate = predicate;
        if !artifact_name.is_empty() && !artifact_digest.is_empty() {
            predicate
                .artifact_digests
                .entry(artifact_name.clone())
                .or_insert(artifact_digest);
        }
        Self {
            r#type: "https://in-toto.io/Statement/v1".to_string(),
            predicate_type: "https://slsa.dev/provenance/v1".to_string(),
            subject: vec![ProvenanceSubject {
                name: artifact_name,
                digest,
            }],
            predicate,
        }
    }
}
