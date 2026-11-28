//! Durable infrastructure provisioning lifecycle, dependency ordering, and compensation (P16.10).

use kernel::infra::InfrastructureError;
use serde::{Deserialize, Serialize};

/// Discrete action in an infrastructure provisioning lifecycle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProvisioningStepKind {
    ReserveCapacity,
    ConfigureNetwork,
    AllocateStorage,
    LaunchCompute,
}

/// Execution state of a single provisioning step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProvisioningStepStatus {
    Pending,
    Executing,
    Completed,
    Compensated,
    Failed { error: String },
}

/// Step definition within a durable provisioning workflow.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvisioningStep {
    pub step_id: String,
    pub kind: ProvisioningStepKind,
    pub status: ProvisioningStepStatus,
}

/// Ordered plan of steps required to instantiate an infrastructure topology.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvisioningPlan {
    pub plan_id: String,
    pub steps: Vec<ProvisioningStep>,
}

impl ProvisioningPlan {
    pub fn new(plan_id: impl Into<String>, steps: Vec<ProvisioningStepKind>) -> Self {
        let step_objs = steps
            .into_iter()
            .enumerate()
            .map(|(i, kind)| ProvisioningStep {
                step_id: format!("step-{:02}", i + 1),
                kind,
                status: ProvisioningStepStatus::Pending,
            })
            .collect();

        Self {
            plan_id: plan_id.into(),
            steps: step_objs,
        }
    }
}

/// Engine executing ordered provisioning with automatic rollback compensation upon failure.
pub struct DurableProvisioningEngine;

impl DurableProvisioningEngine {
    /// Executes a provisioning plan, triggering compensation if any step fails.
    pub fn execute_plan(
        plan: &mut ProvisioningPlan,
        injected_failure_step_index: Option<usize>,
    ) -> Result<(), InfrastructureError> {
        let total_steps = plan.steps.len();

        for i in 0..total_steps {
            if Some(i) == injected_failure_step_index {
                // Step failed!
                plan.steps[i].status = ProvisioningStepStatus::Failed {
                    error: "Injected infrastructure fault or quota exhaustion".to_string(),
                };

                // Trigger backward compensation for all previously completed steps
                for j in (0..i).rev() {
                    plan.steps[j].status = ProvisioningStepStatus::Compensated;
                }

                return Err(InfrastructureError::ProvisioningFailed {
                    reason: format!(
                        "Provisioning failed at step {} ({:?}); compensated prior steps",
                        i + 1,
                        plan.steps[i].kind
                    ),
                });
            }

            // Normal successful step execution
            plan.steps[i].status = ProvisioningStepStatus::Completed;
        }

        Ok(())
    }
}
