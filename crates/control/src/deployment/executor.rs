//! Deployment executor and canary rollout coordinator.

use super::approval::DeploymentApproval;
use super::error::DeploymentError;
use super::plan::{DeploymentId, DeploymentPlan, DeploymentStrategy};
use super::state::DeploymentState;
use crate::rollout::{CanaryEvaluator, CanaryMetrics};
use kernel::identity::GenerationId;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use time::OffsetDateTime;

/// Record of an active or completed deployment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeploymentRecord {
    pub plan: DeploymentPlan,
    pub state: DeploymentState,
    pub previous_generation: Option<GenerationId>,
    pub traffic_percentage: u8,
    pub updated_at: OffsetDateTime,
}

use serde::{Deserialize, Serialize};

/// Port defining deployment planning, execution, canary verification, and rollback.
#[allow(async_fn_in_trait)]
pub trait DeploymentExecutor: Send + Sync {
    async fn create_deployment(
        &self,
        plan: DeploymentPlan,
        previous_generation: Option<GenerationId>,
    ) -> Result<DeploymentRecord, DeploymentError>;

    async fn get_deployment(&self, id: &DeploymentId) -> Result<DeploymentRecord, DeploymentError>;

    async fn validate_plan(&self, id: &DeploymentId) -> Result<(), DeploymentError>;

    async fn approve_deployment(&self, approval: DeploymentApproval)
        -> Result<(), DeploymentError>;

    async fn start_deployment(&self, id: &DeploymentId) -> Result<(), DeploymentError>;

    async fn advance_traffic(
        &self,
        id: &DeploymentId,
        percentage: u8,
    ) -> Result<(), DeploymentError>;

    async fn evaluate_health_gate(
        &self,
        id: &DeploymentId,
        metrics: &CanaryMetrics,
    ) -> Result<bool, DeploymentError>;

    async fn complete_deployment(&self, id: &DeploymentId) -> Result<(), DeploymentError>;

    async fn rollback(&self, id: &DeploymentId, reason: String) -> Result<(), DeploymentError>;
}

/// Thread-safe in-memory deployment coordinator for fleet management.
#[derive(Debug, Default, Clone)]
pub struct InMemoryDeploymentExecutor {
    deployments: Arc<RwLock<HashMap<DeploymentId, DeploymentRecord>>>,
}

impl InMemoryDeploymentExecutor {
    pub fn new() -> Self {
        Self::default()
    }
}

impl DeploymentExecutor for InMemoryDeploymentExecutor {
    async fn create_deployment(
        &self,
        plan: DeploymentPlan,
        previous_generation: Option<GenerationId>,
    ) -> Result<DeploymentRecord, DeploymentError> {
        let now = OffsetDateTime::now_utc();
        let record = DeploymentRecord {
            plan: plan.clone(),
            state: DeploymentState::Created,
            previous_generation,
            traffic_percentage: 0,
            updated_at: now,
        };

        let mut lock = self
            .deployments
            .write()
            .map_err(|e| DeploymentError::Storage(e.to_string()))?;
        lock.insert(plan.id, record.clone());
        Ok(record)
    }

    async fn get_deployment(&self, id: &DeploymentId) -> Result<DeploymentRecord, DeploymentError> {
        let lock = self
            .deployments
            .read()
            .map_err(|e| DeploymentError::Storage(e.to_string()))?;
        lock.get(id)
            .cloned()
            .ok_or_else(|| DeploymentError::NotFound(*id.as_uuid()))
    }

    async fn validate_plan(&self, id: &DeploymentId) -> Result<(), DeploymentError> {
        let mut lock = self
            .deployments
            .write()
            .map_err(|e| DeploymentError::Storage(e.to_string()))?;
        let record = lock
            .get_mut(id)
            .ok_or_else(|| DeploymentError::NotFound(*id.as_uuid()))?;

        record
            .state
            .validate_transition(&DeploymentState::Validated)?;
        record.state = DeploymentState::Validated;
        record.updated_at = OffsetDateTime::now_utc();
        Ok(())
    }

    async fn approve_deployment(
        &self,
        approval: DeploymentApproval,
    ) -> Result<(), DeploymentError> {
        let now = OffsetDateTime::now_utc();
        let mut lock = self
            .deployments
            .write()
            .map_err(|e| DeploymentError::Storage(e.to_string()))?;
        let record = lock
            .get_mut(&approval.deployment_id)
            .ok_or_else(|| DeploymentError::NotFound(*approval.deployment_id.as_uuid()))?;

        // 1. Verify approval against plan digest and expiration
        approval.verify_against_plan(&record.plan, now)?;

        // 2. Transition state
        let target = DeploymentState::Approved {
            approval: approval.clone(),
        };
        record.state.validate_transition(&target)?;
        record.state = target;
        record.updated_at = now;
        Ok(())
    }

    async fn start_deployment(&self, id: &DeploymentId) -> Result<(), DeploymentError> {
        let now = OffsetDateTime::now_utc();
        let mut lock = self
            .deployments
            .write()
            .map_err(|e| DeploymentError::Storage(e.to_string()))?;
        let record = lock
            .get_mut(id)
            .ok_or_else(|| DeploymentError::NotFound(*id.as_uuid()))?;

        let initial_percentage = match &record.plan.strategy {
            DeploymentStrategy::Canary {
                initial_percentage, ..
            } => *initial_percentage,
            DeploymentStrategy::Rolling { .. } => 10,
            DeploymentStrategy::BlueGreen { .. } => 0,
            DeploymentStrategy::RegionByRegion { .. } => 0,
        };

        let target = DeploymentState::Deploying {
            current_step: "Initial deployment".into(),
            percentage: initial_percentage,
        };

        record.state.validate_transition(&target)?;
        record.state = target;
        record.traffic_percentage = initial_percentage;
        record.updated_at = now;
        Ok(())
    }

    async fn advance_traffic(
        &self,
        id: &DeploymentId,
        percentage: u8,
    ) -> Result<(), DeploymentError> {
        let now = OffsetDateTime::now_utc();
        let mut lock = self
            .deployments
            .write()
            .map_err(|e| DeploymentError::Storage(e.to_string()))?;
        let record = lock
            .get_mut(id)
            .ok_or_else(|| DeploymentError::NotFound(*id.as_uuid()))?;

        let target = DeploymentState::Deploying {
            current_step: format!("Promoted traffic to {percentage}%"),
            percentage,
        };

        record.state.validate_transition(&target)?;
        record.state = target;
        record.traffic_percentage = percentage;
        record.updated_at = now;
        Ok(())
    }

    async fn evaluate_health_gate(
        &self,
        id: &DeploymentId,
        metrics: &CanaryMetrics,
    ) -> Result<bool, DeploymentError> {
        let now = OffsetDateTime::now_utc();
        let mut lock = self
            .deployments
            .write()
            .map_err(|e| DeploymentError::Storage(e.to_string()))?;
        let record = lock
            .get_mut(id)
            .ok_or_else(|| DeploymentError::NotFound(*id.as_uuid()))?;

        match &record.plan.strategy {
            DeploymentStrategy::Canary { thresholds, .. } => {
                let healthy = CanaryEvaluator::is_healthy(metrics, thresholds);
                if !healthy {
                    let reason = format!(
                        "Canary violation: error rate {:.4} (max {:.4}), p99 {}ms (max {}ms)",
                        metrics.error_rate(),
                        thresholds.max_error_rate,
                        metrics.p99_latency_ms,
                        thresholds.max_p99_latency_ms
                    );
                    let target = DeploymentState::RollbackRequired {
                        reason: reason.clone(),
                    };
                    record.state.validate_transition(&target)?;
                    record.state = target;
                    record.updated_at = now;
                    return Err(DeploymentError::HealthGateFailed { reason });
                }

                let target = DeploymentState::Verifying {
                    health_gate: "Canary health metrics within thresholds".into(),
                };
                record.state.validate_transition(&target)?;
                record.state = target;
                record.updated_at = now;
                Ok(true)
            }
            _ => Ok(true),
        }
    }

    async fn complete_deployment(&self, id: &DeploymentId) -> Result<(), DeploymentError> {
        let now = OffsetDateTime::now_utc();
        let mut lock = self
            .deployments
            .write()
            .map_err(|e| DeploymentError::Storage(e.to_string()))?;
        let record = lock
            .get_mut(id)
            .ok_or_else(|| DeploymentError::NotFound(*id.as_uuid()))?;

        let target = DeploymentState::Succeeded { finished_at: now };
        record.state.validate_transition(&target)?;
        record.state = target;
        record.traffic_percentage = 100;
        record.updated_at = now;
        Ok(())
    }

    async fn rollback(&self, id: &DeploymentId, reason: String) -> Result<(), DeploymentError> {
        let now = OffsetDateTime::now_utc();
        let mut lock = self
            .deployments
            .write()
            .map_err(|e| DeploymentError::Storage(e.to_string()))?;
        let record = lock
            .get_mut(id)
            .ok_or_else(|| DeploymentError::NotFound(*id.as_uuid()))?;

        let previous_gen = record.previous_generation.ok_or_else(|| {
            DeploymentError::RollbackUnavailable(
                *id.as_uuid(),
                "No previous generation recorded to rollback to".into(),
            )
        })?;

        // If not already in RollbackRequired, transition to RollbackRequired first
        if !matches!(record.state, DeploymentState::RollbackRequired { .. }) {
            let rollback_req = DeploymentState::RollbackRequired {
                reason: reason.clone(),
            };
            record.state.validate_transition(&rollback_req)?;
            record.state = rollback_req;
        }

        let target = DeploymentState::RolledBack {
            previous_generation: previous_gen,
            at: now,
        };
        record.state.validate_transition(&target)?;
        record.state = target;
        record.traffic_percentage = 0;
        record.updated_at = now;
        Ok(())
    }
}
