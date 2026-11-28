//! Multi-step saga workflow definition.

use super::step::WorkflowStep;
use kernel::error::AppError;

pub struct WorkflowDefinition {
    pub name: String,
    pub steps: Vec<WorkflowStep>,
}

impl WorkflowDefinition {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            steps: Vec::new(),
        }
    }

    pub fn add_step(&mut self, step: WorkflowStep) {
        self.steps.push(step);
    }

    pub async fn execute(
        &self,
        mut input: serde_json::Value,
    ) -> Result<serde_json::Value, AppError> {
        let mut executed_compensations = Vec::new();

        for step in &self.steps {
            match (step.action)(input.clone()).await {
                Ok(output) => {
                    if let Some(comp) = &step.compensation {
                        executed_compensations.push(comp);
                    }
                    input = output;
                }
                Err(err) => {
                    for comp in executed_compensations.into_iter().rev() {
                        let _ = comp().await;
                    }
                    return Err(err);
                }
            }
        }

        Ok(input)
    }
}
