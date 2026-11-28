//! P9b.5: Starter lockfile (`.kelson/starter.lock`) and three-way update engine (`MNC-P9b-4`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StarterLock {
    pub schema: String,
    pub starter: String,
    pub version: String,
    pub channel: String,
    pub digest: String,
    pub generator_version: String,
}

impl StarterLock {
    pub fn new(
        starter: impl Into<String>,
        version: impl Into<String>,
        channel: impl Into<String>,
        digest: impl Into<String>,
    ) -> Self {
        Self {
            schema: "keel.starter-lock/1".to_string(),
            starter: starter.into(),
            version: version.into(),
            channel: channel.into(),
            digest: digest.into(),
            generator_version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileOwnership {
    StarterManaged,
    UserOwned,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreeWayReport {
    pub updated: Vec<String>,
    pub preserved_user_files: Vec<String>,
    pub conflicts: Vec<String>,
}

/// Three-way starter update (`MNC-P9b-4`): never wholesale-replaces user-modified or `UserOwned` files.
pub fn three_way_update(
    base: &BTreeMap<String, String>,
    current: &mut BTreeMap<String, String>,
    target: &BTreeMap<String, String>,
    ownership: &BTreeMap<String, FileOwnership>,
) -> ThreeWayReport {
    let mut report = ThreeWayReport {
        updated: Vec::new(),
        preserved_user_files: Vec::new(),
        conflicts: Vec::new(),
    };

    for (path, new_content) in target {
        if ownership.get(path) == Some(&FileOwnership::UserOwned) {
            report.preserved_user_files.push(path.clone());
            continue;
        }
        let base_content = base.get(path);
        let cur_content = current.get(path);
        match (base_content, cur_content) {
            (Some(b), Some(c)) if b != c && new_content != c => {
                // Both user and upstream modified this file -> preserve user file and report conflict.
                report.preserved_user_files.push(path.clone());
                report.conflicts.push(path.clone());
            }
            _ => {
                current.insert(path.clone(), new_content.clone());
                report.updated.push(path.clone());
            }
        }
    }

    report
}

