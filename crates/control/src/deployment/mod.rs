//! Fleet deployment orchestration, canary health evaluation, and rollback governance (P10.3).

pub mod approval;
pub mod error;
pub mod executor;
pub mod infrastructure;
pub mod plan;
pub mod state;

pub use approval::DeploymentApproval;
pub use error::DeploymentError;
pub use executor::{DeploymentExecutor, DeploymentRecord, InMemoryDeploymentExecutor};
pub use infrastructure::{InfrastructureError, InfrastructureSpec, TargetPlatform};
pub use plan::{DeploymentId, DeploymentPlan, DeploymentStrategy};
pub use state::DeploymentState;
