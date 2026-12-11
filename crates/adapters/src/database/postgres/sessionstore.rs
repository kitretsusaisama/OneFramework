//! Durable HTTP sessions on PostgreSQL (S7 C6/B-03): http_sessions table.
//! Implements the kelson-session `SessionStore` port so browser sessions
//! survive restarts and scale across instances.

use eghil_foundation::{AppError, PrincipalId, TenantId};
use eghil_session::{Session, SessionId, SessionPolicy, SessionStore};
use sqlx::postgres::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use super::bridge::block_on;

pub struct PgSessionStore {
    pool: PgPool,
}

impl PgSessionStore {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn pg(e: impl std::fmt::Display) -> AppError {
    AppError::persistence(format!("http_sessions: {e}"))
}

fn row_to_session(row: sqlx::postgres::PgRow) -> Result<Session, AppError> {
    use sqlx::Row;
    let raw_id: String = row.try_get("id").map_err(pg)?;
    let id = SessionId::parse(&raw_id)?;
    let principal: Uuid = row.try_get("principal_id").map_err(pg)?;
    let tenant: Option<Uuid> = row.try_get("tenant_id").map_err(pg)?;
    let data: serde_json::Value = row.try_get("data").map_err(pg)?;
    Ok(Session {
        id,
        principal: PrincipalId::from_uuid(principal),
        tenant: tenant.map(TenantId::from_uuid),
        data: serde_json::from_value(data).map_err(pg)?,
        created_at: row.try_get("created_at").map_err(pg)?,
        last_seen: row.try_get("last_seen").map_err(pg)?,
    })
}

impl SessionStore for PgSessionStore {
    fn load(&self, id: &SessionId) -> Result<Option<Session>, AppError> {
        let id = id.as_str().to_string();
        let pool = self.pool.clone();
        block_on(async move {
            let row: Option<sqlx::postgres::PgRow> =
                sqlx::query("SELECT * FROM http_sessions WHERE id = $1")
                    .bind(&id)
                    .fetch_optional(&pool)
                    .await
                    .map_err(pg)?;
            row.map(row_to_session).transpose()
        })
    }

    fn create(&self, session: &Session) -> Result<(), AppError> {
        let data = serde_json::to_value(&session.data).map_err(pg)?;
        let session = session.clone();
        let pool = self.pool.clone();
        block_on(async move {
            sqlx::query(
                "INSERT INTO http_sessions (id, principal_id, tenant_id, data, created_at, last_seen)
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(session.id.as_str())
            .bind(*session.principal.as_uuid())
            .bind(session.tenant.map(|t| *t.as_uuid()))
            .bind(data)
            .bind(session.created_at)
            .bind(session.last_seen)
            .execute(&pool)
            .await
            .map_err(pg)?;
            Ok(())
        })
    }

    fn save(&self, session: &Session) -> Result<(), AppError> {
        let data = serde_json::to_value(&session.data).map_err(pg)?;
        let session = session.clone();
        let pool = self.pool.clone();
        block_on(async move {
            let mut tx = pool.begin().await.map_err(pg)?;
            let identity: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
                "SELECT principal_id, tenant_id FROM http_sessions WHERE id = $1 FOR UPDATE",
            )
            .bind(session.id.as_str())
            .fetch_optional(&mut *tx)
            .await
            .map_err(pg)?;
            let Some((principal, tenant)) = identity else {
                return Err(AppError::validation("session no longer exists"));
            };
            if principal != *session.principal.as_uuid()
                || tenant != session.tenant.map(|value| *value.as_uuid())
            {
                return Err(AppError::validation(
                    "session identity binding is immutable",
                ));
            }
            sqlx::query(
                "UPDATE http_sessions SET data = $2, last_seen = GREATEST(last_seen, $3) WHERE id = $1",
            )
            .bind(session.id.as_str())
            .bind(data)
            .bind(session.last_seen)
            .execute(&mut *tx)
            .await
            .map_err(pg)?;
            tx.commit().await.map_err(pg)?;
            Ok(())
        })
    }

    fn delete(&self, id: &SessionId) -> Result<(), AppError> {
        let id = id.as_str().to_string();
        let pool = self.pool.clone();
        block_on(async move {
            sqlx::query("DELETE FROM http_sessions WHERE id = $1")
                .bind(&id)
                .execute(&pool)
                .await
                .map_err(pg)?;
            Ok(())
        })
    }

    fn touch(
        &self,
        id: &SessionId,
        now: OffsetDateTime,
        policy: &SessionPolicy,
    ) -> Result<Option<Session>, AppError> {
        let id = id.as_str().to_string();
        let pool = self.pool.clone();
        let policy = *policy;
        block_on(async move {
            let mut tx = pool.begin().await.map_err(pg)?;
            let row: Option<sqlx::postgres::PgRow> =
                sqlx::query("SELECT * FROM http_sessions WHERE id = $1 FOR UPDATE")
                    .bind(&id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(pg)?;
            let Some(row) = row else {
                tx.commit().await.map_err(pg)?;
                return Ok(None);
            };
            let mut session = row_to_session(row)?;
            if session.expired(now, &policy) {
                sqlx::query("DELETE FROM http_sessions WHERE id = $1")
                    .bind(&id)
                    .execute(&mut *tx)
                    .await
                    .map_err(pg)?;
                tx.commit().await.map_err(pg)?;
                return Ok(None);
            }
            if now > session.last_seen {
                session.last_seen = now;
            }
            sqlx::query(
                "UPDATE http_sessions SET last_seen = GREATEST(last_seen, $2) WHERE id = $1",
            )
            .bind(&id)
            .bind(session.last_seen)
            .execute(&mut *tx)
            .await
            .map_err(pg)?;
            tx.commit().await.map_err(pg)?;
            Ok(Some(session))
        })
    }

    fn rotate(
        &self,
        id: &SessionId,
        new_id: SessionId,
        now: OffsetDateTime,
        policy: &SessionPolicy,
    ) -> Result<Option<Session>, AppError> {
        let id = id.as_str().to_string();
        let pool = self.pool.clone();
        let policy = *policy;
        block_on(async move {
            let mut tx = pool.begin().await.map_err(pg)?;
            let row: Option<sqlx::postgres::PgRow> =
                sqlx::query("SELECT * FROM http_sessions WHERE id = $1 FOR UPDATE")
                    .bind(&id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(pg)?;
            let Some(row) = row else {
                tx.commit().await.map_err(pg)?;
                return Ok(None);
            };
            let mut session = row_to_session(row)?;
            if session.expired(now, &policy) {
                sqlx::query("DELETE FROM http_sessions WHERE id = $1")
                    .bind(&id)
                    .execute(&mut *tx)
                    .await
                    .map_err(pg)?;
                tx.commit().await.map_err(pg)?;
                return Ok(None);
            }
            session.id = new_id;
            if now > session.last_seen {
                session.last_seen = now;
            }
            let data = serde_json::to_value(&session.data).map_err(pg)?;
            sqlx::query(
                "INSERT INTO http_sessions (id, principal_id, tenant_id, data, created_at, last_seen)
                 VALUES ($1, $2, $3, $4, $5, $6)",
            )
            .bind(session.id.as_str())
            .bind(*session.principal.as_uuid())
            .bind(session.tenant.map(|t| *t.as_uuid()))
            .bind(data)
            .bind(session.created_at)
            .bind(session.last_seen)
            .execute(&mut *tx)
            .await
            .map_err(pg)?;
            sqlx::query("DELETE FROM http_sessions WHERE id = $1")
                .bind(&id)
                .execute(&mut *tx)
                .await
                .map_err(pg)?;
            tx.commit().await.map_err(pg)?;
            Ok(Some(session))
        })
    }

    fn put_data(
        &self,
        id: &SessionId,
        key: String,
        value: serde_json::Value,
        now: OffsetDateTime,
        policy: &SessionPolicy,
    ) -> Result<(), AppError> {
        let id = id.as_str().to_string();
        let pool = self.pool.clone();
        let policy = *policy;
        block_on(async move {
            let mut tx = pool.begin().await.map_err(pg)?;
            let row: Option<sqlx::postgres::PgRow> =
                sqlx::query("SELECT * FROM http_sessions WHERE id = $1 FOR UPDATE")
                    .bind(&id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(pg)?;
            let Some(row) = row else {
                return Err(AppError::validation("put on unknown session"));
            };
            let mut session = row_to_session(row)?;
            if session.expired(now, &policy) {
                sqlx::query("DELETE FROM http_sessions WHERE id = $1")
                    .bind(&id)
                    .execute(&mut *tx)
                    .await
                    .map_err(pg)?;
                tx.commit().await.map_err(pg)?;
                return Err(AppError::validation("put on expired session"));
            }
            session.data.insert(key, value);
            let data = serde_json::to_value(&session.data).map_err(pg)?;
            sqlx::query("UPDATE http_sessions SET data = $2 WHERE id = $1")
                .bind(&id)
                .bind(data)
                .execute(&mut *tx)
                .await
                .map_err(pg)?;
            tx.commit().await.map_err(pg)?;
            Ok(())
        })
    }

    fn take_data(
        &self,
        id: &SessionId,
        key: &str,
        now: OffsetDateTime,
        policy: &SessionPolicy,
    ) -> Result<Option<serde_json::Value>, AppError> {
        let id = id.as_str().to_string();
        let key = key.to_string();
        let pool = self.pool.clone();
        let policy = *policy;
        block_on(async move {
            let mut tx = pool.begin().await.map_err(pg)?;
            let row: Option<sqlx::postgres::PgRow> =
                sqlx::query("SELECT * FROM http_sessions WHERE id = $1 FOR UPDATE")
                    .bind(&id)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(pg)?;
            let Some(row) = row else { return Ok(None) };
            let mut session = row_to_session(row)?;
            if session.expired(now, &policy) {
                sqlx::query("DELETE FROM http_sessions WHERE id = $1")
                    .bind(&id)
                    .execute(&mut *tx)
                    .await
                    .map_err(pg)?;
                tx.commit().await.map_err(pg)?;
                return Ok(None);
            }
            let value = session.data.remove(&key);
            if value.is_some() {
                let data = serde_json::to_value(&session.data).map_err(pg)?;
                sqlx::query("UPDATE http_sessions SET data = $2 WHERE id = $1")
                    .bind(&id)
                    .bind(data)
                    .execute(&mut *tx)
                    .await
                    .map_err(pg)?;
            }
            tx.commit().await.map_err(pg)?;
            Ok(value)
        })
    }

    fn count(&self) -> Result<usize, AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let row: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM http_sessions")
                .fetch_one(&pool)
                .await
                .map_err(pg)?;
            usize::try_from(row.0.max(0))
                .map_err(|_| AppError::internal("session count does not fit usize"))
        })
    }

    fn delete_principal_sessions(&self, principal: PrincipalId) -> Result<usize, AppError> {
        let pool = self.pool.clone();
        block_on(async move {
            let deleted = sqlx::query("DELETE FROM http_sessions WHERE principal_id = $1")
                .bind(*principal.as_uuid())
                .execute(&pool)
                .await
                .map_err(pg)?;
            Ok(deleted.rows_affected() as usize)
        })
    }

    fn sweep(&self, now: OffsetDateTime, policy: &SessionPolicy) -> Result<usize, AppError> {
        let mut clauses: Vec<String> = Vec::new();
        let mut binds: Vec<OffsetDateTime> = Vec::new();
        if policy.idle_secs > 0 {
            let secs = i64::try_from(policy.idle_secs).unwrap_or(i64::MAX);
            binds.push(now - time::Duration::seconds(secs));
            clauses.push(format!("last_seen < ${}", binds.len()));
        }
        if policy.absolute_secs > 0 {
            let secs = i64::try_from(policy.absolute_secs).unwrap_or(i64::MAX);
            binds.push(now - time::Duration::seconds(secs));
            clauses.push(format!("created_at < ${}", binds.len()));
        }
        if clauses.is_empty() {
            return Ok(0);
        }
        let sql = format!("DELETE FROM http_sessions WHERE ({})", clauses.join(" OR "));
        let pool = self.pool.clone();
        block_on(async move {
            let mut query = sqlx::query(&sql);
            for bind in binds {
                query = query.bind(bind);
            }
            let done = query.execute(&pool).await.map_err(pg)?;
            Ok(done.rows_affected() as usize)
        })
    }
}
