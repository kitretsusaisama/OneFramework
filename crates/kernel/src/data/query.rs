//! Domain types for query filters, values, and operators (P17.1, P17.5).

use serde::{Deserialize, Serialize};

/// Canonical scalar data values supported across KELSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DataValue {
    Null,
    Bool(bool),
    Int64(i64),
    Float64(f64),
    String(String),
    Bytes(Vec<u8>),
    Json(String),
}

/// Logical comparison operators for query filters and pushdown predicates.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FilterOp {
    Eq,
    Neq,
    Gt,
    Lt,
    Gte,
    Lte,
    In,
    Like,
}

/// A filter condition applied to a query.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DataFilter {
    pub field: String,
    pub op: FilterOp,
    pub value: DataValue,
}

impl DataFilter {
    pub fn new(field: impl Into<String>, op: FilterOp, value: DataValue) -> Self {
        Self {
            field: field.into(),
            op,
            value,
        }
    }
}
