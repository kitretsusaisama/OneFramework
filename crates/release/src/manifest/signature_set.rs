use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseSignature {
    pub key_id: String,
    pub algorithm: String,
    pub signature_hex: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignatureSet {
    pub signatures: Vec<ReleaseSignature>,
}

impl SignatureSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, signature: ReleaseSignature) {
        self.signatures.push(signature);
    }

    pub fn get_by_key_id(&self, key_id: &str) -> Option<&ReleaseSignature> {
        self.signatures.iter().find(|s| s.key_id == key_id)
    }

    pub fn is_empty(&self) -> bool {
        self.signatures.is_empty()
    }
}
