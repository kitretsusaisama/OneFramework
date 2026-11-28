use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Debug, Default)]
pub struct PacketLossSimulator {
    drop_percentage: AtomicU32,
    counter: AtomicU32,
}

impl PacketLossSimulator {
    pub fn new(drop_percentage: u32) -> Self {
        Self {
            drop_percentage: AtomicU32::new(drop_percentage.min(100)),
            counter: AtomicU32::new(0),
        }
    }

    pub fn set_drop_percentage(&self, pct: u32) {
        self.drop_percentage.store(pct.min(100), Ordering::SeqCst);
    }

    pub fn should_drop(&self) -> bool {
        let pct = self.drop_percentage.load(Ordering::SeqCst);
        if pct == 0 {
            return false;
        }
        if pct >= 100 {
            return true;
        }
        let c = self.counter.fetch_add(1, Ordering::SeqCst);
        (c % 100) < pct
    }
}
