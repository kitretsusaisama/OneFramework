use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlsaBuilder {
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlsaRecipe {
    pub r#type: String,
    pub entry_point: String,
    pub arguments: Vec<String>,
}

/// KF15.02 provenance predicate. Values are explicit inputs/evidence rather
/// than claims inferred by the verifier. `reproducible` is evidence metadata;
/// the verifier never treats it as proof without a separate rebuild result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlsaPredicate {
    pub builder: SlsaBuilder,
    pub recipe: SlsaRecipe,
    pub invocation_id: String,
    #[serde(default)]
    pub source_revision: String,
    #[serde(default)]
    pub build_environment: BTreeMap<String, String>,
    #[serde(default)]
    pub dependency_digests: BTreeMap<String, String>,
    #[serde(default)]
    pub build_steps: Vec<String>,
    #[serde(default)]
    pub artifact_digests: BTreeMap<String, String>,
    #[serde(default)]
    pub reproducible_claim: bool,
}
