use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

#[derive(Debug, Default)]
pub struct LatencySpike {
    enabled: AtomicBool,
    delay_millis: AtomicU64,
}

impl LatencySpike {
    pub fn new(delay: Duration) -> Self {
        Self {
            enabled: AtomicBool::new(false),
            delay_millis: AtomicU64::new(delay.as_millis() as u64),
        }
    }

    pub fn enable(&self) {
        self.enabled.store(true, Ordering::SeqCst);
    }

    pub fn disable(&self) {
        self.enabled.store(false, Ordering::SeqCst);
    }

    pub async fn apply(&self) {
        if self.enabled.load(Ordering::SeqCst) {
            let ms = self.delay_millis.load(Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
    }
}
