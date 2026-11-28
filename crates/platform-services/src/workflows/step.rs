//! Workflow step definition and execution.

use kernel::error::AppError;
use std::future::Future;
use std::pin::Pin;

pub type StepFuture = Pin<Box<dyn Future<Output = Result<serde_json::Value, AppError>> + Send>>;
pub type StepFn = Box<dyn Fn(serde_json::Value) -> StepFuture + Send + Sync>;

pub struct WorkflowStep {
    pub name: String,
    pub action: StepFn,
    pub compensation: Option<super::compensation::CompensationFn>,
}

impl WorkflowStep {
    pub fn new<A>(name: impl Into<String>, action: A) -> Self
    where
        A: Fn(serde_json::Value) -> StepFuture + Send + Sync + 'static,
    {
        Self {
            name: name.into(),
            action: Box::new(action),
            compensation: None,
        }
    }

    pub fn with_compensation<C>(mut self, comp: C) -> Self
    where
        C: Fn() -> super::compensation::CompensationFuture + Send + Sync + 'static,
    {
        self.compensation = Some(Box::new(comp));
        self
    }
}
