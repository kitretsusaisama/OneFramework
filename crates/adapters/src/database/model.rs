//! ActiveRecord Model Trait and Parameterized Query Builder for Multi-Tenant Relational Databases.

use std::fmt;

/// Target SQL dialect for query rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DialectId {
    /// PostgreSQL ($1, $2, ...)
    #[default]
    Postgres,
    /// MySQL (?, ?, ...)
    MySql,
}

impl DialectId {
    pub fn placeholder(&self, index: usize) -> String {
        match self {
            Self::Postgres => format!("${index}"),
            Self::MySql => "?".to_string(),
        }
    }
}

/// Strongly typed SQL parameter preventing SQL injection via prepared statement bindings.
#[derive(Debug, Clone, PartialEq)]
pub enum SqlParam {
    String(String),
    Int(i64),
    Bool(bool),
    Uuid(uuid::Uuid),
    Float(f64),
    Bytes(Vec<u8>),
    Null,
}

impl Eq for SqlParam {}

impl fmt::Display for SqlParam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String(s) => write!(f, "'{s}'"),
            Self::Int(i) => write!(f, "{i}"),
            Self::Bool(b) => write!(f, "{b}"),
            Self::Uuid(u) => write!(f, "'{u}'"),
            Self::Float(fl) => write!(f, "{fl}"),
            Self::Bytes(b) => write!(f, "x'{}'", hex_str(b)),
            Self::Null => write!(f, "NULL"),
        }
    }
}

fn hex_str(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

impl From<&str> for SqlParam {
    fn from(s: &str) -> Self {
        Self::String(s.to_string())
    }
}

impl From<String> for SqlParam {
    fn from(s: String) -> Self {
        Self::String(s)
    }
}

impl From<i64> for SqlParam {
    fn from(i: i64) -> Self {
        Self::Int(i)
    }
}

impl From<i32> for SqlParam {
    fn from(i: i32) -> Self {
        Self::Int(i as i64)
    }
}

impl From<bool> for SqlParam {
    fn from(b: bool) -> Self {
        Self::Bool(b)
    }
}

impl From<uuid::Uuid> for SqlParam {
    fn from(u: uuid::Uuid) -> Self {
        Self::Uuid(u)
    }
}

impl From<f64> for SqlParam {
    fn from(fl: f64) -> Self {
        Self::Float(fl)
    }
}

impl From<Vec<u8>> for SqlParam {
    fn from(b: Vec<u8>) -> Self {
        Self::Bytes(b)
    }
}

impl From<&[u8]> for SqlParam {
    fn from(b: &[u8]) -> Self {
        Self::Bytes(b.to_vec())
    }
}

/// Ordering direction for queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderDirection {
    Asc,
    Desc,
}

/// Join type for relational queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinType {
    Inner,
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinClause {
    pub join_type: JoinType,
    pub table: String,
    pub on_left: String,
    pub on_right: String,
}

/// Model trait binding entities to database tables.
pub trait Model: Sized {
    type PrimaryKey: fmt::Display + Clone;
    const TABLE_NAME: &'static str;

    fn primary_key(&self) -> Self::PrimaryKey;
}

/// A parameterized, injection-safe SQL query representation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParameterizedQuery {
    pub sql: String,
    pub params: Vec<SqlParam>,
}

/// Enterprise parameterized ActiveRecord query builder.
#[derive(Debug, Clone)]
pub struct ParameterizedQueryBuilder {
    dialect: DialectId,
    table: String,
    columns: Vec<String>,
    joins: Vec<JoinClause>,
    where_conditions: Vec<(String, SqlParam)>,
    tenant_id: Option<String>,
    group_by: Vec<String>,
    order_by: Option<(String, OrderDirection)>,
    limit: Option<usize>,
    offset: Option<usize>,
}

impl ParameterizedQueryBuilder {
    pub fn from_table(table: impl Into<String>) -> Self {
        Self {
            dialect: DialectId::Postgres,
            table: table.into(),
            columns: vec!["*".to_string()],
            joins: Vec::new(),
            where_conditions: Vec::new(),
            tenant_id: None,
            group_by: Vec::new(),
            order_by: None,
            limit: None,
            offset: None,
        }
    }

    pub fn for_model<M: Model>() -> Self {
        Self::from_table(M::TABLE_NAME)
    }

    pub fn with_dialect(mut self, dialect: DialectId) -> Self {
        self.dialect = dialect;
        self
    }

    pub fn select(mut self, cols: &[&str]) -> Self {
        self.columns = cols.iter().map(|s| s.to_string()).collect();
        self
    }

    pub fn join(
        mut self,
        table: impl Into<String>,
        on_left: impl Into<String>,
        on_right: impl Into<String>,
    ) -> Self {
        self.joins.push(JoinClause {
            join_type: JoinType::Inner,
            table: table.into(),
            on_left: on_left.into(),
            on_right: on_right.into(),
        });
        self
    }

    pub fn left_join(
        mut self,
        table: impl Into<String>,
        on_left: impl Into<String>,
        on_right: impl Into<String>,
    ) -> Self {
        self.joins.push(JoinClause {
            join_type: JoinType::Left,
            table: table.into(),
            on_left: on_left.into(),
            on_right: on_right.into(),
        });
        self
    }

    pub fn where_tenant(mut self, tenant_id: impl Into<String>) -> Self {
        self.tenant_id = Some(tenant_id.into());
        self
    }

    pub fn where_eq(mut self, column: impl Into<String>, value: impl Into<SqlParam>) -> Self {
        self.where_conditions.push((column.into(), value.into()));
        self
    }

    pub fn group_by(mut self, cols: &[&str]) -> Self {
        self.group_by = cols.iter().map(|s| s.to_string()).collect();
        self
    }

    pub fn order_by(mut self, column: impl Into<String>, direction: OrderDirection) -> Self {
        self.order_by = Some((column.into(), direction));
        self
    }

    pub fn limit(mut self, limit: usize) -> Self {
        self.limit = Some(limit);
        self
    }

    pub fn offset(mut self, offset: usize) -> Self {
        self.offset = Some(offset);
        self
    }

    /// Compiles into parameterized SQL with dialect-specific placeholders and bound values.
    pub fn build_select(&self) -> ParameterizedQuery {
        let cols = self.columns.join(", ");
        let mut sql = format!("SELECT {} FROM {}", cols, self.table);
        let mut params = Vec::new();
        let mut clauses = Vec::new();

        for j in &self.joins {
            let j_type = match j.join_type {
                JoinType::Inner => "INNER JOIN",
                JoinType::Left => "LEFT JOIN",
                JoinType::Right => "RIGHT JOIN",
            };
            sql.push_str(&format!(
                " {} {} ON {} = {}",
                j_type, j.table, j.on_left, j.on_right
            ));
        }

        if let Some(ref tid) = self.tenant_id {
            params.push(SqlParam::String(tid.clone()));
            clauses.push(format!(
                "tenant_id = {}",
                self.dialect.placeholder(params.len())
            ));
        }

        for (col, val) in &self.where_conditions {
            params.push(val.clone());
            clauses.push(format!(
                "{} = {}",
                col,
                self.dialect.placeholder(params.len())
            ));
        }

        if !clauses.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&clauses.join(" AND "));
        }

        if !self.group_by.is_empty() {
            sql.push_str(&format!(" GROUP BY {}", self.group_by.join(", ")));
        }

        if let Some((ref col, dir)) = self.order_by {
            let dir_str = match dir {
                OrderDirection::Asc => "ASC",
                OrderDirection::Desc => "DESC",
            };
            sql.push_str(&format!(" ORDER BY {} {}", col, dir_str));
        }

        if let Some(lim) = self.limit {
            sql.push_str(&format!(" LIMIT {}", lim));
        }

        if let Some(off) = self.offset {
            sql.push_str(&format!(" OFFSET {}", off));
        }

        ParameterizedQuery { sql, params }
    }

    /// Compiles an INSERT query for the given columns and values.
    pub fn build_insert(&self, columns: &[&str], values: &[SqlParam]) -> ParameterizedQuery {
        let mut params = Vec::new();
        let mut place_holders = Vec::new();

        if let Some(ref tid) = self.tenant_id {
            params.push(SqlParam::String(tid.clone()));
            place_holders.push(self.dialect.placeholder(params.len()));
        }

        for val in values {
            params.push(val.clone());
            place_holders.push(self.dialect.placeholder(params.len()));
        }

        let mut cols = Vec::new();
        if self.tenant_id.is_some() {
            cols.push("tenant_id".to_string());
        }
        for c in columns {
            cols.push(c.to_string());
        }

        let sql = format!(
            "INSERT INTO {} ({}) VALUES ({})",
            self.table,
            cols.join(", "),
            place_holders.join(", ")
        );

        ParameterizedQuery { sql, params }
    }

    /// Compiles a DELETE query respecting where conditions and tenant isolation.
    pub fn build_delete(&self) -> ParameterizedQuery {
        let mut sql = format!("DELETE FROM {}", self.table);
        let mut params = Vec::new();
        let mut clauses = Vec::new();

        if let Some(ref tid) = self.tenant_id {
            params.push(SqlParam::String(tid.clone()));
            clauses.push(format!(
                "tenant_id = {}",
                self.dialect.placeholder(params.len())
            ));
        }

        for (col, val) in &self.where_conditions {
            params.push(val.clone());
            clauses.push(format!(
                "{} = {}",
                col,
                self.dialect.placeholder(params.len())
            ));
        }

        if !clauses.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&clauses.join(" AND "));
        }

        ParameterizedQuery { sql, params }
    }
}
