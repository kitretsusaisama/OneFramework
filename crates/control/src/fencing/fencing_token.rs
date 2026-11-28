use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FencingToken {
    pub epoch: u64,
}

impl FencingToken {
    pub fn new(epoch: u64) -> Self {
        Self { epoch }
    }

    pub fn next(&self) -> Self {
        Self {
            epoch: self.epoch + 1,
        }
    }

    pub fn is_newer_than(&self, other: &FencingToken) -> bool {
        self.epoch > other.epoch
    }
}
