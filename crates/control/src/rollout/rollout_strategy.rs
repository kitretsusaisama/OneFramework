use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RolloutStrategyKind {
    Immediate,
    BlueGreen,
    Rolling {
        batch_percentage: u8,
    },
    Canary {
        canary_percentage: u8,
        bake_time_seconds: u64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RolloutStrategy {
    pub kind: RolloutStrategyKind,
    pub max_surge_percentage: u8,
    pub max_unavailable_percentage: u8,
}

impl Default for RolloutStrategy {
    fn default() -> Self {
        Self {
            kind: RolloutStrategyKind::Rolling {
                batch_percentage: 20,
            },
            max_surge_percentage: 25,
            max_unavailable_percentage: 0,
        }
    }
}
