use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChannelId {
    pub name: String,
}

impl ChannelId {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}
