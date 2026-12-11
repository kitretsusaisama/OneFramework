//! P9b.2: Release channels (`stable|lts-N|preview|nightly`) and compatibility matrix (`REL-001..003`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ChannelKind {
    Stable,
    Lts(u32),
    Preview,
    Nightly,
}

impl ChannelKind {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "stable" => Ok(Self::Stable),
            "preview" => Ok(Self::Preview),
            "nightly" => Ok(Self::Nightly),
            other if other.starts_with("lts-") => {
                let n: u32 = other["lts-".len()..]
                    .parse()
                    .map_err(|_| format!("invalid LTS channel {other:?}"))?;
                Ok(Self::Lts(n))
            }
            other => Err(format!("unknown release channel {other:?}")),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Stable => "stable".to_string(),
            Self::Lts(n) => format!("lts-{n}"),
            Self::Preview => "preview".to_string(),
            Self::Nightly => "nightly".to_string(),
        }
    }
}

/// Signed pointer from a channel name to an immutable release version + digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelPointer {
    pub channel: String,
    pub version: String,
    pub digest: String,
    pub msrv: String,
}

/// Machine-readable compatibility matrix (`compatibility.json`, `REL-003`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompatibilityMatrix {
    pub schema: String,
    pub framework_version: String,
    pub msrv: String,
    pub platforms: Vec<String>,
    pub adapters: BTreeMap<String, String>,
    pub profiles: Vec<String>,
}

impl CompatibilityMatrix {
    pub fn standard(framework_version: impl Into<String>, msrv: impl Into<String>) -> Self {
        Self {
            schema: "eghil.compatibility-matrix/1".to_string(),
            framework_version: framework_version.into(),
            msrv: msrv.into(),
            platforms: vec![
                "x86_64-unknown-linux-gnu".to_string(),
                "aarch64-apple-darwin".to_string(),
                "x86_64-pc-windows-msvc".to_string(),
            ],
            adapters: BTreeMap::from([
                ("eghil.persistence.postgres".into(), ">=0.1.0".into()),
                ("eghil.persistence.mysql".into(), ">=0.1.0".into()),
                ("eghil.cache.memory".into(), ">=0.1.0".into()),
                ("eghil.cache.redis".into(), ">=0.1.0".into()),
                ("eghil.storage.local".into(), ">=0.1.0".into()),
                ("eghil.storage.s3".into(), ">=0.1.0".into()),
                ("eghil.messaging.redis-streams".into(), ">=0.1.0".into()),
            ]),
            profiles: vec![
                "starter".into(),
                "saas".into(),
                "business".into(),
                "enterprise".into(),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_parse_and_compat_matrix_roundtrip() {
        assert_eq!(ChannelKind::parse("stable").unwrap(), ChannelKind::Stable);
        assert_eq!(ChannelKind::parse("lts-1").unwrap(), ChannelKind::Lts(1));
        assert_eq!(ChannelKind::parse("lts-1").unwrap().label(), "lts-1");
        assert!(ChannelKind::parse("unknown").is_err());

        let matrix = CompatibilityMatrix::standard("0.1.0", "1.88");
        let raw = serde_json::to_string(&matrix).unwrap();
        let back: CompatibilityMatrix = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, matrix);
    }
}
