//! Data contracts, SLA expectations, and quality standards (P17.1).

use crate::data::identity::{DataContractId, DatasetId};
use crate::data::schema::DataSchemaDefinition;
use crate::identity::TenantId;
use crate::infra::Jurisdiction;
use serde::{Deserialize, Serialize};

/// Service Level Agreement commitments for a data contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataContractSla {
    /// Maximum age of data before it is deemed stale, in seconds.
    pub freshness_seconds: u64,
    /// Target 95th percentile query latency in milliseconds.
    pub target_p95_latency_ms: u64,
    /// Availability target percentage (e.g. 99.9).
    pub availability_target_percent: f64,
}

impl Default for DataContractSla {
    fn default() -> Self {
        Self {
            freshness_seconds: 3600,
            target_p95_latency_ms: 500,
            availability_target_percent: 99.9,
        }
    }
}

/// A formal contract governing dataset consumption, schema versioning, and SLA.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataContract {
    pub id: DataContractId,
    pub dataset_id: DatasetId,
    pub schema: DataSchemaDefinition,
    pub sla: DataContractSla,
    pub owner_team: String,
    pub tenant_id: Option<TenantId>,
    pub jurisdiction: Option<Jurisdiction>,
    pub terms_of_use: String,
}

impl DataContract {
    pub fn new(
        id: DataContractId,
        dataset_id: DatasetId,
        schema: DataSchemaDefinition,
        owner_team: impl Into<String>,
    ) -> Self {
        Self {
            id,
            dataset_id,
            schema,
            sla: DataContractSla::default(),
            owner_team: owner_team.into(),
            tenant_id: None,
            jurisdiction: None,
            terms_of_use: "Default enterprise contract".to_string(),
        }
    }

    pub fn with_sla(mut self, sla: DataContractSla) -> Self {
        self.sla = sla;
        self
    }

    pub fn with_tenant(mut self, tenant_id: TenantId) -> Self {
        self.tenant_id = Some(tenant_id);
        self
    }

    pub fn with_jurisdiction(mut self, jurisdiction: Jurisdiction) -> Self {
        self.jurisdiction = Some(jurisdiction);
        self
    }
}
