//! Compliance and high-assurance audit services (HIPAA, SOC2, MNC-021, P10.11).

pub mod ai_safety;
pub mod audit_chain;
pub mod data_governance;
pub mod policy_engine;

pub use ai_safety::{AiSafetyError, AiSafetyGuard, AiSafetyPolicy};
pub use audit_chain::{AuditAction, AuditChainLedger, AuditRecord, GENESIS_HASH};
pub use data_governance::{
    DataDeletionRequest, DataDeletionStatus, DataGovernanceEngine, DataGovernanceError,
    DataLineageRecord, DataRetentionPolicy, LINEAGE_GENESIS_HASH,
};
pub use policy_engine::{
    EnterprisePolicy, ExceptionRegistry, PolicyEngine, PolicyError, PolicyEvaluationResult,
    PolicyException, PolicyRule, PolicySeverity, PolicyViolation,
};
