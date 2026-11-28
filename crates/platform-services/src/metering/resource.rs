//! Metered resource types and cost evaluation (P10.15).

use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::time::SystemTime;
use uuid::Uuid;

/// Quantifiable units of resource consumption across Kelson platform clusters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum MeteredResource {
    ComputeMs(u64),
    MemoryMbHours(f64),
    StorageGbHours(f64),
    NetworkEgressBytes(u64),
    ApiRequests(u64),
}

impl MeteredResource {
    /// Computes cost in micro-dollars (1 USD = 1,000,000 µ$) based on standard enterprise rates.
    pub fn calculate_cost_micros(&self) -> u64 {
        match self {
            // $0.000010 per 1000ms = 10 µ$ per 1000ms
            Self::ComputeMs(ms) => (ms * 10) / 1000,
            // $0.005 per MB-hour = 5,000 µ$ per MB-hour
            Self::MemoryMbHours(mbh) => (mbh * 5000.0) as u64,
            // $0.10 per GB-month (~720h) = ~138 µ$ per GB-hour
            Self::StorageGbHours(gbh) => (gbh * 138.0) as u64,
            // $0.08 per GB egress = ~0.08 µ$ per 1024 bytes
            Self::NetworkEgressBytes(bytes) => (bytes * 80) / 1_048_576,
            // $1.00 per 1,000,000 requests = 1 µ$ per request
            Self::ApiRequests(count) => *count,
        }
    }
}

/// An immutable record of measured resource consumption.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeteringRecord {
    pub record_id: Uuid,
    pub tenant_id: TenantId,
    pub timestamp: SystemTime,
    pub resource: MeteredResource,
    pub cost_micros: u64,
}

impl MeteringRecord {
    pub fn new(tenant_id: TenantId, resource: MeteredResource, timestamp: SystemTime) -> Self {
        let cost_micros = resource.calculate_cost_micros();
        Self {
            record_id: Uuid::now_v7(),
            tenant_id,
            timestamp,
            resource,
            cost_micros,
        }
    }
}
