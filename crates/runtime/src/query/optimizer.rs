//! Query Plan Optimizer and Pre-Join Authorization Gating (P17.6).

use crate::query::plan::{LogicalPlan, QueryContext};
use kernel::data::DataError;

pub struct QueryOptimizer;

impl QueryOptimizer {
    /// Optimize a logical plan by pushing down predicates, projections, and enforcing pre-join auth.
    pub fn optimize(plan: LogicalPlan, ctx: &QueryContext) -> Result<LogicalPlan, DataError> {
        // Enforce pre-join authorization gating first
        Self::enforce_pre_join_authorization(&plan, ctx)?;

        // Apply optimization rules
        let plan = Self::push_down_predicates(plan);
        let plan = Self::push_down_projections(plan);
        Ok(plan)
    }

    /// Verifies that no branch of a join or intermediate operation exposes data of an unauthorized tenant.
    pub fn enforce_pre_join_authorization(plan: &LogicalPlan, ctx: &QueryContext) -> Result<(), DataError> {
        match plan {
            LogicalPlan::Scan { tenant_id, dataset_id, .. } => {
                if let Some(scan_tenant) = tenant_id {
                    if *scan_tenant != ctx.tenant_id {
                        return Err(DataError::AuthorizationDenied(format!(
                            "Pre-join authorization failed: Dataset '{}' belongs to tenant '{}', but caller has tenant '{}'",
                            dataset_id, scan_tenant, ctx.tenant_id
                        )));
                    }
                }
                Ok(())
            }
            LogicalPlan::Filter { input, .. } | LogicalPlan::Project { input, .. } | LogicalPlan::Limit { input, .. } => {
                Self::enforce_pre_join_authorization(input, ctx)
            }
            LogicalPlan::Join { left, right, .. } => {
                Self::enforce_pre_join_authorization(left, ctx)?;
                Self::enforce_pre_join_authorization(right, ctx)
            }
        }
    }

    fn push_down_predicates(plan: LogicalPlan) -> LogicalPlan {
        match plan {
            LogicalPlan::Filter { input, condition } => {
                match *input {
                    LogicalPlan::Scan {
                        dataset_id,
                        source_id,
                        projections,
                        mut filters,
                        tenant_id,
                    } => {
                        filters.push(condition);
                        LogicalPlan::Scan {
                            dataset_id,
                            source_id,
                            projections,
                            filters,
                            tenant_id,
                        }
                    }
                    other => LogicalPlan::Filter {
                        input: Box::new(Self::push_down_predicates(other)),
                        condition,
                    },
                }
            }
            LogicalPlan::Project { input, projections } => LogicalPlan::Project {
                input: Box::new(Self::push_down_predicates(*input)),
                projections,
            },
            LogicalPlan::Join {
                left,
                right,
                left_key,
                right_key,
                join_type,
            } => LogicalPlan::Join {
                left: Box::new(Self::push_down_predicates(*left)),
                right: Box::new(Self::push_down_predicates(*right)),
                left_key,
                right_key,
                join_type,
            },
            LogicalPlan::Limit { input, limit, offset } => LogicalPlan::Limit {
                input: Box::new(Self::push_down_predicates(*input)),
                limit,
                offset,
            },
            scan @ LogicalPlan::Scan { .. } => scan,
        }
    }

    fn push_down_projections(plan: LogicalPlan) -> LogicalPlan {
        match plan {
            LogicalPlan::Project { input, projections } => {
                match *input {
                    LogicalPlan::Scan {
                        dataset_id,
                        source_id,
                        projections: _,
                        filters,
                        tenant_id,
                    } => LogicalPlan::Scan {
                        dataset_id,
                        source_id,
                        projections,
                        filters,
                        tenant_id,
                    },
                    other => LogicalPlan::Project {
                        input: Box::new(Self::push_down_projections(other)),
                        projections,
                    },
                }
            }
            LogicalPlan::Filter { input, condition } => LogicalPlan::Filter {
                input: Box::new(Self::push_down_projections(*input)),
                condition,
            },
            LogicalPlan::Join {
                left,
                right,
                left_key,
                right_key,
                join_type,
            } => LogicalPlan::Join {
                left: Box::new(Self::push_down_projections(*left)),
                right: Box::new(Self::push_down_projections(*right)),
                left_key,
                right_key,
                join_type,
            },
            LogicalPlan::Limit { input, limit, offset } => LogicalPlan::Limit {
                input: Box::new(Self::push_down_projections(*input)),
                limit,
                offset,
            },
            scan @ LogicalPlan::Scan { .. } => scan,
        }
    }
}
