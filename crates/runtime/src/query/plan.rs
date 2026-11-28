//! Logical Query Plan AST, Validation, and Explain Formatting (P17.5).

use kernel::data::{DataError, DataFilter, DataSourceId, DatasetId, QueryId};
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};

/// Type of relational or federated join.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum JoinType {
    Inner,
    LeftOuter,
    RightOuter,
    FullOuter,
}

/// Logical plan operators for the KELSON federated query engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LogicalPlan {
    Scan {
        dataset_id: DatasetId,
        source_id: DataSourceId,
        projections: Vec<String>,
        filters: Vec<DataFilter>,
        tenant_id: Option<TenantId>,
    },
    Filter {
        input: Box<LogicalPlan>,
        condition: DataFilter,
    },
    Project {
        input: Box<LogicalPlan>,
        projections: Vec<String>,
    },
    Join {
        left: Box<LogicalPlan>,
        right: Box<LogicalPlan>,
        left_key: String,
        right_key: String,
        join_type: JoinType,
    },
    Limit {
        input: Box<LogicalPlan>,
        limit: usize,
        offset: usize,
    },
}

impl LogicalPlan {
    /// Explain the plan in human/machine-readable format without leaking row data.
    pub fn explain(&self) -> String {
        self.explain_indent(0)
    }

    fn explain_indent(&self, indent: usize) -> String {
        let pad = "  ".repeat(indent);
        match self {
            Self::Scan {
                dataset_id,
                source_id,
                projections,
                filters,
                tenant_id,
            } => {
                let tenant_str = tenant_id
                    .map(|t| t.to_string())
                    .unwrap_or_else(|| "GLOBAL".to_string());
                format!(
                    "{}Scan: dataset={} source={} tenant={} proj={:?} filters_count={}\n",
                    pad,
                    dataset_id,
                    source_id,
                    tenant_str,
                    projections,
                    filters.len()
                )
            }
            Self::Filter { input, condition } => {
                format!(
                    "{}Filter: {} {:?}\n{}",
                    pad,
                    condition.field,
                    condition.op,
                    input.explain_indent(indent + 1)
                )
            }
            Self::Project { input, projections } => {
                format!(
                    "{}Project: cols={:?}\n{}",
                    pad,
                    projections,
                    input.explain_indent(indent + 1)
                )
            }
            Self::Join {
                left,
                right,
                left_key,
                right_key,
                join_type,
            } => {
                format!(
                    "{}Join: {:?} on {} = {}\n{}Left:\n{}{}Right:\n{}",
                    pad,
                    join_type,
                    left_key,
                    right_key,
                    pad,
                    left.explain_indent(indent + 1),
                    pad,
                    right.explain_indent(indent + 1)
                )
            }
            Self::Limit {
                input,
                limit,
                offset,
            } => {
                format!(
                    "{}Limit: count={} offset={}\n{}",
                    pad,
                    limit,
                    offset,
                    input.explain_indent(indent + 1)
                )
            }
        }
    }
}

/// Execution and authorization context for a query.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueryContext {
    pub query_id: QueryId,
    pub tenant_id: TenantId,
    pub user_role: String,
    pub timeout_ms: u64,
}

impl QueryContext {
    pub fn new(query_id: QueryId, tenant_id: TenantId, user_role: impl Into<String>) -> Self {
        Self {
            query_id,
            tenant_id,
            user_role: user_role.into(),
            timeout_ms: 30000,
        }
    }
}

/// Query validator verifying logical plan invariants.
pub struct QueryValidator;

impl QueryValidator {
    pub fn validate(plan: &LogicalPlan, ctx: &QueryContext) -> Result<(), DataError> {
        match plan {
            LogicalPlan::Scan { tenant_id, .. } => {
                if let Some(scan_tenant) = tenant_id {
                    if *scan_tenant != ctx.tenant_id {
                        return Err(DataError::AuthorizationDenied(format!(
                            "Cross-tenant scan rejected: query tenant={} attempted to scan dataset owned by tenant={}",
                            ctx.tenant_id, scan_tenant
                        )));
                    }
                }
                Ok(())
            }
            LogicalPlan::Filter { input, .. }
            | LogicalPlan::Project { input, .. }
            | LogicalPlan::Limit { input, .. } => Self::validate(input, ctx),
            LogicalPlan::Join { left, right, .. } => {
                Self::validate(left, ctx)?;
                Self::validate(right, ctx)
            }
        }
    }
}
