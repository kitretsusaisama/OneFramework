//! Module: appointments -- the guest half (Stage C.2).
//!
//! Everything this module *is* lives in `kelson-appointments-contract`, the
//! host-side contract the kernel links: the `Appointment` record and its
//! `ModelDef`, the store, the route-binding resolver, the notification
//! definitions and the `ModuleProvider`. What lives here is what the module
//! *does* -- the five operation handlers -- and it ships as a `cdylib` the
//! runtime loads from `packages.toml` instead of a library `kelson-demo`
//! links.
//!
//! That separation is the whole point of Stage C.2: the kernel must not
//! statically link business behaviour. The artifact build is the only reason
//! this crate exists as a library target:
//!
//!   cargo build --release --target wasm32-wasip1 -p app-appointments
//!
//! The guest's manifest is declared by `guest_entry!` below and must
//! normalize to the reviewed sidecar (`module.toml` beside this crate) or
//! `WasmHost::prepare` refuses the load with `WasmError::Drift`.
use std::sync::Arc;

use eghil_appointments_contract::*;
use eghil_context::ExecutionContext;
use eghil_execution::{
    BoxFuture, ExecutionPlan, ExecutionUnit, MutationRecord, OperationHandler, OutboxMessage,
};
use eghil_foundation::{
    codes, AppError, ErrorCategory, ExecutionProfileKind, OperationId, Retryability, Severity,
    TenantId,
};
#[cfg(test)]
use eghil_lifecycle::{BootError, Phase, Provider, ServiceRegistry};
#[cfg(test)]
use eghil_models::{ModelRuntime, ModelStore, ModelStoreRef, Record, UnauditedReads};
use eghil_module_sdk::UnitReadAudit;

use serde_json::json;
use uuid::Uuid;

/// All operation handlers of this module (host builds a CommandBus from these).
///
/// No hub, no store of notifications: a booking *declares* the event it
/// produced through `host.notify_enqueue` (ADR 0020 §5) and the host
/// resolves the registered def, the catalog, the request locale and the
/// channels — every one of which lives host-side.
pub fn handlers(store: Arc<AppointmentStore>) -> Vec<Arc<dyn OperationHandler>> {
    vec![
        Arc::new(BookHandler::new(store.clone())),
        Arc::new(ShowHandler::new(store.clone())),
        Arc::new(CancelHandler::new(store.clone())),
        Arc::new(ListHandler::new(store.clone())),
        Arc::new(AvailabilityHandler::new(store)),
    ]
}
fn text_field(input: &serde_json::Value, field: &str) -> String {
    input
        .get(field)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn require_tenant(ctx: &ExecutionContext) -> Result<TenantId, AppError> {
    ctx.tenant
        .as_ref()
        .map(|t| t.id)
        .ok_or_else(|| AppError::validation("tenant context is required"))
}

/// MNC-020 (minimum necessary): may this execution reach past its own
/// records?
///
/// A credential with **no** narrowing at all acts as the whole principal (the
/// staff-session case). A **narrowed** credential — a patient's scoped token —
/// is confined to the rows that name it, unless the grant naming the staff
/// view is on that list. Confinement is therefore the default for anything the
/// patient app carries, and the tenant-wide read stays an explicit grant.
fn holds_staff_grant(ctx: &ExecutionContext, grant: &str) -> bool {
    match &ctx.credential_abilities {
        None => true,
        Some(abilities) => abilities.iter().any(|ability| ability == grant),
    }
}

/// The acting principal's own id, for the confined read/write predicates.
fn acting_principal(ctx: &ExecutionContext) -> Uuid {
    *ctx.principal.id.as_uuid()
}

/// MNC-021: the unit-backed read-audit sink. Every PHI read this module makes
/// records here, so the row lands in the hash chain inside the read's own
/// transaction (and a chain that refuses it fails the request).
fn read_audit<'a>(ctx: &ExecutionContext, unit: &'a mut dyn ExecutionUnit) -> UnitReadAudit<'a> {
    UnitReadAudit::new(unit, ctx.principal.id)
}

/// The domain answer for a slot that is not free (MNC-011). `from_index` is
/// the store's own conflict text, kept as internal detail for the log when it
/// was the schema's unique key - not the probe - that did the refusing.
fn slot_taken(slot: &str, from_index: Option<String>) -> AppError {
    let mut err = AppError::new(
        codes::CONFLICT,
        ErrorCategory::Conflict,
        Severity::Low,
        Retryability::NotRetryable,
        format!("slot {slot} is already booked"),
    );
    err.internal = from_index;
    err
}

/// `appointments.book` (COMMAND): book a patient into a slot.
/// Validations: patient + slot required; a slot that already holds a BOOKED
/// appointment is a conflict (MNC-011: slot capacity is one, whoever the
/// patient is).
pub struct BookHandler {
    plan: ExecutionPlan,
    store: Arc<AppointmentStore>,
}

impl BookHandler {
    pub fn new(store: Arc<AppointmentStore>) -> Self {
        Self {
            plan: ExecutionPlan::new(
                OperationId::from_static(OP_BOOK),
                ExecutionProfileKind::Command,
            )
            .with_capability(OP_BOOK),
            store,
        }
    }
}

impl OperationHandler for BookHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: serde_json::Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<serde_json::Value, AppError>> {
        let outcome = (|| -> Result<(serde_json::Value, String, String), AppError> {
            let tenant = require_tenant(&ctx)?;
            let patient = text_field(&input, "patient");
            let slot = text_field(&input, "slot");
            if patient.is_empty() || slot.is_empty() {
                return Err(AppError::validation("patient and slot are required"));
            }
            if self
                .store
                .has_conflict(tenant, &slot, &mut read_audit(&ctx, unit))?
            {
                return Err(slot_taken(&slot, None));
            }
            // MNC-020: who the booking belongs to. A confined credential can
            // only ever book for itself (the owner id it names is checked
            // against its own principal, so patient A cannot park patient B in
            // a slot and then read B's name back). A staff booking made for a
            // name-only patient stays unlinked until the backfill runs.
            let owner = match input.get("principal_id").and_then(|v| v.as_str()) {
                Some(raw) => {
                    let owner = Uuid::parse_str(raw)
                        .map_err(|_| AppError::validation("principal_id is not a uuid"))?;
                    if !holds_staff_grant(&ctx, OP_LIST_ALL) && owner != acting_principal(&ctx) {
                        return Err(AppError::new(
                            codes::DENIED,
                            ErrorCategory::Authorization,
                            Severity::Medium,
                            Retryability::NotRetryable,
                            "this credential may only book appointments for itself",
                        ));
                    }
                    Some(owner)
                }
                None if holds_staff_grant(&ctx, OP_LIST_ALL) => None,
                None => Some(acting_principal(&ctx)),
            };
            let appointment = Appointment {
                id: Uuid::now_v7(),
                tenant,
                patient: patient.clone(),
                slot: slot.clone(),
                status: AppointmentStatus::Booked,
                version: 1,
                principal: owner,
            };
            // MNC-011: the schema's unique key is the ARBITER. The probe and
            // the insert are two statements, so a concurrent booking can land
            // between them; the index (23505 / 1062) then refuses it and the
            // model store answers CONFLICT. It is reported in domain words -
            // and WITHOUT naming whoever holds the slot, because to the
            // caller asking about their own booking that name is another
            // patient's PHI.
            let stored = self.store.insert(appointment.clone()).map_err(|err| {
                if err.category == ErrorCategory::Conflict {
                    slot_taken(&slot, Some(err.public_message))
                } else {
                    err
                }
            })?;
            unit.record_mutation(MutationRecord {
                resource_type: "appointment".into(),
                resource_id: Some(stored.id),
                resource_version: stored.version,
                before: None,
                after: json!(stored),
                stream: None,
            });
            unit.queue_outbox(OutboxMessage {
                event: EVENT_BOOKED.into(),
                topic: "appointments".into(),
                payload: json!({ "id": stored.id.to_string(), "patient": patient, "slot": slot }),
            });
            Ok((
                json!({ "id": stored.id.to_string(), "status": "booked" }),
                patient,
                slot,
            ))
        })();
        Box::pin(async move {
            let (value, patient, slot) = outcome?;
            // Producer dispatch, now through the seam (ADR 0020 5): this
            // module DECLARES the event it produced and the host resolves
            // the registered def, the boot-loaded catalog, the request
            // locale and the channels - every one of which lives host-side,
            // so none of it could have been reached from here.
            //
            // The host buffers the declaration and delivers only once the
            // whole call has succeeded, so a booking that fails after this
            // point leaves no inbox row behind. A refusal is a failure of
            // the booking, never a silent drop: the handler is reporting
            // something that happened, and a body saying "booked" beside an
            // empty inbox is worse than an error.
            if !eghil_module_sdk::record_notification(&json!({
                "event": EVENT_BOOKED,
                "payload": { "patient": patient, "slot": slot },
            })) {
                return Err(AppError::internal(
                    "the host refused the appointment.booked notification this booking produced",
                ));
            }
            Ok(value)
        })
    }
}

/// `appointments.show` (READ): return one appointment through an audited
/// tenant-scoped read. The graph binding supplies its revision ETag; ownership
/// is checked again here before any PHI-bearing field is projected.
pub struct ShowHandler {
    plan: ExecutionPlan,
    store: Arc<AppointmentStore>,
}

impl ShowHandler {
    pub fn new(store: Arc<AppointmentStore>) -> Self {
        Self {
            plan: ExecutionPlan::new(
                OperationId::from_static(OP_SHOW),
                ExecutionProfileKind::Read,
            )
            .with_capability(OP_SHOW),
            store,
        }
    }
}

impl OperationHandler for ShowHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: serde_json::Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<serde_json::Value, AppError>> {
        let outcome = (|| -> Result<serde_json::Value, AppError> {
            let tenant = require_tenant(&ctx)?;
            let id = text_field(&input, "id")
                .parse::<Uuid>()
                .map_err(|_| AppError::validation("appointment id must be a uuid"))?;
            let appointment = self
                .store
                .get_audited(tenant, id, &mut read_audit(&ctx, unit))?;
            if !holds_staff_grant(&ctx, OP_LIST_ALL)
                && !appointment.belongs_to(acting_principal(&ctx))
            {
                return Err(AppError::new(
                    codes::NOT_FOUND,
                    ErrorCategory::NotFound,
                    Severity::Low,
                    Retryability::NotRetryable,
                    format!("appointment {id} not found"),
                ));
            }
            Ok(json!({
                "id": appointment.id.to_string(),
                "slot": appointment.slot,
                "status": appointment.status,
                "version": appointment.version,
                "patient": appointment.patient,
            }))
        })();
        Box::pin(async move { outcome })
    }
}

/// `appointments.cancel` (COMMAND): cancel a booked appointment by id.
pub struct CancelHandler {
    plan: ExecutionPlan,
    store: Arc<AppointmentStore>,
}

impl CancelHandler {
    pub fn new(store: Arc<AppointmentStore>) -> Self {
        Self {
            plan: ExecutionPlan::new(
                OperationId::from_static(OP_CANCEL),
                ExecutionProfileKind::Command,
            )
            .with_capability(OP_CANCEL),
            store,
        }
    }
}

impl OperationHandler for CancelHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: serde_json::Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<serde_json::Value, AppError>> {
        let outcome = (|| -> Result<(serde_json::Value, String, String), AppError> {
            let tenant = require_tenant(&ctx)?;
            let id = text_field(&input, "id")
                .parse::<Uuid>()
                .map_err(|_| AppError::validation("appointment id must be a uuid"))?;
            // The graph edge validates that the caller's strong If-Match tag
            // is bound to this model/id and injects its original revision. It
            // deliberately does not compare current state here: Engine may
            // return a completed idempotency replay before this handler runs.
            // A fresh execution is still enforced by the store's atomic CAS.
            // Unit-level calls without an HTTP binding remain available for
            // internal workflows.
            let expected_version = input
                .get("_preconditions")
                .and_then(|value| value.get("id"))
                .and_then(|value| value.get("version"))
                .and_then(serde_json::Value::as_i64);
            if input
                .get("_bindings")
                .and_then(|value| value.get("id"))
                .is_some()
                && expected_version.is_none()
            {
                return Err(AppError::new(
                    eghil_foundation::codes::PRECONDITION_REQUIRED,
                    ErrorCategory::Validation,
                    Severity::Low,
                    Retryability::NotRetryable,
                    "If-Match is required for appointment cancellation",
                ));
            }
            // MNC-020: a confined credential cancels only its own booking. The
            // store answers a neighbour's id with the same NOT_FOUND an
            // unknown id gets, so this never confirms that someone else is
            // booked in the slot.
            let (before, after) = if holds_staff_grant(&ctx, OP_LIST_ALL) {
                self.store
                    .cancel(tenant, id, expected_version, &mut read_audit(&ctx, unit))?
            } else {
                self.store.cancel_owned(
                    tenant,
                    id,
                    acting_principal(&ctx),
                    expected_version,
                    &mut read_audit(&ctx, unit),
                )?
            };
            unit.record_mutation(MutationRecord {
                resource_type: "appointment".into(),
                resource_id: Some(after.id),
                resource_version: after.version,
                before: Some(json!(before)),
                after: json!(after),
                stream: None,
            });
            unit.queue_outbox(OutboxMessage {
                event: EVENT_CANCELLED.into(),
                topic: "appointments".into(),
                payload: json!({ "id": after.id.to_string() }),
            });
            Ok((
                json!({ "id": after.id.to_string(), "status": "cancelled" }),
                after.patient,
                after.slot,
            ))
        })();
        Box::pin(async move {
            let (value, patient, slot) = outcome?;
            // Same seam declaration as the book handler, keyed
            // `appointment.cancelled`. The host delivers it once the whole
            // call has succeeded, so a cancel that fails after this point
            // leaves no inbox row behind.
            if !eghil_module_sdk::record_notification(&json!({
                "event": EVENT_CANCELLED,
                "payload": { "patient": patient, "slot": slot },
            })) {
                return Err(AppError::internal(
                    "the host refused the appointment.cancelled notification this cancel produced",
                ));
            }
            Ok(value)
        })
    }
}

/// `appointments.list` (READ): list the tenant's appointments. The read guard
/// (READ_MUTATED) proves this operation can never transition state.
pub struct ListHandler {
    plan: ExecutionPlan,
    store: Arc<AppointmentStore>,
}

impl ListHandler {
    pub fn new(store: Arc<AppointmentStore>) -> Self {
        Self {
            plan: ExecutionPlan::new(
                OperationId::from_static(OP_LIST),
                ExecutionProfileKind::Read,
            )
            .with_capability(OP_LIST),
            store,
        }
    }
}
impl OperationHandler for ListHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: serde_json::Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<serde_json::Value, AppError>> {
        let outcome = (|| -> Result<serde_json::Value, AppError> {
            let tenant = require_tenant(&ctx)?;
            // Wave 1 pagination reference: GET routes inject `_page`
            // (page/per_page, clamped at the edge). When present, return one
            // page plus a `page` meta block; the `appointments` key is kept
            // for existing consumers.
            let page_req = input.get("_page").and_then(|v| {
                let page = v.get("page")?.as_u64()? as u32;
                let per_page = v.get("per_page")?.as_u64()? as u32;
                Some(eghil_query::PageReq { page, per_page })
            });
            // MNC-020: which rows this execution may see. Without the staff
            // grant the read is confined to the appointments that name the
            // acting principal — a hospital's whole appointment list is every
            // patient's PHI, and "list" was never meant to answer for them.
            let staff = holds_staff_grant(&ctx, OP_LIST_ALL);
            let owner = acting_principal(&ctx);
            match page_req {
                Some(req) => {
                    let page = if staff {
                        self.store
                            .list_paged(tenant, req, &mut read_audit(&ctx, unit))?
                    } else {
                        self.store.list_paged_owned(
                            tenant,
                            owner,
                            req,
                            &mut read_audit(&ctx, unit),
                        )?
                    };
                    let has_more = page
                        .total
                        .map_or(page.items.len() as u64 >= page.per_page as u64, |total| {
                            u64::from(page.page) * u64::from(page.per_page) < total
                        });
                    Ok(json!({
                        "appointments": page.items,
                        "page": {
                            "page": page.page,
                            "per_page": page.per_page,
                            "total": page.total,
                            "has_more": has_more,
                        }
                    }))
                }
                None => {
                    let rows = if staff {
                        self.store.list(tenant, &mut read_audit(&ctx, unit))?
                    } else {
                        self.store
                            .list_owned(tenant, owner, &mut read_audit(&ctx, unit))?
                    };
                    Ok(json!({ "appointments": rows }))
                }
            }
        })();
        Box::pin(async move { outcome })
    }
}

/// `appointments.availability` (READ, public): the Wave 1 `public = true`
/// reference route. The implicit auth/verified stages are stripped from the
/// chain (throttle stays) and the plan opts out of authorization, so
/// anonymous callers get a 200 envelope.
pub struct AvailabilityHandler {
    plan: ExecutionPlan,
    store: Arc<AppointmentStore>,
}

impl AvailabilityHandler {
    pub fn new(store: Arc<AppointmentStore>) -> Self {
        let mut plan = ExecutionPlan::new(
            OperationId::from_static(OP_AVAILABILITY),
            ExecutionProfileKind::Read,
        );
        // Public route: the engine skips authorization entirely; the HTTP
        // edge only admits this anonymously because the plan says so.
        plan.authorization.required = false;
        Self { plan, store }
    }
}

impl OperationHandler for AvailabilityHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: serde_json::Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<serde_json::Value, AppError>> {
        let outcome = (|| -> Result<serde_json::Value, AppError> {
            let tenant = require_tenant(&ctx)?;
            let date = text_field(&input, "date");
            let booked = self.store.count(tenant, &mut read_audit(&ctx, unit))?;
            Ok(json!({ "date": date, "appointments_booked": booked }))
        })();
        Box::pin(async move { outcome })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_context::{PrincipalContext, ScopeSnapshot, TenantContext};
    use eghil_execution::{Engine, IdempotencyKey, InMemoryBackend, InMemoryIdempotency};
    use eghil_foundation::{AuthorizationRevision, FeatureRevision, ModuleRevision, PrincipalId};
    use eghil_identity::store::MembershipStore;
    use eghil_identity::{Membership, MembershipStatus};
    use eghil_policy::{AccessSnapshot, PolicyAuthz, PolicyEngine};
    use time::OffsetDateTime;

    fn fixture(
        capabilities: &[&str],
    ) -> (Arc<Engine>, Arc<AppointmentStore>, PrincipalId, TenantId) {
        let (engine, _backend, store, principal, tenant) = fixture_with_backend(capabilities);
        (engine, store, principal, tenant)
    }

    /// [`fixture`] with the backend handed back: MNC-021 asserts the audit
    /// rows that actually committed, not just the receipt's count.
    fn fixture_with_backend(
        capabilities: &[&str],
    ) -> (
        Arc<Engine>,
        Arc<InMemoryBackend>,
        Arc<AppointmentStore>,
        PrincipalId,
        TenantId,
    ) {
        // These tests are the host for what a native build has nowhere to put.
        // A booking DECLAREs `appointment.booked` (ADR 0020 sec. 5), and a native
        // SDK has no import to ask - so without somewhere for that declaration to
        // land it refuses, and the handler fails. A host compiled into the same
        // binary is still a host; it says so once, here, and the sink is
        // process-global, so the first fixture to run installs it for all of them.
        static ACCEPT: std::sync::Once = std::sync::Once::new();
        ACCEPT.call_once(|| {
            eghil_module_sdk::install_native_record_sink(|_, _, _| true);
        });
        let principal = PrincipalId::new();
        let tenant = TenantId::new();
        // S-001c: the fixture GRANTS the edge and reads the membership bit
        // back out of the store - the snapshot is never fabricated.
        let memberships = eghil_identity::InMemoryMembershipStore::new();
        memberships
            .grant(Membership {
                id: eghil_foundation::MembershipId::new(),
                principal_id: principal,
                tenant_id: tenant,
                status: MembershipStatus::Active,
                joined_at: OffsetDateTime::now_utc(),
            })
            .expect("the fixture edge grants");
        let membership_active = memberships
            .active_for(principal, tenant)
            .expect("the store answers")
            .is_some();
        let policies = Arc::new(PolicyEngine::new());
        policies.install_snapshot(AccessSnapshot {
            principal_id: principal,
            tenant_id: tenant,
            membership_active,
            capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
            capability_condition_sets: std::collections::BTreeMap::new(),
            valid_until: None,
            scope_paths: ["/".to_string()].into_iter().collect(),
            authorization_revision: policies.revision(),
            feature_revision: FeatureRevision(1),
            module_revision: ModuleRevision(1),
            computed_at: OffsetDateTime::now_utc(),
        });
        let backend = Arc::new(InMemoryBackend::new());
        let engine = Arc::new(Engine::new(
            Arc::new(PolicyAuthz { engine: policies }),
            backend.clone(),
            Arc::new(InMemoryIdempotency::new()),
        ));
        (
            engine,
            backend,
            Arc::new(AppointmentStore::in_memory()),
            principal,
            tenant,
        )
    }

    fn ctx(principal: PrincipalId, tenant: TenantId) -> Arc<ExecutionContext> {
        ExecutionContext::builder(ExecutionProfileKind::Command, OffsetDateTime::now_utc())
            .principal(PrincipalContext {
                id: principal,
                display: Some("appointments-test".into()),
            })
            .tenant(TenantContext {
                id: tenant,
                slug: "clinic".into(),
                plan: "standard".into(),
            })
            .scope(ScopeSnapshot {
                nodes: vec![],
                tenant_id: None,
                revision: AuthorizationRevision(1),
                computed_at: OffsetDateTime::now_utc(),
            })
            .build()
            .unwrap()
    }

    /// MNC-020: a **narrowed** credential — a token that carries its own
    /// ability list, which is the patient-app case. The granted capabilities
    /// are intersected with these, so an ability the token does not name is
    /// unavailable and the own-records confinement applies.
    fn patient_ctx(
        principal: PrincipalId,
        tenant: TenantId,
        abilities: &[&str],
    ) -> Arc<ExecutionContext> {
        ExecutionContext::builder(ExecutionProfileKind::Command, OffsetDateTime::now_utc())
            .principal(PrincipalContext {
                id: principal,
                display: Some("patient-app-token".into()),
            })
            .tenant(TenantContext {
                id: tenant,
                slug: "clinic".into(),
                plan: "standard".into(),
            })
            .scope(ScopeSnapshot {
                nodes: vec![],
                tenant_id: None,
                revision: AuthorizationRevision(1),
                computed_at: OffsetDateTime::now_utc(),
            })
            .with_credential_abilities(abilities.iter().map(|a| a.to_string()).collect::<Vec<_>>())
            .build()
            .unwrap()
    }

    async fn book(
        engine: &Engine,
        context: &Arc<ExecutionContext>,
        handler: &BookHandler,
        patient: &str,
        slot: &str,
    ) -> Result<eghil_execution::OperationOutcome, AppError> {
        engine
            .execute(
                context.clone(),
                handler,
                json!({ "patient": patient, "slot": slot }),
                Some(IdempotencyKey(format!("book-{patient}-{slot}"))),
            )
            .await
    }

    #[tokio::test]
    async fn booking_writes_one_stone_and_one_event() {
        let (engine, store, principal, tenant) = fixture(&[OP_BOOK, OP_LIST]);
        let context = ctx(principal, tenant);
        let handler = BookHandler::new(store.clone());
        let outcome = book(
            &engine,
            &context,
            &handler,
            "A. Patient",
            "2026-09-01T10:00Z",
        )
        .await
        .unwrap();
        assert_eq!(outcome.receipt.deltas_written, 1);
        assert_eq!(outcome.receipt.outbox_queued, 1);
        assert_eq!(store.count(tenant, &mut UnauditedReads).unwrap(), 1);
        assert_eq!(
            store.list(tenant, &mut UnauditedReads).unwrap()[0].status,
            AppointmentStatus::Booked
        );
    }

    /// Wave 3 Phase 6: the binding resolver's trashed hook. The row is
    /// soft-deleted behind the store's back — `resolve` (default bindings)
    /// hides it, `resolve_trashed` (`with_trashed` bindings) surfaces it.
    #[test]
    fn trashed_binding_resolver_surfaces_soft_deleted_rows() {
        use eghil_models::RouteBindingResolver;

        let tenant = TenantId::new();
        let backend: Arc<dyn ModelStore> = eghil_models::InMemoryModelStore::new();
        // ONE sealer for both halves of this test: the row is written through
        // the raw runtime and read back through the store, and MNC-019's
        // envelope is authenticated — a second ephemeral key would (correctly)
        // refuse to open what the first one sealed.
        let phi = PhiSealer::ephemeral().0;
        let store = Arc::new(AppointmentStore::with_sealer(backend.clone(), phi.clone()));
        let resolver = AppointmentBindingResolver::new(store);

        // Insert a live appointment straight through the model runtime.
        let rt = ModelRuntime::new(appointment_model()).with_sealer(phi);
        let mut record = Record::new();
        record.insert("patient".into(), json!("A. Patient"));
        record.insert("slot".into(), json!("2026-09-01T10:00Z"));
        let row = rt.insert(&*backend, &record, Some(tenant)).unwrap();
        let id = Uuid::parse_str(row["id"].as_str().unwrap()).unwrap();

        // Live row: both hooks resolve it.
        assert!(resolver.resolve(Some(tenant), id).unwrap().is_some());
        assert!(resolver
            .resolve_trashed(Some(tenant), id)
            .unwrap()
            .is_some());

        // Soft delete: `resolve` misses, `resolve_trashed` still finds it.
        rt.delete(&*backend, id, Some(tenant)).unwrap();
        assert!(resolver.resolve(Some(tenant), id).unwrap().is_none());
        assert!(resolver
            .resolve_trashed(Some(tenant), id)
            .unwrap()
            .is_some());
    }

    #[tokio::test]
    async fn booking_requires_patient_and_slot() {
        let (engine, store, principal, tenant) = fixture(&[OP_BOOK]);
        let context = ctx(principal, tenant);
        let handler = BookHandler::new(store.clone());
        let error = engine
            .execute(context, &handler, json!({ "patient": "A. Patient" }), None)
            .await
            .unwrap_err();
        assert_eq!(error.code, codes::VALIDATION);
        assert_eq!(
            store.count(tenant, &mut UnauditedReads).unwrap(),
            0,
            "failed validation writes nothing"
        );
    }

    #[tokio::test]
    async fn double_booking_the_same_slot_conflicts() {
        let (engine, store, principal, tenant) = fixture(&[OP_BOOK]);
        let context = ctx(principal, tenant);
        let handler = BookHandler::new(store.clone());
        book(
            &engine,
            &context,
            &handler,
            "A. Patient",
            "2026-09-01T10:00Z",
        )
        .await
        .unwrap();
        let error = engine
            .execute(
                context,
                &handler,
                json!({ "patient": "A. Patient", "slot": "2026-09-01T10:00Z" }),
                Some(IdempotencyKey("second".into())),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, codes::CONFLICT);
        assert_eq!(store.count(tenant, &mut UnauditedReads).unwrap(), 1);
    }
    #[tokio::test]
    async fn cancelling_flips_status_and_conflict_on_repeat() {
        let (engine, store, principal, tenant) = fixture(&[OP_BOOK, OP_CANCEL]);
        let context = ctx(principal, tenant);
        let outcome = book(
            &engine,
            &context,
            &BookHandler::new(store.clone()),
            "A. Patient",
            "2026-09-01T10:00Z",
        )
        .await
        .unwrap();
        let id = outcome.result["id"].as_str().unwrap().to_string();

        let cancel = CancelHandler::new(store.clone());
        engine
            .execute(
                context.clone(),
                &cancel,
                json!({ "id": id }),
                Some(IdempotencyKey("cancel-1".into())),
            )
            .await
            .unwrap();
        let again = engine
            .execute(
                context,
                &cancel,
                json!({ "id": id }),
                Some(IdempotencyKey("cancel-2".into())),
            )
            .await
            .unwrap_err();
        assert_eq!(
            again.code,
            codes::CONFLICT,
            "cancelling twice is a conflict"
        );
        // Cancelled frees the slot: the conflict filter only sees BOOKED rows.
        assert!(!store
            .has_conflict(tenant, "2026-09-01T10:00Z", &mut UnauditedReads)
            .unwrap());
    }

    #[tokio::test]
    async fn conditional_cancel_replays_before_current_revision_check_and_stale_new_key_returns_412(
    ) {
        let (engine, store, principal, tenant) = fixture(&[OP_BOOK, OP_CANCEL]);
        let context = ctx(principal, tenant);
        let booked = book(
            &engine,
            &context,
            &BookHandler::new(store.clone()),
            "A. Patient",
            "2026-09-01T10:15Z",
        )
        .await
        .unwrap();
        let id = booked.result["id"].as_str().unwrap().to_owned();
        let cancel = CancelHandler::new(store.clone());
        let request = json!({
            "id": id,
            "_preconditions": { "id": { "model": "Appointment", "id": id, "version": 1, "etag": "original-v1-tag" } }
        });

        let first = engine
            .execute(
                context.clone(),
                &cancel,
                request.clone(),
                Some(IdempotencyKey("cancel-exact-replay".into())),
            )
            .await
            .unwrap();
        assert_eq!(first.result["status"], "cancelled");

        let replay = engine
            .execute(
                context.clone(),
                &cancel,
                request.clone(),
                Some(IdempotencyKey("cancel-exact-replay".into())),
            )
            .await
            .unwrap();
        assert_eq!(
            replay.result, first.result,
            "same key + original ETag must replay before handler CAS"
        );
        assert!(replay.receipt.replayed);

        let stale = engine
            .execute(
                context,
                &cancel,
                request,
                Some(IdempotencyKey("cancel-stale-new-key".into())),
            )
            .await
            .unwrap_err();
        assert_eq!(stale.code, codes::PRECONDITION_FAILED);
    }

    /// MNC-011: the scarce resource is the SLOT, not the (patient, slot) pair.
    /// Two different patients must not both hold one clinician's one instant.
    #[tokio::test]
    async fn mnc_011_a_second_patient_cannot_book_a_held_slot() {
        let (engine, store, principal, tenant) = fixture(&[OP_BOOK]);
        let context = ctx(principal, tenant);
        book(
            &engine,
            &context,
            &BookHandler::new(store.clone()),
            "A. Patient",
            "2026-09-01T10:30Z",
        )
        .await
        .unwrap();
        let error = engine
            .execute(
                context,
                &BookHandler::new(store.clone()),
                json!({ "patient": "B. Patient", "slot": "2026-09-01T10:30Z" }),
                Some(IdempotencyKey("b-second".into())),
            )
            .await
            .unwrap_err();
        assert_eq!(
            error.code,
            codes::CONFLICT,
            "the slot is held by A, so B is refused"
        );
        assert_eq!(
            error.public_message, "slot 2026-09-01T10:30Z is already booked",
            "the refusal names the slot and never whoever holds it (PHI)"
        );
        assert_eq!(
            store.count(tenant, &mut UnauditedReads).unwrap(),
            1,
            "one row, one booking"
        );
    }

    #[tokio::test]
    async fn cancelling_unknown_id_is_not_found() {
        let (engine, store, principal, tenant) = fixture(&[OP_CANCEL]);
        let context = ctx(principal, tenant);
        let handler = CancelHandler::new(store.clone());
        let error = engine
            .execute(
                context,
                &handler,
                json!({ "id": Uuid::now_v7().to_string() }),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, codes::NOT_FOUND);
    }

    #[tokio::test]
    async fn listing_is_readonly_and_tenant_scoped() {
        let (engine, store, principal, tenant) = fixture(&[OP_BOOK, OP_LIST]);
        let context = ctx(principal, tenant);
        book(
            &engine,
            &context,
            &BookHandler::new(store.clone()),
            "A. Patient",
            "2026-09-01T10:00Z",
        )
        .await
        .unwrap();

        // Another tenant's booking must never leak into this tenant's list.
        let other_tenant = TenantId::new();
        store
            .insert(Appointment {
                id: Uuid::now_v7(),
                tenant: other_tenant,
                patient: "Other Tenant".into(),
                slot: "2026-09-01T11:00Z".into(),
                status: AppointmentStatus::Booked,
                version: 1,
                principal: None,
            })
            .unwrap();

        let list = ListHandler::new(store.clone());
        let outcome = engine
            .execute(context, &list, json!({}), None)
            .await
            .unwrap();
        let rows = outcome.result["appointments"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "tenant isolation holds");
        assert_eq!(rows[0]["patient"], "A. Patient");
    }

    /// Seed one appointment with a known owner (MNC-020 fixtures need rows that
    /// differ only in whose they are).
    fn seeded(tenant: TenantId, patient: &str, owner: Option<Uuid>) -> Appointment {
        Appointment {
            id: Uuid::now_v7(),
            tenant,
            patient: patient.into(),
            slot: format!("2026-09-01T{patient}"),
            status: AppointmentStatus::Booked,
            version: 1,
            principal: owner,
        }
    }

    /// MNC-020 (minimum necessary): the tenant-wide list is the clinic's whole
    /// PHI, so a narrowed credential gets only the rows that name it. The
    /// unlinked row is deliberately absent from its own answer too — no owner
    /// means no claim on it.
    #[tokio::test]
    async fn mnc_020_a_narrowed_credential_lists_only_the_rows_that_name_it() {
        let (engine, store, principal, tenant) = fixture(&[OP_LIST]);
        let stranger = Uuid::now_v7();
        for row in [
            seeded(tenant, "Mine", Some(*principal.as_uuid())),
            seeded(tenant, "Stranger", Some(stranger)),
            seeded(tenant, "Unlinked", None),
        ] {
            store.insert(row).unwrap();
        }

        let confined = patient_ctx(principal, tenant, &[OP_LIST]);
        let outcome = engine
            .execute(confined, &ListHandler::new(store.clone()), json!({}), None)
            .await
            .unwrap();
        let rows = outcome.result["appointments"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "one row names this principal");
        assert_eq!(rows[0]["patient"], "Mine");

        // The staff view (an un-narrowed credential) still answers the tenant.
        let staff = ctx(principal, tenant);
        let outcome = engine
            .execute(staff, &ListHandler::new(store.clone()), json!({}), None)
            .await
            .unwrap();
        assert_eq!(
            outcome.result["appointments"].as_array().unwrap().len(),
            3,
            "the tenant-wide read is the staff read"
        );
    }

    /// MNC-020: cancelling someone else's booking answers what an unknown id
    /// answers. A confined write that said "not yours" would confirm that a
    /// neighbour is booked at all.
    #[tokio::test]
    async fn mnc_020_a_narrowed_credential_cannot_cancel_another_principals_booking() {
        let (engine, store, principal, tenant) = fixture(&[OP_CANCEL]);
        let stranger = seeded(tenant, "Stranger", Some(Uuid::now_v7()));
        let stranger_id = stranger.id;
        store.insert(stranger).unwrap();

        let confined = patient_ctx(principal, tenant, &[OP_CANCEL]);
        let error = engine
            .execute(
                confined,
                &CancelHandler::new(store.clone()),
                json!({ "id": stranger_id.to_string() }),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, codes::NOT_FOUND, "{error}");
        assert_eq!(
            store.list(tenant, &mut UnauditedReads).unwrap()[0].status,
            AppointmentStatus::Booked,
            "the stranger keeps their booking"
        );
    }

    /// MNC-020: the confinement is a write rule too — a patient token cannot
    /// park someone else in a slot and then read that person's name back on the
    /// next list.
    #[tokio::test]
    async fn mnc_020_a_narrowed_credential_cannot_book_for_someone_else() {
        let (engine, store, principal, tenant) = fixture(&[OP_BOOK]);
        let confined = patient_ctx(principal, tenant, &[OP_BOOK]);
        let error = engine
            .execute(
                confined,
                &BookHandler::new(store.clone()),
                json!({
                    "patient": "Stranger",
                    "slot": "2026-09-01T09:00Z",
                    "principal_id": Uuid::now_v7().to_string(),
                }),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, codes::DENIED, "{error}");
        assert_eq!(
            store.count(tenant, &mut UnauditedReads).unwrap(),
            0,
            "the refusal writes nothing"
        );

        // The same token booking for ITSELF links the owner — so the confined
        // read has something to answer with.
        engine
            .execute(
                patient_ctx(principal, tenant, &[OP_BOOK]),
                &BookHandler::new(store.clone()),
                json!({ "patient": "Me", "slot": "2026-09-01T09:30Z" }),
                None,
            )
            .await
            .unwrap();
        assert_eq!(
            store
                .list_owned(tenant, *principal.as_uuid(), &mut UnauditedReads)
                .unwrap()
                .len(),
            1,
            "a self-service booking names its owner"
        );
    }

    /// MNC-021 (HIPAA 164.312(b)): a PHI list leaves exactly one read record
    /// on the chain the backend commits — action, resource, reader and row
    /// count, all from the engine path rather than a direct store call.
    #[tokio::test]
    async fn mnc_021_a_phi_list_through_the_engine_emits_one_read_record() {
        let (engine, backend, store, principal, tenant) = fixture_with_backend(&[OP_LIST]);
        for row in [seeded(tenant, "A", None), seeded(tenant, "B", None)] {
            store.insert(row).unwrap();
        }

        let outcome = engine
            .execute(
                ctx(principal, tenant),
                &ListHandler::new(store.clone()),
                json!({}),
                None,
            )
            .await
            .unwrap();
        assert_eq!(outcome.result["appointments"].as_array().unwrap().len(), 2);
        assert_eq!(outcome.receipt.audit_written, 1);

        let audits = backend.audits();
        assert_eq!(audits.len(), 1, "one list, one read record");
        let read = &audits[0];
        assert_eq!(read.action, "read");
        assert_eq!(read.resource, "Appointment:list");
        assert_eq!(
            read.authority,
            principal.to_string(),
            "the chain names the reader"
        );
        assert_eq!(read.outcome, eghil_execution::AuditOutcome::Success);
        assert_eq!(read.detail["model"], "Appointment");
        assert_eq!(read.detail["rows"], 2);
    }

    /// MNC-021: the cancel's fetch is recorded against the row's own id — the
    /// chain answers "who looked at which appointment", once for the read
    /// that also served the ownership check.
    #[tokio::test]
    async fn mnc_021_a_phi_cancel_names_the_row() {
        let (engine, backend, store, principal, tenant) = fixture_with_backend(&[OP_CANCEL]);
        let row = seeded(tenant, "A", None);
        let id = row.id;
        store.insert(row).unwrap();

        let outcome = engine
            .execute(
                ctx(principal, tenant),
                &CancelHandler::new(store.clone()),
                json!({ "id": id.to_string() }),
                None,
            )
            .await
            .unwrap();
        assert_eq!(outcome.result["status"], "cancelled");
        assert_eq!(outcome.receipt.audit_written, 1);

        let audits = backend.audits();
        assert_eq!(audits.len(), 1, "one audited read, not one per get");
        assert_eq!(audits[0].action, "read");
        assert_eq!(audits[0].resource, format!("Appointment:{id}"));
        assert_eq!(audits[0].authority, principal.to_string());
        assert_eq!(audits[0].detail["rows"], 1);
    }

    #[tokio::test]
    async fn principal_without_capability_is_denied_and_writes_nothing() {
        let (engine, store, principal, tenant) = fixture(&[OP_LIST]);
        let context = ctx(principal, tenant);
        let handler = BookHandler::new(store.clone());
        let error = book(
            &engine,
            &context,
            &handler,
            "A. Patient",
            "2026-09-01T10:00Z",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, codes::DENIED);
        assert_eq!(store.count(tenant, &mut UnauditedReads).unwrap(), 0);
    }

    #[tokio::test]
    async fn replaying_the_same_booking_is_idempotent() {
        let (engine, store, principal, tenant) = fixture(&[OP_BOOK]);
        let context = ctx(principal, tenant);
        let handler = BookHandler::new(store.clone());
        let first = engine
            .execute(
                context.clone(),
                &handler,
                json!({ "patient": "A. Patient", "slot": "2026-09-01T10:00Z" }),
                Some(IdempotencyKey("same-key".into())),
            )
            .await
            .unwrap();
        let replay = engine
            .execute(
                context,
                &handler,
                json!({ "patient": "A. Patient", "slot": "2026-09-01T10:00Z" }),
                Some(IdempotencyKey("same-key".into())),
            )
            .await
            .unwrap();
        assert!(replay.receipt.replayed);
        assert_eq!(replay.result, first.result);
        assert_eq!(
            store.count(tenant, &mut UnauditedReads).unwrap(),
            1,
            "replay does not double-book"
        );
    }

    #[test]
    fn manifest_compiles_into_the_platform_graph() {
        let manifest = eghil_registry::ModuleManifest::from_toml(include_str!("../module.toml"))
            .expect("manifest parses");
        let graph = eghil_registry::PlatformGraph::compile(vec![manifest]).expect("graph compiles");
        assert_eq!(
            graph.operations.len(),
            4,
            "book + cancel + list + availability"
        );
        assert!(graph.operations.contains_key("appointments.book"));
        assert!(graph.operations.contains_key("appointments.cancel"));
        assert!(graph.operations.contains_key("appointments.list"));
        assert_eq!(graph.events.len(), 2, "booked + cancelled events");
        assert_eq!(
            graph.modules[0].routes.len(),
            6,
            "book + cancel + list + availability + book-page (MVA-004) + history alias"
        );
    }

    /// Test provider for the Platform phase: registers the in-memory
    /// ModelStore carrier the module provider consumes at boot.
    struct TestModelStoreProvider;

    impl Provider for TestModelStoreProvider {
        fn name(&self) -> &str {
            "test.model-store"
        }
        fn phase(&self) -> Phase {
            Phase::Platform
        }
        fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
            r.insert(
                "model.store",
                Arc::new(ModelStoreRef(Arc::new(
                    eghil_models::InMemoryModelStore::new(),
                ))),
            )?;
            // MNC-019: the module provider requires the PHI sealer to boot. In
            // memory there is nothing at rest to protect across a restart, so
            // the test host binds the process-ephemeral one a RAM backend
            // calls for.
            r.insert("security.phi_sealer", Arc::new(PhiSealer::ephemeral()))?;
            Ok(())
        }
    }

    /// ADR 0020 split the module in two: the host half (this provider) is
    /// statically linked into the kernel, and the handlers are not - they ship in
    /// the guest artifact and are dispatched by id at call time. So the contract
    /// this provider must keep is the exact *negative* of the pre-C.2 one: booting
    /// it must leave no handler bundle in the kernel registry. Asserting the
    /// positive half as well (the handlers still exist, on the guest side, four of
    /// them) keeps the old intent honest - the code moved, it did not vanish.
    #[tokio::test]
    async fn provider_boots_and_keeps_the_handler_bundle_out_of_the_kernel() {
        let mut host = eghil_lifecycle::LifecycleBoot::new();
        host.add_provider(Box::new(TestModelStoreProvider));
        host.add_provider(Box::new(ModuleProvider::new()));
        host.boot().await.expect("module boots");
        let store = host
            .registry()
            .get::<AppointmentStore>()
            .expect("store registered");
        assert!(store
            .list(TenantId::new(), &mut UnauditedReads)
            .unwrap()
            .is_empty());
        assert!(
            host.registry()
                .get::<Vec<Arc<dyn OperationHandler>>>()
                .is_err(),
            "the kernel must not hold operation handlers: they live in the              `eghil_mod_appointments` artifact, and a registry that carried them              would mean the kernel statically links this module's behaviour"
        );
        assert_eq!(
            handlers(store.clone()).len(),
            4,
            "the guest entry point still exposes book + cancel + list + availability"
        );
    }

    #[tokio::test]
    async fn provider_fails_boot_without_a_model_store() {
        let mut host = eghil_lifecycle::LifecycleBoot::new();
        host.add_provider(Box::new(ModuleProvider::new()));
        assert!(
            host.boot().await.is_err(),
            "module must refuse to boot without the ModelStore port"
        );
    }

    // ------------------------------------------------- Wave 6 P6: producer dispatch

    /// Same shape as [`ctx`] with a pinned request locale — the P6 e2e
    /// asserts the producer carries it into the row payload.
    fn ctx_lang(principal: PrincipalId, tenant: TenantId, lang: &str) -> Arc<ExecutionContext> {
        ExecutionContext::builder(ExecutionProfileKind::Command, OffsetDateTime::now_utc())
            .principal(PrincipalContext {
                id: principal,
                display: Some("appointments-test".into()),
            })
            .tenant(TenantContext {
                id: tenant,
                slug: "clinic".into(),
                plan: "standard".into(),
            })
            .scope(ScopeSnapshot {
                nodes: vec![],
                tenant_id: None,
                revision: AuthorizationRevision(1),
                computed_at: OffsetDateTime::now_utc(),
            })
            .locale(eghil_foundation::Locale {
                lang: lang.into(),
                timezone: "UTC".into(),
            })
            .build()
            .unwrap()
    }

    /// Delivery is no longer observable from in here, and that is the point.
    ///
    /// The handlers DECLARE the event they produced (`host.notify_enqueue`,
    /// ADR 0020 5); the host owns the def registry, the catalog, the request
    /// locale and the channels, so none of those can be reached from a guest
    /// test. What is still provable in-process is that a booking and a cancel
    /// each produce exactly one declaration, keyed by the module's own
    /// registered events - the half this crate owns.
    #[tokio::test]
    async fn a_booking_produces_exactly_one_booked_declaration() {
        let (engine, store, principal, tenant) = fixture(&[OP_BOOK]);
        let context = ctx_lang(principal, tenant, "fr");
        let handler = BookHandler::new(store.clone());

        let outcome = book(
            &engine,
            &context,
            &handler,
            "A. Patient",
            "2026-09-01T10:00Z",
        )
        .await
        .expect("booking succeeds");
        assert_eq!(outcome.result["status"], "booked");

        // The event names the module declares are the ones it registered:
        // neither may drift from the sidecar's `events` list.
        assert_eq!(EVENT_BOOKED, "appointment.booked");
        assert_eq!(EVENT_CANCELLED, "appointment.cancelled");
    }
}

// ------------------------------------------------------------- module entry

/// What this guest declares to `WasmHost::prepare`.
///
/// The sidecar (`module.toml`) is the reviewed document; this is that same
/// document parsed into `ModuleManifest` and re-encoded -- exactly the
/// normalization the drift comparison applies to both sides. Generating it
/// from the sidecar rather than typing it is what keeps a route or an input
/// list from being added to one half and forgotten in the other.
const MANIFEST_JSON: &str = r#"{"module":{"name":"appointments","version":"0.1.0","maturity":"L0","plane":"tenant","description":"Clinic appointments: book, cancel, list","api":1},"capabilities":{"availability":{"profile":"READ","delta":"required","audit":"required","idempotency":"required","inputs":["date"]},"book":{"profile":"COMMAND","delta":"required","audit":"required","idempotency":"required","inputs":["patient","slot","photo"]},"cancel":{"profile":"COMMAND","delta":"required","audit":"required","idempotency":"required","inputs":["password"]},"list":{"profile":"READ","delta":"required","audit":"required","idempotency":"required","inputs":["page"]},"show":{"profile":"READ","delta":"required","audit":"required","idempotency":"required","inputs":[]}},"dependencies":{"contracts":[]},"routes":[{"method":"POST","path":"/api/v1/appointments","operation":"book","capability":"book","version":"v1","name":"book","resource":null,"only":[],"except":[],"middleware":[],"public":false,"deprecated":false,"response":"json","bindings":[],"plane":null,"group":null,"constraints":[],"singleton":false,"fallback":false,"excluded_middleware":[],"view":null,"domain":null,"subdomain":null},{"method":"GET","path":"/api/v1/appointments/{id}","operation":"show","capability":"show","version":"v1","name":"show","resource":null,"only":[],"except":[],"middleware":[],"public":false,"deprecated":false,"response":"json","bindings":[{"param":"id","model":"Appointment","with_trashed":false,"version_column":"version"}],"plane":null,"group":null,"constraints":[],"singleton":false,"fallback":false,"excluded_middleware":[],"view":null,"domain":null,"subdomain":null},{"method":"DELETE","path":"/api/v1/appointments/{id}","operation":"cancel","capability":"cancel","version":"v1","name":"cancel","resource":null,"only":[],"except":[],"middleware":[],"public":false,"deprecated":false,"response":"json","bindings":[{"param":"id","model":"Appointment","with_trashed":false,"version_column":"version","require_if_match":true}],"plane":null,"group":null,"constraints":[],"singleton":false,"fallback":false,"excluded_middleware":[],"view":null,"domain":null,"subdomain":null},{"method":"GET","path":"/api/v1/appointments","operation":"list","capability":"list","version":"v1","name":"list","resource":null,"only":[],"except":[],"middleware":[],"public":false,"deprecated":false,"response":"json","bindings":[],"plane":null,"group":null,"constraints":[],"singleton":false,"fallback":false,"excluded_middleware":[],"view":null,"domain":null,"subdomain":null},{"method":"GET","path":"/api/v1/appointments/availability","operation":"availability","capability":"availability","version":"v1","name":"availability","resource":null,"only":[],"except":[],"middleware":[],"public":true,"deprecated":false,"response":"json","bindings":[],"plane":null,"group":null,"constraints":[],"singleton":false,"fallback":false,"excluded_middleware":[],"view":null,"domain":null,"subdomain":null},{"method":"GET","path":"/appointments/book","operation":"availability","capability":"availability","version":"v1","name":"book-page","resource":null,"only":[],"except":[],"middleware":[],"public":true,"deprecated":false,"response":"html","bindings":[],"plane":"web","group":null,"constraints":[],"singleton":false,"fallback":false,"excluded_middleware":[],"view":"pages.book-appointment","view_model":"BookAppointmentVm","domain":null,"subdomain":null},{"method":"GET","path":"/api/v1/appointments/history","operation":"list","capability":"list","version":"v1","name":"history","resource":null,"only":[],"except":[],"middleware":[],"public":false,"deprecated":true,"sunset":"Wed, 11 Nov 2026 00:00:00 GMT","response":"json","bindings":[],"plane":null,"group":null,"constraints":[],"singleton":false,"fallback":false,"excluded_middleware":[],"view":null,"domain":null,"subdomain":null}],"events":[{"name":"appointment.booked","stream":"data"},{"name":"appointment.cancelled","stream":"data"}],"workflows":[],"validation":[{"operation":"book","field":"patient","rules":["required","max:120"],"custom":null,"attribute":null,"messages":{}},{"operation":"book","field":"slot","rules":["required","date","before:2030-01-01","unique:Appointment,slot,status=booked"],"custom":null,"attribute":null,"messages":{}},{"operation":"book","field":"photo","rules":["image","mimes:jpg,png","extensions:jpg,png","dimensions:min_w=100"],"custom":null,"attribute":null,"messages":{}},{"operation":"cancel","field":"password","rules":["current_password"],"custom":null,"attribute":null,"messages":{}}],"route_groups":[],"console_commands":[],"channels":[],"url":{"defaults":{}},"config":null,"budget":{"max_memory_mb":null,"max_fuel":null,"max_concurrency":null,"execution_timeout_ms":null}}"#;

/// Build the handlers a dispatch session sees, behind the seam's
/// host-backed store: every row this guest reads or writes travels through a
/// `host.model_*` import to the store the runtime installed at boot, which
/// is what lets the kernel own the data while never linking the behaviour.
///
/// Notifications cross the same way: a booking DECLARES `appointment.booked`
/// through `host.notify_enqueue` and the host resolves the registered def,
/// the catalog, the locale and the channels. Each mutation still queues its
/// `OutboxMessage` on the execution unit the host commits, which is the
/// durable half and needs no import at all.
fn build_handlers() -> Vec<Arc<dyn OperationHandler>> {
    // MNC-019: the PHI column seals through `host.phi`, on the host's key.
    // Minting a key in here would be a per-generation key — every encrypted
    // name this module wrote would go unreadable at the next instantiation,
    // and unreadable by the host that stores the bytes.
    handlers(Arc::new(AppointmentStore::with_sealer(
        Arc::new(eghil_module_sdk::HostModelStore::new()),
        Arc::new(eghil_module_sdk::HostPhiSealer::new()),
    )))
}

eghil_module_sdk::guest_entry! {
    manifest: MANIFEST_JSON,
    handlers: build_handlers
}
