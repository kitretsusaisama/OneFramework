use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct HeartbeatMonitor {
    heartbeats: HashMap<String, Instant>,
    timeout: Duration,
}

impl HeartbeatMonitor {
    pub fn new(timeout: Duration) -> Self {
        Self {
            heartbeats: HashMap::new(),
            timeout,
        }
    }

    pub fn record_heartbeat(&mut self, node_id: impl Into<String>) {
        self.heartbeats.insert(node_id.into(), Instant::now());
    }

    pub fn is_alive(&self, node_id: &str) -> bool {
        if let Some(last) = self.heartbeats.get(node_id) {
            last.elapsed() <= self.timeout
        } else {
            false
        }
    }

    pub fn dead_nodes(&self) -> Vec<String> {
        self.heartbeats
            .iter()
            .filter(|(_, &last)| last.elapsed() > self.timeout)
            .map(|(id, _)| id.clone())
            .collect()
    }
}
