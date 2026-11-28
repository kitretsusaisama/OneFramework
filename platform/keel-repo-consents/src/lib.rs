//! # kelson-consents
//! MNC-022: the consent ledger — where a live grant lives, and the
//! [`ConsentPort`] the notification hub consults before every
//! principal-addressed routing-channel dispatch.
//!
//! Shape (mirrors `database/migrations/*_consents.sql` exactly): one row per
//! (tenant, principal, subject, kind). `subject` is the notification type key
//! the hub gates on; `kind` is the processing channel. A revocation stamps
//! `revoked_at` and keeps the row — grant history is evidence — and a
//! re-grant re-stamps `granted_at` on the same row, so grants are idempotent
//! by construction against the unique key.
//!
//! The ledger never audits: the GRANT and the REVOKE are state transitions a
//! handler records on its execution unit (mutation + `consent.grant` /
//! `consent.revoke` audit), exactly like every other write in the platform —
//! D-74, audits ride the engine transaction. Reads here are plain reads:
//! consent rows carry no PHI (a principal id, a notification type key and a
//! channel name), so the MNC-021 read-audit lane does not apply to them.

use std::sync::Arc;

use keel_foundation::{AppError, PrincipalId, TenantId};
use keel_models::{
    FieldDef, FieldFilter, FieldType, ModelDef, ModelRuntime, ModelStore, Record,
};
use keel_notifications::{ConsentKind, ConsentPort, ConsentRequest};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

/// The persisted model: mirrors the `consents` migration exactly.
///
/// `granted_at` is supplied by this ledger (not a database default): the
/// runtime copies only declared, supplied fields, so the row must carry the
/// instant the grant became live — the audit of that instant is the state
/// transition's own evidence.
pub fn consent_model() -> ModelDef {
    ModelDef::new("Consent", "consents")
        .tenant_scoped()
        .field(FieldDef::new("id", FieldType::Uuid).required())
        .field(FieldDef::new("tenant_id", FieldType::Uuid).required())
        .field(FieldDef::new("principal_id", FieldType::Uuid).required())
        .field(FieldDef::new("subject", FieldType::Text).required())
        .field(FieldDef::new("kind", FieldType::Text).required())
        .field(FieldDef::new("granted_at", FieldType::Timestamp).required())
        .field(FieldDef::new("revoked_at", FieldType::Timestamp))
}

/// One consent row, typed. `revoked_at: None` is a LIVE grant; a stamped row
/// is history (the grant it records no longer gates anything).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConsentGrant {
    pub id: Uuid,
    pub tenant_id: TenantId,
    pub principal_id: PrincipalId,
    /// The notification type key this grant covers.
    pub subject: String,
    pub kind: ConsentKind,
    /// RFC 3339 as stored. `None` only if a row was written outside this
    /// ledger without the column (a corruption the unique key cannot cause).
    pub granted_at: Option<String>,
    pub revoked_at: Option<String>,
}

impl ConsentGrant {
    /// Is this row a live grant?
    pub fn is_live(&self) -> bool {
        self.revoked_at.is_none()
    }
}

/// One grant/revoke application: the row before and after the write, and
/// whether the store actually changed. `changed == false` is the idempotent
/// re-grant (a live row asked to be live again) — the caller still records
/// its command, but there is no new state transition to audit as one.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConsentChange {
    pub before: Option<ConsentGrant>,
    pub after: ConsentGrant,
    pub changed: bool,
}

impl ConsentChange {
    /// The `detail` value for an `AuditRecord` covering this change.
    pub fn detail(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_else(|_| serde_json::json!({}))
    }
}

fn now_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

fn parse_uuid(record: &Record, name: &str) -> Result<Uuid, AppError> {
    record
        .get(name)
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| AppError::internal(format!("consent record missing {name}")))
}

fn from_record(record: &Record) -> Result<ConsentGrant, AppError> {
    let kind_raw = record
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let kind = ConsentKind::parse(kind_raw).ok_or_else(|| {
        AppError::internal(format!(
            "consent row carries unknown kind {kind_raw:?} (expected email/sms/push)"
        ))
    })?;
    Ok(ConsentGrant {
        id: parse_uuid(record, "id")?,
        tenant_id: TenantId::from_uuid(parse_uuid(record, "tenant_id")?),
        principal_id: PrincipalId::from_uuid(parse_uuid(record, "principal_id")?),
        subject: record
            .get("subject")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        kind,
        granted_at: record
            .get("granted_at")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        revoked_at: record
            .get("revoked_at")
            .and_then(|v| v.as_str())
            .map(str::to_string),
    })
}

/// The consent ledger over the framework [`ModelStore`] port
/// (`InMemoryModelStore` in degraded boot and tests, the pg/mysql store in
/// production — the same semantic CRUD contract).
#[derive(Clone)]
pub struct ConsentLedger {
    backend: Arc<dyn ModelStore>,
    runtime: ModelRuntime,
}

impl ConsentLedger {
    /// A ledger over an existing model store (the boot path: the platform's
    /// registered store, so RLS/tenant binding apply as usual).
    pub fn new(backend: Arc<dyn ModelStore>) -> Self {
        Self {
            runtime: ModelRuntime::new(consent_model()),
            backend,
        }
    }

    /// An in-memory ledger, for degraded boot and for tests.
    pub fn in_memory() -> Self {
        Self::new(Arc::new(keel_models::InMemoryModelStore::new()))
    }

    fn typed(&self, record: &Record) -> Result<ConsentGrant, AppError> {
        from_record(&self.runtime.decode_row(record)?)
    }

    /// The unique-key row for this (tenant, principal, subject, kind), live
    /// or revoked.
    fn row(
        &self,
        tenant: TenantId,
        principal: PrincipalId,
        subject: &str,
        kind: ConsentKind,
    ) -> Result<Option<ConsentGrant>, AppError> {
        let record = self.runtime.first(
            &*self.backend,
            Some(tenant),
            &[
                FieldFilter::eq("principal_id", principal.to_string()),
                FieldFilter::eq("subject", subject),
                FieldFilter::eq("kind", kind.as_str()),
            ],
        )?;
        record.as_ref().map(|r| self.typed(r)).transpose()
    }

    /// The live grant a dispatch gated on `request` would find, if any.
    ///
    /// A platform-scoped request (`tenant_id: None`) finds nothing: consent
    /// is granted per tenant, and no tenant's grant satisfies a dispatch
    /// that names none — fail closed rather than borrow a tenant's yes.
    pub fn live_grant(&self, request: &ConsentRequest) -> Result<Option<ConsentGrant>, AppError> {
        let Some(tenant) = request.tenant_id else {
            return Ok(None);
        };
        Ok(self
            .row(tenant, request.principal_id, &request.subject, request.kind)?
            .filter(ConsentGrant::is_live))
    }

    /// Grant (or re-grant) consent: the live row reports `changed = false`
    /// (idempotent — `granted_at` is not rewritten); a revoked row is
    /// re-granted in place (fresh `granted_at`, `revoked_at` cleared); no row
    /// inserts one. The row is kept on revocation precisely so this is an
    /// update, not a resurrected delete.
    ///
    /// The write itself is the caller's to audit (mutation + audit record on
    /// the execution unit); the ledger only applies it.
    pub fn grant(
        &self,
        tenant: TenantId,
        principal: PrincipalId,
        subject: &str,
        kind: ConsentKind,
    ) -> Result<ConsentChange, AppError> {
        let subject = subject.trim();
        if subject.is_empty() {
            return Err(AppError::validation(
                "consent: a subject (the notification type key) is required",
            ));
        }
        let Some(existing) = self.row(tenant, principal, subject, kind)? else {
            let mut input = Record::new();
            input.insert("principal_id".into(), json!(principal.to_string()));
            input.insert("subject".into(), json!(subject));
            input.insert("kind".into(), json!(kind.as_str()));
            input.insert("granted_at".into(), json!(now_rfc3339()));
            input.insert("revoked_at".into(), serde_json::Value::Null);
            let stored = self
                .runtime
                .insert(&*self.backend, &input, Some(tenant))?;
            let after = self.typed(&stored)?;
            return Ok(ConsentChange {
                before: None,
                after,
                changed: true,
            });
        };
        if existing.is_live() {
            return Ok(ConsentChange {
                before: Some(existing.clone()),
                after: existing,
                changed: false,
            });
        }
        let mut changes = Record::new();
        changes.insert("granted_at".into(), json!(now_rfc3339()));
        changes.insert("revoked_at".into(), serde_json::Value::Null);
        let stored = self
            .runtime
            .update(&*self.backend, existing.id, Some(tenant), &changes)?;
        Ok(ConsentChange {
            before: Some(existing),
            after: self.typed(&stored)?,
            changed: true,
        })
    }

    /// Revoke a LIVE grant: stamps `revoked_at` on the row and keeps it.
    /// Nothing live to revoke is `NOT_FOUND` — a revocation names the grant
    /// it ended, and an already-revoked row is history, not a second
    /// transition to pretend happened.
    pub fn revoke(
        &self,
        tenant: TenantId,
        principal: PrincipalId,
        subject: &str,
        kind: ConsentKind,
    ) -> Result<ConsentChange, AppError> {
        let subject = subject.trim();
        let existing = self
            .row(tenant, principal, subject, kind)?
            .filter(ConsentGrant::is_live)
            .ok_or_else(|| AppError::not_found("live consent grant"))?;
        let mut changes = Record::new();
        changes.insert("revoked_at".into(), json!(now_rfc3339()));
        let stored = self
            .runtime
            .update(&*self.backend, existing.id, Some(tenant), &changes)?;
        Ok(ConsentChange {
            before: Some(existing),
            after: self.typed(&stored)?,
            changed: true,
        })
    }
}

impl ConsentPort for ConsentLedger {
    fn has_live_grant(&self, request: &ConsentRequest) -> Result<bool, AppError> {
        Ok(self.live_grant(request)?.is_some())
    }
}
