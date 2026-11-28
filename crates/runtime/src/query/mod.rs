//! Federated Query Engine, Logical Plans, Optimization, and Resource Governance (P17.5, P17.6).

pub mod governance;
pub mod optimizer;
pub mod plan;

pub use governance::{QueryResourceBudget, QueryResourceTracker};
pub use optimizer::QueryOptimizer;
pub use plan::{JoinType, LogicalPlan, QueryContext, QueryValidator};
