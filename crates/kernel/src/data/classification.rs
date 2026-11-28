//! Enterprise Data Classification, Resource Metadata, and Access Invariants (P13.1).

use crate::identity::{PrincipalId, TenantId};
use serde::{Deserialize, Serialize};

/// Hierarchical enterprise data classification levels.
/// Ordered strictly: Public < Internal < Confidential < Restricted < Regulated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DataClassification {
    /// Publicly shareable data without operational or reputational risk.
    Public = 0,
    /// Internal business data restricted to authenticated organization members.
    Internal = 1,
    /// Confidential data requiring explicit role-based authorization.
    Confidential = 2,
    /// Highly sensitive data (credentials, financial details, PII) requiring least privilege.
    Restricted = 3,
    /// Legally regulated data (HIPAA, PCI-DSS, GDPR, FedRAMP) with mandatory audit chaining.
    Regulated = 4,
}

impl std::fmt::Display for DataClassification {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Public => write!(f, "PUBLIC"),
            Self::Internal => write!(f, "INTERNAL"),
            Self::Confidential => write!(f, "CONFIDENTIAL"),
            Self::Restricted => write!(f, "RESTRICTED"),
            Self::Regulated => write!(f, "REGULATED"),
        }
    }
}

/// A classified enterprise resource bound to a tenant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataResource {
    pub resource_id: String,
    pub tenant_id: TenantId,
    pub classification: DataClassification,
    pub labels: Vec<String>,
    pub residency_region: Option<String>,
}

impl DataResource {
    pub fn new(
        resource_id: impl Into<String>,
        tenant_id: TenantId,
        classification: DataClassification,
    ) -> Self {
        Self {
            resource_id: resource_id.into(),
            tenant_id,
            classification,
            labels: Vec::new(),
            residency_region: None,
        }
    }

    pub fn with_labels(mut self, labels: Vec<String>) -> Self {
        self.labels = labels;
        self
    }

    pub fn with_residency(mut self, region: impl Into<String>) -> Self {
        self.residency_region = Some(region.into());
        self
    }
}

/// Request to evaluate data access against classification and residency policies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataAccessRequest {
    pub principal_id: PrincipalId,
    pub tenant_id: TenantId,
    pub resource_id: String,
    pub requested_classification: DataClassification,
    pub operation: String,
    pub caller_region: Option<String>,
}

/// Outcome of evaluating a data access request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DataAccessDecision {
    pub allowed: bool,
    pub reason: String,
    pub max_classification_permitted: DataClassification,
}

impl DataAccessDecision {
    pub fn allow(max_classification: DataClassification) -> Self {
        Self {
            allowed: true,
            reason: "Access granted within classification limits".to_string(),
            max_classification_permitted: max_classification,
        }
    }

    pub fn deny(reason: impl Into<String>, max_classification: DataClassification) -> Self {
        Self {
            allowed: false,
            reason: reason.into(),
            max_classification_permitted: max_classification,
        }
    }
}
