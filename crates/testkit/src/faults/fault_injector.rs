use super::latency_spike::LatencySpike;
use super::packet_loss::PacketLossSimulator;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Default, Clone)]
pub struct FaultInjector {
    pub latency: Arc<LatencySpike>,
    pub packet_loss: Arc<PacketLossSimulator>,
}

impl FaultInjector {
    pub fn new(default_delay: Duration, drop_percentage: u32) -> Self {
        Self {
            latency: Arc::new(LatencySpike::new(default_delay)),
            packet_loss: Arc::new(PacketLossSimulator::new(drop_percentage)),
        }
    }
}
