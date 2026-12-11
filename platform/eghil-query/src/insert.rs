//! Typed INSERT builder (S8): single or multi-row INSERT with optional
//! `ON CONFLICT` upsert policy and `RETURNING`. Same safety posture as
//! [`crate::select`]: identifiers validated via [`Ident`], values travel only
//! as `$N` binds. Builds SQL without executing — execution belongs to the
//! data class.

use eghil_foundation::{AppError, TenantId};

use crate::select::{Ident, Value};
use crate::CompiledWrite;

/// `ON CONFLICT` policy for upserts. An explicit conflict target is required
/// for `DoUpdate`; `DoNothing` also accepts an empty target, which renders
/// Postgres' target-less `ON CONFLICT DO NOTHING` (ignores ANY unique
/// violation — the `insert_or_ignore` primitive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictPolicy {
    /// `ON CONFLICT (target) DO NOTHING` — losing rows are skipped. With an
    /// empty target: target-less `ON CONFLICT DO NOTHING` (any violation).
    DoNothing,
    /// `ON CONFLICT (target) DO UPDATE SET col = EXCLUDED.col` for every
    /// inserted column that is not part of the conflict target.
    DoUpdate,
}

/// Builder for parameterized INSERT statements.
///
/// Column set is declared once via [`Insert::columns`]; every row supplied
/// via [`Insert::row`] must align with it.
#[derive(Debug, Clone)]
pub struct Insert {
    table: Ident,
    columns: Vec<Ident>,
    rows: Vec<Vec<Value>>,
    conflict_target: Vec<Ident>,
    conflict: Option<ConflictPolicy>,
    conflict_update_exclude: Vec<Ident>,
    returning: Vec<Ident>,
    tenant_check: Option<(Ident, TenantId)>,
}

impl Insert {
    pub fn into_table(table: Ident) -> Self {
        Self {
            table,
            columns: Vec::new(),
            rows: Vec::new(),
            conflict_target: Vec::new(),
            conflict: None,
            conflict_update_exclude: Vec::new(),
            returning: Vec::new(),
            tenant_check: None,
        }
    }

    /// Declare the column list (once). Replaces any previous declaration.
    pub fn columns(mut self, columns: Vec<Ident>) -> Self {
        self.columns = columns;
        self
    }

    /// Append one row of values, aligned with [`Insert::columns`].
    pub fn row(mut self, values: Vec<Value>) -> Self {
        self.rows.push(values);
        self
    }

    /// Set the `ON CONFLICT` policy. Non-empty target columns must be a
    /// subset of the inserted columns (checked at build time); an empty
    /// target is allowed for [`ConflictPolicy::DoNothing`] only.
    pub fn on_conflict(mut self, target: Vec<Ident>, policy: ConflictPolicy) -> Self {
        self.conflict_target = target;
        self.conflict = Some(policy);
        self
    }

    /// Extra columns excluded from the `DO UPDATE SET` list (in addition to
    /// the conflict target itself). Identity columns such as a primary key
    /// must never be overwritten by a merge: the surviving row keeps its id.
    pub fn exclude_from_conflict_update(mut self, columns: Vec<Ident>) -> Self {
        self.conflict_update_exclude = columns;
        self
    }

    /// `RETURNING` clause. Empty = no row data back.
    pub fn returning(mut self, columns: Vec<Ident>) -> Self {
        self.returning = columns;
        self
    }

    /// Tenant write guard: the build FAILS unless every row binds the
    /// expected tenant uuid into `column`. This is a compile-time-style check
    /// (no SQL shape change) that keeps tenant-scoped writes honest.
    pub fn tenant_scope(mut self, column: Ident, tenant: TenantId) -> Self {
        self.tenant_check = Some((column, tenant));
        self
    }

    pub fn build(&self, dialect: &dyn crate::dialect::Dialect) -> Result<CompiledWrite, AppError> {
        if self.columns.is_empty() {
            return Err(AppError::validation("INSERT needs at least one column"));
        }
        if self.rows.is_empty() {
            return Err(AppError::validation("INSERT needs at least one row"));
        }
        let width = self.columns.len();
        for (idx, row) in self.rows.iter().enumerate() {
            if row.len() != width {
                return Err(AppError::validation(format!(
                    "INSERT row {idx} has {} values for {width} columns",
                    row.len()
                )));
            }
        }
        if let Some((col, tenant)) = &self.tenant_check {
            let pos = self.columns.iter().position(|c| c == col).ok_or_else(|| {
                AppError::validation(format!(
                    "tenant_scope column {} is not an inserted column",
                    col.as_str()
                ))
            })?;
            let expected = Value::Uuid(*tenant.as_uuid());
            for (idx, row) in self.rows.iter().enumerate() {
                if row[pos] != expected {
                    return Err(AppError::validation(format!(
                        "INSERT row {idx} does not bind the tenant into {}",
                        col.as_str()
                    )));
                }
            }
        }

        let mut params: Vec<Value> = Vec::new();
        let mut sql = format!(
            "INSERT INTO {} ({})",
            self.table.as_str(),
            self.columns
                .iter()
                .map(|c| c.as_str().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
        sql.push_str(" VALUES ");
        let row_sqls: Vec<String> = self
            .rows
            .iter()
            .map(|row| {
                let marks: Vec<String> = row
                    .iter()
                    .map(|v| {
                        params.push(v.clone());
                        dialect.render_bind(params.len(), v)
                    })
                    .collect();
                format!("({})", marks.join(", "))
            })
            .collect();
        sql.push_str(&row_sqls.join(", "));

        if let Some(policy) = self.conflict {
            // The columns the DO UPDATE assigns: every inserted column that
            // is neither part of the conflict target nor explicitly
            // excluded from the update.
            let set_columns: Vec<Ident> = self
                .columns
                .iter()
                .filter(|c| {
                    !self.conflict_target.iter().any(|t| t == *c)
                        && !self.conflict_update_exclude.iter().any(|x| x == *c)
                })
                .cloned()
                .collect();

            if self.conflict_target.is_empty() {
                // Target-less DO NOTHING ignores ANY unique-constraint
                // violation (Postgres-legal; backs ModelStore::insert_or_ignore).
                // DO UPDATE still needs an explicit target to upsert on.
                if policy == ConflictPolicy::DoUpdate {
                    return Err(AppError::validation(
                        "ON CONFLICT DO UPDATE needs at least one target column",
                    ));
                }
            } else {
                for t in &self.conflict_target {
                    if !self.columns.iter().any(|c| c == t) {
                        return Err(AppError::validation(format!(
                            "conflict target {} is not an inserted column",
                            t.as_str()
                        )));
                    }
                }
                if policy == ConflictPolicy::DoUpdate && set_columns.is_empty() {
                    return Err(AppError::validation(
                        "ON CONFLICT DO UPDATE needs at least one non-target column",
                    ));
                }
            }

            // The dialect owns the conflict form. PostgreSQL can honor the
            // explicit target. MySQL cannot: ON DUPLICATE KEY UPDATE fires
            // for any unique-key collision, so its generic builder refuses
            // DoUpdate and the adapter uses its locked target-aware path.
            let rendered = dialect.render_upsert(policy, &self.conflict_target, &set_columns);
            if let Some(reason) = rendered.unsupported {
                return Err(AppError::validation(reason));
            }
            if let Some(alias) = rendered.alias {
                sql.push_str(&alias);
            }
            if let Some(clause) = rendered.clause {
                sql.push(' ');
                sql.push_str(&clause);
            }
        }

        if !self.returning.is_empty() {
            // MySQL has no RETURNING: the adapter reads the row back by key.
            // Silently dropping the clause would make the caller believe it
            // got the rows back — refuse instead.
            if !dialect.supports_returning() {
                return Err(AppError::validation(format!(
                    "the {} dialect cannot RETURNING: read the row back by key instead",
                    dialect.id()
                )));
            }
            sql.push_str(" RETURNING ");
            sql.push_str(
                &self
                    .returning
                    .iter()
                    .map(|c| c.as_str().to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }

        Ok(CompiledWrite {
            sql,
            params,
            dialect: dialect.id(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(raw: &str) -> Ident {
        Ident::new(raw).unwrap()
    }

    #[test]
    fn simple_insert() {
        let q = Insert::into_table(id("appointments"))
            .columns(vec![id("id"), id("patient")])
            .row(vec![
                Value::Uuid(uuid::Uuid::now_v7()),
                Value::Text("Jane".into()),
            ])
            .build(&crate::dialect::POSTGRES)
            .unwrap();
        assert_eq!(
            q.sql,
            "INSERT INTO appointments (id, patient) VALUES ($1, $2)"
        );
        assert_eq!(q.params.len(), 2);
    }

    #[test]
    fn multi_row_insert_numbers_params_across_rows() {
        let q = Insert::into_table(id("tags"))
            .columns(vec![id("name")])
            .row(vec![Value::Text("a".into())])
            .row(vec![Value::Text("b".into())])
            .build(&crate::dialect::POSTGRES)
            .unwrap();
        assert_eq!(q.sql, "INSERT INTO tags (name) VALUES ($1), ($2)");
        assert_eq!(q.params[1], Value::Text("b".into()));
    }

    #[test]
    fn upsert_do_update_excludes_target_columns() {
        let q = Insert::into_table(id("http_sessions"))
            .columns(vec![id("id"), id("data"), id("last_seen")])
            .row(vec![
                Value::Text("s1".into()),
                Value::Text("{}".into()),
                Value::Text("t".into()),
            ])
            .on_conflict(vec![id("id")], ConflictPolicy::DoUpdate)
            .returning(vec![id("id")])
            .build(&crate::dialect::POSTGRES)
            .unwrap();
        assert_eq!(
            q.sql,
            "INSERT INTO http_sessions (id, data, last_seen) VALUES ($1, $2, $3) ON CONFLICT (id) DO UPDATE SET data = EXCLUDED.data, last_seen = EXCLUDED.last_seen RETURNING id"
        );
    }

    #[test]
    fn upsert_do_update_excludes_identity_column() {
        let q = Insert::into_table(id("probes"))
            .columns(vec![id("id"), id("tenant_id"), id("name"), id("value")])
            .row(vec![
                Value::Uuid(uuid::Uuid::now_v7()),
                Value::Uuid(uuid::Uuid::now_v7()),
                Value::Text("gauge".into()),
                Value::Text("v".into()),
            ])
            .on_conflict(vec![id("tenant_id"), id("name")], ConflictPolicy::DoUpdate)
            .exclude_from_conflict_update(vec![id("id")])
            .build(&crate::dialect::POSTGRES)
            .unwrap();
        assert!(
            q.sql
                .ends_with("ON CONFLICT (tenant_id, name) DO UPDATE SET value = EXCLUDED.value"),
            "id stays untouched on merge: {}",
            q.sql
        );
    }

    #[test]
    fn mysql_upsert_do_update_fails_closed_when_target_cannot_be_honored() {
        let error = Insert::into_table(id("users"))
            .columns(vec![id("id"), id("email"), id("name")])
            .row(vec![
                Value::Uuid(uuid::Uuid::now_v7()),
                Value::Text("a@example.test".into()),
                Value::Text("A".into()),
            ])
            .on_conflict(vec![id("email")], ConflictPolicy::DoUpdate)
            .build(&crate::dialect::MYSQL)
            .expect_err("MySQL must not claim explicit conflict-target semantics");
        assert!(error
            .public_message
            .contains("explicit upsert conflict target"));
    }

    #[test]
    fn upsert_do_nothing() {
        let q = Insert::into_table(id("idempotency_keys"))
            .columns(vec![id("key"), id("response")])
            .row(vec![Value::Text("k".into()), Value::Null])
            .on_conflict(vec![id("key")], ConflictPolicy::DoNothing)
            .build(&crate::dialect::POSTGRES)
            .unwrap();
        assert!(q.sql.ends_with("ON CONFLICT (key) DO NOTHING"));
    }

    #[test]
    fn targetless_do_nothing_ok_do_update_still_needs_target() {
        // Empty target + DoNothing renders Postgres' target-less form
        // (ignores any unique violation — the insert_or_ignore primitive).
        let q = Insert::into_table(id("t"))
            .columns(vec![id("a")])
            .row(vec![Value::Null])
            .on_conflict(vec![], ConflictPolicy::DoNothing)
            .build(&crate::dialect::POSTGRES)
            .unwrap();
        assert!(q.sql.ends_with(" ON CONFLICT DO NOTHING"), "{}", q.sql);

        // Empty target + DoUpdate stays a build error.
        let err = Insert::into_table(id("t"))
            .columns(vec![id("a")])
            .row(vec![Value::Null])
            .on_conflict(vec![], ConflictPolicy::DoUpdate)
            .build(&crate::dialect::POSTGRES)
            .unwrap_err();
        assert!(err.public_message.contains("target column"));
    }

    #[test]
    fn build_errors() {
        assert!(Insert::into_table(id("t"))
            .build(&crate::dialect::POSTGRES)
            .is_err());
        assert!(Insert::into_table(id("t"))
            .columns(vec![id("a")])
            .build(&crate::dialect::POSTGRES)
            .is_err());
        assert!(Insert::into_table(id("t"))
            .columns(vec![id("a")])
            .row(vec![Value::Null, Value::Null])
            .build(&crate::dialect::POSTGRES)
            .is_err());
        // conflict target not among columns
        assert!(Insert::into_table(id("t"))
            .columns(vec![id("a")])
            .row(vec![Value::Null])
            .on_conflict(vec![id("zz")], ConflictPolicy::DoNothing)
            .build(&crate::dialect::POSTGRES)
            .is_err());
        // DO UPDATE with only target columns
        assert!(Insert::into_table(id("t"))
            .columns(vec![id("a")])
            .row(vec![Value::Null])
            .on_conflict(vec![id("a")], ConflictPolicy::DoUpdate)
            .build(&crate::dialect::POSTGRES)
            .is_err());
    }

    #[test]
    fn tenant_scope_guard() {
        let tenant = TenantId::new();
        let ok = Insert::into_table(id("records"))
            .columns(vec![id("tenant_id"), id("x")])
            .row(vec![Value::Uuid(*tenant.as_uuid()), Value::Int(1)])
            .tenant_scope(id("tenant_id"), tenant)
            .build(&crate::dialect::POSTGRES)
            .unwrap();
        assert_eq!(ok.params.len(), 2);

        // Wrong tenant bound -> build refuses.
        let bad = Insert::into_table(id("records"))
            .columns(vec![id("tenant_id"), id("x")])
            .row(vec![Value::Uuid(uuid::Uuid::now_v7()), Value::Int(1)])
            .tenant_scope(id("tenant_id"), tenant)
            .build(&crate::dialect::POSTGRES);
        assert!(bad.is_err());

        // tenant column missing from the insert -> build refuses.
        assert!(Insert::into_table(id("records"))
            .columns(vec![id("x")])
            .row(vec![Value::Int(1)])
            .tenant_scope(id("tenant_id"), tenant)
            .build(&crate::dialect::POSTGRES)
            .is_err());
    }
}
