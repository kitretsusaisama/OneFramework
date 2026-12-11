//! An `ExecutionUnit` a guest can own.
//!
//! The engine's own `MemoryUnit` is deliberately private — it is part of the
//! commit path a guest does not have. What a guest needs is the recording
//! half of the trait: handlers call `record_mutation` / `record_audit` /
//! `queue_outbox` as they work, and something has to hold what they said.

use eghil_context::ExecutionContext;
use eghil_execution::{AuditOutcome, AuditRecord, ExecutionUnit, MutationRecord, OutboxMessage};
use eghil_foundation::{AppError, PrincipalId, TenantId};
use eghil_models::{ReadAudit, ReadRecord};

/// Buffers what a handler records for the duration of one call.
///
/// Nothing here commits. A guest has no delta store and no transaction, so
/// the buffered records are the module's *declaration* of what it did, which
/// the host is free to reconcile against the writes it already accepted
/// through `model_write`. Keeping the distinction sharp matters: a unit that
/// pretended to commit would be a guest lying about durability.
#[derive(Default)]
pub struct GuestUnit {
    tenant_id: Option<TenantId>,
    mutations: Vec<MutationRecord>,
    audits: Vec<AuditRecord>,
    outbox: Vec<OutboxMessage>,
}

impl GuestUnit {
    /// A unit carrying the tenant of the execution it serves.
    pub fn for_context(ctx: &ExecutionContext) -> Self {
        Self {
            tenant_id: ctx.tenant.as_ref().map(|tenant| tenant.id),
            ..Self::default()
        }
    }

    /// Mutations the handler recorded, in order.
    pub fn mutations(&self) -> &[MutationRecord] {
        &self.mutations
    }

    /// Audit records the handler recorded, in order.
    pub fn audits(&self) -> &[AuditRecord] {
        &self.audits
    }

    /// Outbox messages the handler queued, in order.
    pub fn outbox(&self) -> &[OutboxMessage] {
        &self.outbox
    }
}

impl ExecutionUnit for GuestUnit {
    fn tenant_id(&self) -> Option<TenantId> {
        self.tenant_id
    }

    fn record_mutation(&mut self, mutation: MutationRecord) {
        self.mutations.push(mutation);
    }

    fn record_audit(&mut self, audit: AuditRecord) {
        self.audits.push(audit);
    }

    fn queue_outbox(&mut self, message: OutboxMessage) {
        self.outbox.push(message);
    }

    fn mutation_count(&self) -> usize {
        self.mutations.len()
    }
}

/// [`ReadAudit`] sink over an execution unit (MNC-021): a PHI read becomes an
/// audit record on the unit the host commits, so the row lands in the
/// hash-chained trail inside the read's own transaction. Same adapter on both
/// planes — natively it wraps the backend's unit; in a guest it wraps
/// [`GuestUnit`], whose audits [`crate::dispatch`] replays to the host, which
/// decodes them onto the engine unit. A refused write fails the read (the
/// backend commit fails, or the host refuses the replay), never a silent
/// unaudited answer.
pub struct UnitReadAudit<'a> {
    unit: &'a mut dyn ExecutionUnit,
    authority: String,
}

impl<'a> UnitReadAudit<'a> {
    /// Bind the sink to the unit and the reading principal (the authority
    /// the chain row names).
    pub fn new(unit: &'a mut dyn ExecutionUnit, principal: PrincipalId) -> Self {
        Self {
            unit,
            authority: principal.to_string(),
        }
    }
}

impl ReadAudit for UnitReadAudit<'_> {
    fn record_read(&mut self, record: &ReadRecord) -> Result<(), AppError> {
        self.unit.record_audit(AuditRecord {
            action: "read".into(),
            resource: record.resource.clone(),
            authority: self.authority.clone(),
            outcome: AuditOutcome::Success,
            detail: serde_json::json!({ "model": record.model, "rows": record.rows }),
        });
        Ok(())
    }
}
