//! Process-local workflow reference engine (P14.3).
//!
//! IMPORTANT: despite the historical `Durable*` API names, this implementation
//! stores state only in a process-local `RwLock<HashMap<...>>`. It does not
//! survive process restart and is not a distributed execution authority. KF06
//! will introduce a durable repository/lease contract and SQL adapters. This
//! in-memory engine is retained as a deterministic reference/test implementation.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::state_machine::WorkflowState;

pub type DurableStepFuture =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, String>> + Send>>;
pub type DurableStepFn = Arc<dyn Fn(serde_json::Value) -> DurableStepFuture + Send + Sync>;

pub type DurableCompensationFuture = Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;
pub type DurableCompensationFn = Arc<dyn Fn() -> DurableCompensationFuture + Send + Sync>;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum WorkflowError {
    #[error("Workflow instance '{0}' not found")]
    InstanceNotFound(Uuid),

    #[error("Illegal state transition from {from:?} to {to:?} for instance '{instance_id}'")]
    IllegalTransition {
        instance_id: Uuid,
        from: WorkflowState,
        to: WorkflowState,
    },

    #[error("Step '{step_name}' failed at index {step_index}: {reason}")]
    StepExecutionFailed {
        step_index: usize,
        step_name: String,
        reason: String,
    },

    #[error("Saga compensation failed for step '{step_name}': {reason}")]
    CompensationFailed { step_name: String, reason: String },

    #[error("Workflow '{0}' requires human approval before proceeding")]
    ApprovalRequired(Uuid),

    #[error("Invalid workflow definition: {reason}")]
    InvalidDefinition { reason: String },

    #[error("Workflow instance '{instance_id}' belongs to '{instance_name}', not definition '{definition_name}'")]
    DefinitionNameMismatch {
        instance_id: Uuid,
        instance_name: String,
        definition_name: String,
    },

    #[error("Workflow instance '{0}' is already executing in this process")]
    AlreadyExecuting(Uuid),

    #[error("Workflow instance '{instance_id}' is not runnable from state {state:?}")]
    NotRunnable {
        instance_id: Uuid,
        state: WorkflowState,
    },

    #[error("Workflow instance '{0}' is not ready to resume")]
    NotReady(Uuid),

    #[error("Workflow instance '{0}' requires operator reconciliation before execution")]
    RecoveryRequired(Uuid),
}

/// Durable checkpoint recorded when a step finishes successfully.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowCheckpoint {
    pub instance_id: Uuid,
    pub step_index: usize,
    pub step_name: String,
    pub output: serde_json::Value,
    pub completed_at_epoch_ms: u64,
}

/// Workflow instance snapshot.
///
/// The historical name is retained for API compatibility. The current engine
/// stores this snapshot in memory only; persistence is a KF06 repository concern.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DurableWorkflowInstance {
    pub id: Uuid,
    pub workflow_name: String,
    pub state: WorkflowState,
    pub input: serde_json::Value,
    pub current_output: serde_json::Value,
    pub checkpoints: Vec<WorkflowCheckpoint>,
    pub waiting_until_epoch_ms: Option<u64>,
    pub approved_by: Option<String>,
    pub error_message: Option<String>,
    pub created_at_epoch_ms: u64,
    pub updated_at_epoch_ms: u64,
    /// Ephemeral process-local execution claim. It is deliberately not serialized;
    /// a durable implementation must replace it with a persisted fenced lease.
    #[serde(skip)]
    execution_token: Option<Uuid>,
}

/// Definition of a single step in a durable workflow.
#[derive(Clone)]
pub struct DurableWorkflowStep {
    pub name: String,
    pub action: DurableStepFn,
    pub compensation: Option<DurableCompensationFn>,
}

impl DurableWorkflowStep {
    pub fn new<A>(name: impl Into<String>, action: A) -> Self
    where
        A: Fn(serde_json::Value) -> DurableStepFuture + Send + Sync + 'static,
    {
        Self {
            name: name.into(),
            action: Arc::new(action),
            compensation: None,
        }
    }

    pub fn with_compensation<C>(mut self, comp: C) -> Self
    where
        C: Fn() -> DurableCompensationFuture + Send + Sync + 'static,
    {
        self.compensation = Some(Arc::new(comp));
        self
    }
}

/// Durable workflow definition.
#[derive(Clone)]
pub struct DurableWorkflowDefinition {
    pub name: String,
    pub steps: Vec<DurableWorkflowStep>,
}

impl DurableWorkflowDefinition {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            steps: Vec::new(),
        }
    }

    pub fn add_step(&mut self, step: DurableWorkflowStep) {
        self.steps.push(step);
    }

    /// Validate the stable, inspectable portion of the definition before an
    /// instance may execute. Function bodies cannot be fingerprinted here;
    /// KF06 definition registration will add an immutable caller-supplied version.
    pub fn validate(&self) -> Result<(), WorkflowError> {
        if self.name.trim().is_empty() || self.name.len() > 128 {
            return Err(WorkflowError::InvalidDefinition {
                reason: "workflow name must contain 1..=128 UTF-8 bytes".to_string(),
            });
        }
        if self.steps.is_empty() || self.steps.len() > 1024 {
            return Err(WorkflowError::InvalidDefinition {
                reason: "workflow must contain 1..=1024 steps".to_string(),
            });
        }

        let mut names = HashSet::with_capacity(self.steps.len());
        for (index, step) in self.steps.iter().enumerate() {
            if step.name.trim().is_empty() || step.name.len() > 128 {
                return Err(WorkflowError::InvalidDefinition {
                    reason: format!("step {index} name must contain 1..=128 UTF-8 bytes"),
                });
            }
            if !names.insert(step.name.as_str()) {
                return Err(WorkflowError::InvalidDefinition {
                    reason: format!("duplicate step name '{}'", step.name),
                });
            }
        }
        Ok(())
    }
}

/// Process-local reference workflow engine.
///
/// This type is thread-safe within one process but is NOT durable or cluster-safe.
/// KF06 will move execution authority and checkpoints behind a durable store port.
#[derive(Default)]
pub struct DurableWorkflowEngine {
    instances: RwLock<HashMap<Uuid, DurableWorkflowInstance>>,
}

impl DurableWorkflowEngine {
    pub fn new() -> Self {
        Self::default()
    }

    fn validate_checkpoints(
        definition: &DurableWorkflowDefinition,
        instance: &DurableWorkflowInstance,
    ) -> Result<(), WorkflowError> {
        for (expected_index, checkpoint) in instance.checkpoints.iter().enumerate() {
            if checkpoint.step_index != expected_index {
                return Err(WorkflowError::InvalidDefinition {
                    reason: format!(
                        "checkpoint sequence is not contiguous: expected index {expected_index}, found {}",
                        checkpoint.step_index
                    ),
                });
            }
            let Some(step) = definition.steps.get(checkpoint.step_index) else {
                return Err(WorkflowError::InvalidDefinition {
                    reason: format!(
                        "checkpoint index {} is outside the supplied definition",
                        checkpoint.step_index
                    ),
                });
            };
            if step.name != checkpoint.step_name {
                return Err(WorkflowError::InvalidDefinition {
                    reason: format!(
                        "checkpoint at index {} belongs to step '{}', but supplied definition has '{}'",
                        checkpoint.step_index, checkpoint.step_name, step.name
                    ),
                });
            }
        }
        if let Some(last_checkpoint) = instance.checkpoints.last() {
            if last_checkpoint.output != instance.current_output {
                return Err(WorkflowError::InvalidDefinition {
                    reason: "workflow current_output does not match the latest checkpoint"
                        .to_string(),
                });
            }
        }
        Ok(())
    }

    /// Atomically claims a process-local execution slot and validates lifecycle
    /// state. This prevents duplicate concurrent runners in one process only;
    /// it is not a substitute for a durable cross-process lease.
    fn begin_execution(
        &self,
        instance_id: Uuid,
        definition: &DurableWorkflowDefinition,
        now_epoch_ms: u64,
    ) -> Result<WorkflowExecutionGuard<'_>, WorkflowError> {
        let token = Uuid::new_v4();
        let mut instances = self.instances.write().unwrap();
        let instance = instances
            .get_mut(&instance_id)
            .ok_or(WorkflowError::InstanceNotFound(instance_id))?;

        if instance.workflow_name != definition.name {
            return Err(WorkflowError::DefinitionNameMismatch {
                instance_id,
                instance_name: instance.workflow_name.clone(),
                definition_name: definition.name.clone(),
            });
        }
        if instance.execution_token.is_some() {
            return Err(WorkflowError::AlreadyExecuting(instance_id));
        }

        match instance.state {
            WorkflowState::Created => {
                for target in [
                    WorkflowState::Validating,
                    WorkflowState::Authorized,
                    WorkflowState::Scheduled,
                    WorkflowState::Running,
                ] {
                    if !instance.state.can_transition_to(target) {
                        return Err(WorkflowError::IllegalTransition {
                            instance_id,
                            from: instance.state,
                            to: target,
                        });
                    }
                    instance.state = target;
                }
            }
            WorkflowState::Suspended => {
                if !instance.state.can_transition_to(WorkflowState::Resuming) {
                    return Err(WorkflowError::IllegalTransition {
                        instance_id,
                        from: instance.state,
                        to: WorkflowState::Resuming,
                    });
                }
                instance.state = WorkflowState::Resuming;
                if !instance.state.can_transition_to(WorkflowState::Running) {
                    return Err(WorkflowError::IllegalTransition {
                        instance_id,
                        from: instance.state,
                        to: WorkflowState::Running,
                    });
                }
                instance.state = WorkflowState::Running;
            }
            WorkflowState::Waiting => {
                if instance
                    .waiting_until_epoch_ms
                    .map(|deadline| now_epoch_ms < deadline)
                    .unwrap_or(true)
                {
                    return Err(WorkflowError::NotReady(instance_id));
                }
                if !instance.state.can_transition_to(WorkflowState::Resuming) {
                    return Err(WorkflowError::IllegalTransition {
                        instance_id,
                        from: instance.state,
                        to: WorkflowState::Resuming,
                    });
                }
                instance.state = WorkflowState::Resuming;
                if !instance.state.can_transition_to(WorkflowState::Running) {
                    return Err(WorkflowError::IllegalTransition {
                        instance_id,
                        from: instance.state,
                        to: WorkflowState::Running,
                    });
                }
                instance.state = WorkflowState::Running;
            }
            WorkflowState::WaitingForApproval => {
                return Err(WorkflowError::ApprovalRequired(instance_id));
            }
            WorkflowState::Running if instance.approved_by.is_some() => {
                // Approval moves an instance to Running. This is the only
                // externally-entered Running state accepted by the reference engine.
            }
            WorkflowState::Running => {
                instance.state = WorkflowState::Quarantined;
                instance.error_message.get_or_insert_with(|| {
                    "workflow was found Running without a local execution claim; reconcile before retry".to_string()
                });
                return Err(WorkflowError::RecoveryRequired(instance_id));
            }
            WorkflowState::Compensating | WorkflowState::Resuming => {
                return Err(WorkflowError::RecoveryRequired(instance_id));
            }
            state if state.is_terminal() => {
                return Err(WorkflowError::NotRunnable { instance_id, state });
            }
            state => {
                return Err(WorkflowError::NotRunnable { instance_id, state });
            }
        }

        instance.execution_token = Some(token);
        instance.updated_at_epoch_ms = now_epoch_ms;
        Ok(WorkflowExecutionGuard {
            engine: self,
            instance_id,
            token,
        })
    }

    /// Initializes a new workflow instance in `Created` state.
    pub fn create_instance(
        &self,
        workflow_name: impl Into<String>,
        input: serde_json::Value,
        now_epoch_ms: u64,
    ) -> Uuid {
        let id = Uuid::now_v7();
        let instance = DurableWorkflowInstance {
            id,
            workflow_name: workflow_name.into(),
            state: WorkflowState::Created,
            input: input.clone(),
            current_output: input,
            checkpoints: Vec::new(),
            waiting_until_epoch_ms: None,
            approved_by: None,
            error_message: None,
            created_at_epoch_ms: now_epoch_ms,
            updated_at_epoch_ms: now_epoch_ms,
            execution_token: None,
        };

        let mut instances = self.instances.write().unwrap();
        instances.insert(id, instance);
        id
    }

    /// Transition instance state, enforcing legal state machine transitions.
    pub fn transition_state(
        &self,
        instance_id: Uuid,
        target: WorkflowState,
        now_epoch_ms: u64,
    ) -> Result<(), WorkflowError> {
        let mut instances = self.instances.write().unwrap();
        let instance = instances
            .get_mut(&instance_id)
            .ok_or(WorkflowError::InstanceNotFound(instance_id))?;

        if instance.execution_token.is_some() {
            return Err(WorkflowError::AlreadyExecuting(instance_id));
        }
        if !instance.state.can_transition_to(target) {
            return Err(WorkflowError::IllegalTransition {
                instance_id,
                from: instance.state,
                to: target,
            });
        }

        instance.state = target;
        instance.updated_at_epoch_ms = now_epoch_ms;
        Ok(())
    }

    /// Records human approval for an instance in `WaitingForApproval`.
    pub fn approve_instance(
        &self,
        instance_id: Uuid,
        approver: impl Into<String>,
        now_epoch_ms: u64,
    ) -> Result<(), WorkflowError> {
        let mut instances = self.instances.write().unwrap();
        let instance = instances
            .get_mut(&instance_id)
            .ok_or(WorkflowError::InstanceNotFound(instance_id))?;

        if instance.execution_token.is_some() {
            return Err(WorkflowError::AlreadyExecuting(instance_id));
        }
        if instance.state != WorkflowState::WaitingForApproval {
            return Err(WorkflowError::IllegalTransition {
                instance_id,
                from: instance.state,
                to: WorkflowState::Running,
            });
        }

        let approver = approver.into();
        if approver.trim().is_empty() || approver.len() > 256 {
            return Err(WorkflowError::InvalidDefinition {
                reason: "approver identity must contain 1..=256 UTF-8 bytes".to_string(),
            });
        }
        if !instance.state.can_transition_to(WorkflowState::Running) {
            return Err(WorkflowError::IllegalTransition {
                instance_id,
                from: instance.state,
                to: WorkflowState::Running,
            });
        }
        instance.approved_by = Some(approver);
        instance.state = WorkflowState::Running;
        instance.updated_at_epoch_ms = now_epoch_ms;
        Ok(())
    }

    /// Fetches an instance snapshot.
    pub fn get_instance(&self, instance_id: Uuid) -> Option<DurableWorkflowInstance> {
        let instances = self.instances.read().unwrap();
        instances.get(&instance_id).cloned()
    }

    /// Executes the process-local reference workflow.
    /// Completed checkpoints are reused when the instance is explicitly resumable.
    /// This does not provide process-restart durability or exactly-once side effects.
    pub async fn run_or_resume(
        &self,
        instance_id: Uuid,
        definition: &DurableWorkflowDefinition,
        now_epoch_ms: u64,
    ) -> Result<serde_json::Value, WorkflowError> {
        definition.validate()?;
        let preflight = self
            .get_instance(instance_id)
            .ok_or(WorkflowError::InstanceNotFound(instance_id))?;
        Self::validate_checkpoints(definition, &preflight)?;

        // The guard rejects duplicate same-process runners. If this future is
        // cancelled or panics while work/compensation is in flight, Drop moves
        // the instance to Quarantined so an ambiguous side effect is not replayed.
        let _execution_guard = self.begin_execution(instance_id, definition, now_epoch_ms)?;

        let instance = self
            .get_instance(instance_id)
            .ok_or(WorkflowError::InstanceNotFound(instance_id))?;
        let mut current_val = instance.current_output.clone();
        let completed_checkpoints = instance.checkpoints.clone();

        // 2. Iterate through steps
        for (idx, step) in definition.steps.iter().enumerate() {
            // Check if step was already checkpointed
            if let Some(cp) = completed_checkpoints.iter().find(|c| c.step_index == idx) {
                // Step already finished before crash: reuse output and skip execution!
                current_val = cp.output.clone();
                continue;
            }

            // Execute step
            match (step.action)(current_val.clone()).await {
                Ok(next_val) => {
                    current_val = next_val.clone();
                    // Save a process-local checkpoint. A durable implementation
                    // must commit this with the step ledger in the workflow store.
                    let mut instances = self.instances.write().unwrap();
                    let inst = instances.get_mut(&instance_id).unwrap();
                    inst.current_output = current_val.clone();
                    inst.checkpoints.push(WorkflowCheckpoint {
                        instance_id,
                        step_index: idx,
                        step_name: step.name.clone(),
                        output: current_val.clone(),
                        completed_at_epoch_ms: now_epoch_ms,
                    });
                    inst.updated_at_epoch_ms = now_epoch_ms;
                }
                Err(err_msg) => {
                    // Step failure: initiate Saga compensation
                    {
                        let mut instances = self.instances.write().unwrap();
                        let inst = instances.get_mut(&instance_id).unwrap();
                        if !inst.state.can_transition_to(WorkflowState::Compensating) {
                            return Err(WorkflowError::IllegalTransition {
                                instance_id,
                                from: inst.state,
                                to: WorkflowState::Compensating,
                            });
                        }
                        inst.state = WorkflowState::Compensating;
                        inst.error_message = Some(err_msg.clone());
                    }

                    // Run compensations in reverse order for all completed steps
                    let mut compensation_failed = false;
                    for comp_idx in (0..idx).rev() {
                        if let Some(comp_fn) = &definition.steps[comp_idx].compensation {
                            if let Err(comp_err) = comp_fn().await {
                                compensation_failed = true;
                                tracing::error!(
                                    "Compensation failed for step '{}': {comp_err}",
                                    definition.steps[comp_idx].name
                                );
                            }
                        }
                    }

                    // Transition to Failed or Quarantined
                    {
                        let mut instances = self.instances.write().unwrap();
                        let inst = instances.get_mut(&instance_id).unwrap();
                        let target = if compensation_failed {
                            WorkflowState::Quarantined
                        } else {
                            WorkflowState::Failed
                        };
                        if !inst.state.can_transition_to(target) {
                            return Err(WorkflowError::IllegalTransition {
                                instance_id,
                                from: inst.state,
                                to: target,
                            });
                        }
                        inst.state = target;
                        inst.updated_at_epoch_ms = now_epoch_ms;
                    }

                    return Err(WorkflowError::StepExecutionFailed {
                        step_index: idx,
                        step_name: step.name.clone(),
                        reason: err_msg,
                    });
                }
            }
        }

        // 3. Mark Completed
        {
            let mut instances = self.instances.write().unwrap();
            let inst = instances.get_mut(&instance_id).unwrap();
            if !inst.state.can_transition_to(WorkflowState::Completed) {
                return Err(WorkflowError::IllegalTransition {
                    instance_id,
                    from: inst.state,
                    to: WorkflowState::Completed,
                });
            }
            inst.state = WorkflowState::Completed;
            inst.updated_at_epoch_ms = now_epoch_ms;
        }

        Ok(current_val)
    }
}

/// Exact process-local execution claim guard. Cancellation/panic is treated as
/// ambiguous completion and quarantined; a durable lease/fence will replace
/// this mechanism in a later KF06 increment.
struct WorkflowExecutionGuard<'a> {
    engine: &'a DurableWorkflowEngine,
    instance_id: Uuid,
    token: Uuid,
}

impl Drop for WorkflowExecutionGuard<'_> {
    fn drop(&mut self) {
        let Ok(mut instances) = self.engine.instances.write() else {
            return;
        };
        let Some(instance) = instances.get_mut(&self.instance_id) else {
            return;
        };
        if instance.execution_token != Some(self.token) {
            return;
        }

        if matches!(
            instance.state,
            WorkflowState::Running | WorkflowState::Compensating
        ) {
            instance.state = WorkflowState::Quarantined;
            instance.error_message.get_or_insert_with(|| {
                "workflow execution was interrupted with an ambiguous in-flight side effect; operator reconciliation required".to_string()
            });
        }
        instance.execution_token = None;
    }
}
