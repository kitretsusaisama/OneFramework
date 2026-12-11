//! Module: appointments — Clinic appointments: book, cancel, list.
//! Scaffolded by `kelson make:module`, then expanded into the first real domain
//! module. Contracts live in module.toml; code lives here. State sits behind
//! the framework `ModelStore` port (S8): `InMemoryModelStore` in tests and
//! degraded boot, `PgModelStore` in production. Both backends speak the same
//! semantic CRUD contract; PostgreSQL carries the real double-booking
//! contention guard via the partial unique index on (tenant, slot) for BOOKED
//! rows (MNC-011: the slot is the scarce clinical resource, not the pair).

use std::sync::{Arc, Mutex};

use eghil_foundation::{codes, AppError, ErrorCategory, Retryability, Severity, TenantId};
use eghil_lifecycle::{BootError, ModuleState, Phase, Provider, ServiceRegistry};
use eghil_models::{
    FieldDef, FieldFilter, FieldType, ModelDef, ModelRuntime, ModelStore, ModelStoreRef, ReadAudit,
    Record, UnauditedReads,
};
use eghil_notifications::{Mailable, NotificationDef};
use serde_json::json;
use uuid::Uuid;

pub const OP_BOOK: &str = "appointments.book";
pub const OP_CANCEL: &str = "appointments.cancel";
pub const OP_SHOW: &str = "appointments.show";
pub const OP_LIST: &str = "appointments.list";
/// MNC-020: the grant that lifts a read or a write from "my own appointments"
/// to "the tenant's". A credential that does not carry it is confined by the
/// handlers to the rows that name its principal.
pub const OP_LIST_ALL: &str = "appointments.list.all";
pub const OP_AVAILABILITY: &str = "appointments.availability";

pub const EVENT_BOOKED: &str = "appointment.booked";
pub const EVENT_CANCELLED: &str = "appointment.cancelled";

/// Model names this module registers binding resolvers for in `route.bindings`
/// (static knowledge for tooling such as the `kelson check`
/// GRAPH-BINDING-RESOLVER gate; production registration happens in
/// `Provider::init`).
pub const REGISTERED_BINDING_MODELS: &[&str] = &["Appointment"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppointmentStatus {
    Booked,
    Cancelled,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Appointment {
    pub id: Uuid,
    pub tenant: TenantId,
    pub patient: String,
    pub slot: String,
    pub status: AppointmentStatus,
    pub version: i64,
    /// MNC-020: the principal whose records this appointment is. `None` =
    /// not yet linked (the column ships nullable precisely so the backfill
    /// can run after the constraint; a row with no owner is visible only on
    /// the tenant-wide staff read).
    #[serde(default)]
    pub principal: Option<Uuid>,
}

impl Appointment {
    /// MNC-020 ownership predicate: is this row the principal's own? An
    /// unlinked row answers `false` — it sits on the tenant-wide staff read,
    /// not with whoever asks first.
    pub fn belongs_to(&self, principal: Uuid) -> bool {
        self.principal == Some(principal)
    }
}

/// The persisted model: mirrors the `appointments` migration exactly.
pub fn appointment_model() -> ModelDef {
    ModelDef::new("Appointment", "appointments")
        .tenant_scoped()
        .field(FieldDef::new("id", FieldType::Uuid).required())
        .field(FieldDef::new("tenant_id", FieldType::Uuid).required())
        // MNC-019 (HIPAA 164.312(a)): the patient name is PHI, so the model
        // declares it encrypted at rest. The cast runs through the runtime's
        // bound sealer — a store built without one refuses the write rather
        // than storing the name in the clear.
        .field(
            FieldDef::new("patient", FieldType::Text)
                .required()
                .cast("encrypted"),
        )
        .field(FieldDef::new("slot", FieldType::Text).required())
        .field(
            FieldDef::new(
                "status",
                FieldType::Enum {
                    variants: vec!["booked".into(), "cancelled".into()],
                },
            )
            .required()
            .with_default("'booked'"),
        )
        .field(
            FieldDef::new("version", FieldType::Int64)
                .required()
                .with_default("1"),
        )
        // MNC-020: the record's owner. Nullable (the schema ships the column
        // plus its FK/index first; the backfill is a separate, dated step), so
        // an unlinked row is confined to the tenant-wide read rather than
        // pretending to belong to whoever asks.
        .field(FieldDef::new("principal_id", FieldType::Uuid))
        .field(
            FieldDef::new("created_at", FieldType::Timestamp)
                .required()
                .with_default("now()"),
        )
        .field(
            FieldDef::new("updated_at", FieldType::Timestamp)
                .required()
                .with_default("now()"),
        )
        .field(FieldDef::new("deleted_at", FieldType::Timestamp))
        .version_column("version")
}

fn status_str(status: AppointmentStatus) -> &'static str {
    match status {
        AppointmentStatus::Booked => "booked",
        AppointmentStatus::Cancelled => "cancelled",
    }
}

fn from_record(record: &Record) -> Result<Appointment, AppError> {
    let parse_uuid = |name: &str| -> Result<Uuid, AppError> {
        record
            .get(name)
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or_else(|| AppError::validation(format!("appointment record missing {name}")))
    };
    let status = match record
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or("booked")
    {
        "cancelled" => AppointmentStatus::Cancelled,
        _ => AppointmentStatus::Booked,
    };
    Ok(Appointment {
        id: parse_uuid("id")?,
        tenant: TenantId::from_uuid(parse_uuid("tenant_id")?),
        patient: record
            .get("patient")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        slot: record
            .get("slot")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        status,
        version: record.get("version").and_then(|v| v.as_i64()).unwrap_or(1),
        principal: record
            .get("principal_id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok()),
    })
}
/// Domain store over the framework [`ModelStore`] port. Every capability is
/// expressed through the portable model contract (filters, status updates,
/// tenant scope); the backend supplies the concurrency mechanism (in-memory:
/// filter scan; PostgreSQL: partial unique index).
#[derive(Clone)]
pub struct AppointmentStore {
    backend: Arc<dyn ModelStore>,
    runtime: ModelRuntime,
}

/// MNC-019 boot carrier: the PHI sealer the platform registers, derived from
/// `app.key`. [`ModuleProvider`] requires it, so a boot that has no PHI key
/// fails at boot with a named error instead of writing PHI in the clear.
#[derive(Clone)]
pub struct PhiSealer(pub Arc<dyn eghil_foundation::Sealer>);

impl PhiSealer {
    /// Derive the lane's key from the application key (`phi.v1` is the shipped
    /// label; rotating it is a re-seal project, recorded per envelope).
    pub fn from_app_key(app_key: &str) -> Self {
        Self(Arc::new(eghil_tokens::phi_sealer(
            app_key.as_bytes(),
            PHI_KEY_LABEL,
        )))
    }

    /// A key that lives only as long as the process: for a RAM-only backend or
    /// a test, where there is nothing at rest to protect across a restart.
    pub fn ephemeral() -> Self {
        Self(Arc::new(ephemeral_phi_sealer()))
    }
}

/// The PHI key label baked into the derivation (and into every envelope's
/// `key_id` when the boot seals through [`PhiSealer::from_app_key`]).
pub const PHI_KEY_LABEL: &str = "phi.v1";

/// Two v4 UUIDs (246 random bits) as a 256-bit key: enough to seal a
/// process's PHI, and it dies with the process.
fn ephemeral_phi_sealer() -> eghil_tokens::AesGcmSealer {
    let mut key = [0u8; eghil_tokens::KEY_LEN];
    key[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    key[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    eghil_tokens::AesGcmSealer::new(key)
}

impl AppointmentStore {
    /// The PHI-bearing store.
    ///
    /// MNC-019: `patient` declares `cast = "encrypted"`, so this store cannot
    /// exist without a sealer at all — the runtime refuses the write instead of
    /// putting a name on disk in the clear. This constructor binds a
    /// **process-ephemeral** key: right for a RAM-only backend (degraded boot,
    /// a test), and honest about what that means — material written through it
    /// is unreadable once the process exits. A durable boot calls
    /// [`Self::with_phi_key`] (or registers a [`PhiSealer`] service, which
    /// [`ModuleProvider`] requires).
    pub fn new(backend: Arc<dyn ModelStore>) -> Self {
        Self::with_sealer(backend, Arc::new(ephemeral_phi_sealer()))
    }

    /// The durable boot path: the 256-bit PHI master key, derived from
    /// `app.key` by `eghil_tokens::derive_phi_key(app_key, "phi.v1")`.
    pub fn with_phi_key(backend: Arc<dyn ModelStore>, key: [u8; eghil_tokens::KEY_LEN]) -> Self {
        Self::with_sealer(backend, Arc::new(eghil_tokens::AesGcmSealer::new(key)))
    }

    /// Bind an explicit sealer — the seam a key ring (`RotatingSealer`) or a
    /// host-supplied cipher comes through.
    pub fn with_sealer(
        backend: Arc<dyn ModelStore>,
        sealer: Arc<dyn eghil_foundation::Sealer>,
    ) -> Self {
        Self {
            runtime: ModelRuntime::new(appointment_model()).with_sealer(sealer),
            backend,
        }
    }

    /// An in-memory backend, for degraded boot and for tests that need to
    /// exercise the store without a database. It lives here rather than
    /// behind `cfg(test)` so the module's guest crate -- a *different*
    /// crate, which links this one as its contract -- can reach it from its
    /// own suite.
    pub fn in_memory() -> Self {
        Self::new(Arc::new(eghil_models::InMemoryModelStore::new()))
    }

    /// Storage row -> typed row: the read casts first, then the field map.
    ///
    /// MNC-019: `patient` rests in the database as an AES-256-GCM envelope, so
    /// a read that maps the storage row straight through would hand the
    /// handler base64 ciphertext and print it in a clinic report. The store
    /// owns the key, so the store owns opening it.
    fn typed(&self, record: &Record) -> Result<Appointment, AppError> {
        from_record(&self.runtime.decode_row(record)?)
    }

    /// Read one tenant-scoped appointment through the audited model runtime.
    pub fn get_audited(
        &self,
        tenant: TenantId,
        id: Uuid,
        audit: &mut dyn ReadAudit,
    ) -> Result<Appointment, AppError> {
        let record = self
            .runtime
            .get_audited(&*self.backend, id, Some(tenant), audit)?;
        self.typed(&record)
    }

    /// True when the slot already holds a BOOKED appointment in this tenant.
    ///
    /// MNC-011: the guard is the **slot**, not the (patient, slot) pair. A
    /// slot names one clinician at one instant, so its capacity is one
    /// appointment; keying the check on the patient as well let two different
    /// patients hold the same instant, which is a clinical double-booking
    /// rather than a bug. Cancelled rows do not count (the `status=booked`
    /// filter matches the schema's partial index predicate), and trashed rows
    /// are outside the default read.
    ///
    /// MNC-021: this is a read of the PHI-tagged model, so it records on
    /// `audit` like every other read here.
    pub fn has_conflict(
        &self,
        tenant: TenantId,
        slot: &str,
        audit: &mut dyn ReadAudit,
    ) -> Result<bool, AppError> {
        let page = self.runtime.list_audited(
            &*self.backend,
            Some(tenant),
            vec![
                FieldFilter::eq("status", "booked"),
                FieldFilter::eq("slot", slot),
            ],
            &[],
            // MNC-018: the probe reads the MATCH COUNT, not the rows — one
            // row is enough to answer, so the read is clamped like every
            // other list.
            Some(eghil_query::PageReq {
                page: 1,
                per_page: 1,
            }),
            audit,
        )?;
        Ok(page.total.map(|t| t > 0).unwrap_or(!page.items.is_empty()))
    }

    pub fn insert(&self, appointment: Appointment) -> Result<Appointment, AppError> {
        let mut input = Record::new();
        input.insert("id".into(), json!(appointment.id.to_string()));
        input.insert("patient".into(), json!(appointment.patient));
        input.insert("slot".into(), json!(appointment.slot));
        input.insert("status".into(), json!(status_str(appointment.status)));
        input.insert("version".into(), json!(appointment.version));
        // MNC-020: the owner travels with the row. Absent (null) rather than
        // guessed — an appointment with no linked principal stays on the
        // tenant-wide read, where the staff capability is what grants sight.
        input.insert(
            "principal_id".into(),
            match appointment.principal {
                Some(principal) => json!(principal.to_string()),
                None => serde_json::Value::Null,
            },
        );
        let stored = self
            .runtime
            .insert(&*self.backend, &input, Some(appointment.tenant))?;
        self.typed(&stored)
    }

    /// Flip a booked appointment to cancelled. NOT_FOUND when the id is
    /// unknown in this tenant; CONFLICT when it is already cancelled.
    ///
    /// MNC-021: the read that fetches the row records on `audit`; the write
    /// half is covered by the mutation trail.
    pub fn cancel(
        &self,
        tenant: TenantId,
        id: Uuid,
        expected_version: Option<i64>,
        audit: &mut dyn ReadAudit,
    ) -> Result<(Appointment, Appointment), AppError> {
        let current = self
            .runtime
            .get_audited(&*self.backend, id, Some(tenant), audit)?;
        let before = self.typed(&current)?;
        self.flip(tenant, &before, expected_version)
    }

    /// MNC-020: cancel **only an appointment of your own**. A row that belongs
    /// to someone else answers exactly what an unknown id answers (NOT_FOUND),
    /// so the confined write never confirms that a neighbour's booking exists.
    ///
    /// MNC-021: one audited read serves both the ownership check and the
    /// flip — the record names the row once, not twice.
    pub fn cancel_owned(
        &self,
        tenant: TenantId,
        id: Uuid,
        principal: Uuid,
        expected_version: Option<i64>,
        audit: &mut dyn ReadAudit,
    ) -> Result<(Appointment, Appointment), AppError> {
        let current = self
            .runtime
            .get_audited(&*self.backend, id, Some(tenant), audit)?;
        let before = self.typed(&current)?;
        if !before.belongs_to(principal) {
            return Err(AppError::new(
                codes::NOT_FOUND,
                ErrorCategory::NotFound,
                Severity::Low,
                Retryability::NotRetryable,
                format!("appointment {id} not found"),
            ));
        }
        self.flip(tenant, &before, expected_version)
    }

    /// Shared tail of both cancels: the fetched row is re-checked and flipped.
    fn flip(
        &self,
        tenant: TenantId,
        before: &Appointment,
        expected_version: Option<i64>,
    ) -> Result<(Appointment, Appointment), AppError> {
        if before.status == AppointmentStatus::Cancelled {
            if expected_version.is_some_and(|expected| expected != before.version) {
                return Err(AppError::new(
                    codes::PRECONDITION_FAILED,
                    ErrorCategory::Conflict,
                    Severity::Low,
                    Retryability::NotRetryable,
                    format!(
                        "appointment {} no longer matches the supplied If-Match revision",
                        before.id
                    ),
                ));
            }
            return Err(AppError::new(
                codes::CONFLICT,
                ErrorCategory::Conflict,
                Severity::Low,
                Retryability::NotRetryable,
                format!("appointment {} is already cancelled", before.id),
            ));
        }
        let mut changes = Record::new();
        changes.insert("status".into(), json!("cancelled"));
        // ModelRuntime owns revision advancement for versioned models. Do not
        // let a handler compute or overwrite the concurrency token.
        let stored = match expected_version {
            Some(expected) => self.runtime.update_if_version(
                &*self.backend,
                before.id,
                Some(tenant),
                expected,
                &changes,
            )?,
            None => self
                .runtime
                .update(&*self.backend, before.id, Some(tenant), &changes)?,
        };
        Ok((before.clone(), self.typed(&stored)?))
    }

    /// MNC-018: the tenant's appointments, CLAMPED to one page.
    ///
    /// The old shape listed every row of the tenant — a hospital table that
    /// grows with every booking, materialized in memory on each read. The
    /// clamp is the framework's default page (`PageReq::default()`), and a
    /// caller that wants a specific window asks for it by name
    /// ([`Self::list_paged`]).
    ///
    /// MNC-021: the read records on `audit`.
    pub fn list(
        &self,
        tenant: TenantId,
        audit: &mut dyn ReadAudit,
    ) -> Result<Vec<Appointment>, AppError> {
        let page = self.runtime.list_audited(
            &*self.backend,
            Some(tenant),
            vec![],
            &[],
            Some(eghil_query::PageReq::default()),
            audit,
        )?;
        page.items.iter().map(|row| self.typed(row)).collect()
    }

    /// MNC-018: how many appointments the tenant holds — a COUNT, not a
    /// materialized list. The SQL backends count in the database; the
    /// in-memory store counts the matched rows before it truncates the page.
    ///
    /// MNC-021: a count is still a read of the PHI-tagged model; it records
    /// the rows it actually returned (at most one).
    pub fn count(&self, tenant: TenantId, audit: &mut dyn ReadAudit) -> Result<usize, AppError> {
        let page = self.runtime.list_audited(
            &*self.backend,
            Some(tenant),
            vec![],
            &[],
            Some(eghil_query::PageReq {
                page: 1,
                per_page: 1,
            }),
            audit,
        )?;
        Ok(page.total.map(|t| t as usize).unwrap_or(page.items.len()))
    }

    /// Wave 1 model binding support: tenant-scoped find for the route
    /// binding resolver. `Ok(None)` = miss (the edge maps it to a 404).
    ///
    /// MNC-019: the bound row is handed to a handler or a view as a WIRE
    /// record, so it comes back with the read casts applied — an unopened
    /// `patient` would print base64 ciphertext on a page.
    pub fn find_for_binding(
        &self,
        tenant: Option<TenantId>,
        id: Uuid,
        audit: &mut dyn ReadAudit,
    ) -> Result<Option<Record>, AppError> {
        self.runtime
            .find_audited(&*self.backend, id, tenant, audit)?
            .map(|record| self.runtime.decode_row(&record))
            .transpose()
    }

    /// Wave 3 Phase 6: trashed-aware binding find (`with_trashed` route
    /// bindings) — surfaces soft-deleted appointments too.
    pub fn find_for_binding_trashed(
        &self,
        tenant: Option<TenantId>,
        id: Uuid,
        audit: &mut dyn ReadAudit,
    ) -> Result<Option<Record>, AppError> {
        self.runtime
            .find_trashed_audited(&*self.backend, id, tenant, audit)?
            .map(|record| self.runtime.decode_row(&record))
            .transpose()
    }

    /// Wave 1 pagination reference: one page of the tenant's appointments.
    pub fn list_paged(
        &self,
        tenant: TenantId,
        page: eghil_query::PageReq,
        audit: &mut dyn ReadAudit,
    ) -> Result<eghil_query::Page<Appointment>, AppError> {
        let page = page.validate()?;
        let result = self.runtime.list_audited(
            &*self.backend,
            Some(tenant),
            vec![],
            &[],
            Some(page),
            audit,
        )?;
        self.page_of(result, page)
    }

    /// MNC-020 (minimum necessary): the appointments **belonging to one
    /// principal** inside the tenant. This is the read a patient gets; the
    /// tenant-wide [`Self::list`] is the staff read. A row whose owner is not
    /// linked never matches, so an unlinked appointment is never handed to the
    /// first person who asks for it.
    pub fn list_owned(
        &self,
        tenant: TenantId,
        principal: Uuid,
        audit: &mut dyn ReadAudit,
    ) -> Result<Vec<Appointment>, AppError> {
        let page = self.runtime.list_audited(
            &*self.backend,
            Some(tenant),
            vec![FieldFilter::eq("principal_id", principal.to_string())],
            &[],
            Some(eghil_query::PageReq::default()),
            audit,
        )?;
        page.items.iter().map(|row| self.typed(row)).collect()
    }

    /// The paged twin of [`Self::list_owned`].
    pub fn list_paged_owned(
        &self,
        tenant: TenantId,
        principal: Uuid,
        page: eghil_query::PageReq,
        audit: &mut dyn ReadAudit,
    ) -> Result<eghil_query::Page<Appointment>, AppError> {
        let page = page.validate()?;
        let result = self.runtime.list_audited(
            &*self.backend,
            Some(tenant),
            vec![FieldFilter::eq("principal_id", principal.to_string())],
            &[],
            Some(page),
            audit,
        )?;
        self.page_of(result, page)
    }

    /// Shared tail of the two paged reads: rebuild the page envelope the
    /// caller asked for around the projected rows.
    fn page_of(
        &self,
        result: eghil_query::Page<Record>,
        page: eghil_query::PageReq,
    ) -> Result<eghil_query::Page<Appointment>, AppError> {
        let items = result
            .items
            .iter()
            .map(|row| self.typed(row))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(eghil_query::Page::new(
            items,
            page.page,
            page.per_page,
            result.total,
        ))
    }
}

/// Wave 1 model binding reference: resolves `{id}` path parameters to an
/// `Appointment` record (tenant-scoped). Registered in the well-known
/// `route.bindings` service by the module provider; the HTTP edge injects the
/// record as `_bindings.id` and maps misses/cross-tenant lookups to 404.
pub struct AppointmentBindingResolver {
    store: Arc<AppointmentStore>,
}

impl AppointmentBindingResolver {
    pub fn new(store: Arc<AppointmentStore>) -> Self {
        Self { store }
    }
}

impl eghil_models::RouteBindingResolver for AppointmentBindingResolver {
    fn model(&self) -> &str {
        "Appointment"
    }

    /// MNC-021 named residual: binding resolution runs at the HTTP edge,
    /// before any engine request exists, so there is no execution unit to
    /// carry a read record. The `UnauditedReads` sink is the explicit marker
    /// of that gap; the demo's edge-level read audit belongs to the
    /// read-model path, not here.
    fn resolve(&self, tenant: Option<TenantId>, id: Uuid) -> Result<Option<Record>, AppError> {
        self.store.find_for_binding(tenant, id, &mut UnauditedReads)
    }

    /// Wave 3 Phase 6: `with_trashed` bindings resolve soft-deleted
    /// appointments (the default trait impl would fail closed).
    fn resolve_trashed(
        &self,
        tenant: Option<TenantId>,
        id: Uuid,
    ) -> Result<Option<Record>, AppError> {
        self.store
            .find_for_binding_trashed(tenant, id, &mut UnauditedReads)
    }
}

/// Wave 6 P6: `appointment.booked` — the producer notification the book
/// handler dispatches on the Database channel (the caller's inbox row).
/// Mail/SMS text resolves `notifications.appointment_booked` through the
/// hub catalog with `{patient}`/`{slot}` interpolated from the payload
/// scalars; the payload also carries the dispatch locale so readers see
/// which language the row was produced in. `template()` stays `None`: no
/// view file ships yet, so mail stays text-only instead of failing closed
/// on a missing view once a view port is wired.
#[derive(Debug, Clone)]
pub struct AppointmentBooked {
    pub patient: String,
    pub slot: String,
    pub locale: Option<String>,
}

impl NotificationDef for AppointmentBooked {
    fn type_key(&self) -> &str {
        EVENT_BOOKED
    }

    fn to_mail(&self) -> Mailable {
        Mailable {
            to: Vec::new(),
            cc: Vec::new(),
            bcc: Vec::new(),
            from: None,
            reply_to: None,
            subject: "notifications.appointment_booked".into(),
            text: Some("notifications.appointment_booked".into()),
            html: None,
            headers: Vec::new(),
            attachments: Vec::new(),
        }
    }

    fn to_sms(&self) -> String {
        "notifications.appointment_booked".into()
    }

    fn to_push(&self) -> serde_json::Value {
        json!({})
    }

    fn to_database(&self) -> serde_json::Value {
        json!({ "patient": self.patient, "slot": self.slot, "locale": self.locale })
    }

    fn template(&self) -> Option<String> {
        None
    }
}

/// Wave 6 P6: `appointment.cancelled` — the cancel handler's producer
/// notification (same posture as [`AppointmentBooked`], keyed
/// `notifications.appointment_cancelled`).
#[derive(Debug, Clone)]
pub struct AppointmentCancelled {
    pub patient: String,
    pub slot: String,
    pub locale: Option<String>,
}

impl NotificationDef for AppointmentCancelled {
    fn type_key(&self) -> &str {
        EVENT_CANCELLED
    }

    fn to_mail(&self) -> Mailable {
        Mailable {
            to: Vec::new(),
            cc: Vec::new(),
            bcc: Vec::new(),
            from: None,
            reply_to: None,
            subject: "notifications.appointment_cancelled".into(),
            text: Some("notifications.appointment_cancelled".into()),
            html: None,
            headers: Vec::new(),
            attachments: Vec::new(),
        }
    }

    fn to_sms(&self) -> String {
        "notifications.appointment_cancelled".into()
    }

    fn to_push(&self) -> serde_json::Value {
        json!({})
    }

    fn to_database(&self) -> serde_json::Value {
        json!({ "patient": self.patient, "slot": self.slot, "locale": self.locale })
    }

    fn template(&self) -> Option<String> {
        None
    }
}

/// Module provider: binds the domain store to the framework ModelStore port
/// (registered by the Platform phase) and registers the handler bundle.
/// Tracks the module's lifecycle state (Discovered -> Validated -> Registered
/// -> Initialized -> Ready -> Degraded/Disabled).
pub struct ModuleProvider {
    state: Mutex<ModuleState>,
}

impl ModuleProvider {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(ModuleState::Discovered),
        }
    }

    pub fn state(&self) -> ModuleState {
        *self.state.lock().unwrap()
    }

    #[allow(dead_code)]
    fn set_state(&self, state: ModuleState) {
        *self.state.lock().unwrap() = state;
    }

    #[allow(dead_code)]
    fn transition_to_validated(&self) {
        *self.state.lock().unwrap() = ModuleState::Validated;
    }

    #[allow(dead_code)]
    fn transition_to_registered(&self) {
        *self.state.lock().unwrap() = ModuleState::Registered;
    }

    #[allow(dead_code)]
    fn transition_to_ready(&self) {
        *self.state.lock().unwrap() = ModuleState::Ready;
    }
}

impl Default for ModuleProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl Provider for ModuleProvider {
    fn name(&self) -> &str {
        "module.appointments"
    }
    fn phase(&self) -> Phase {
        Phase::Modules
    }
    fn init(&self, registry: &mut ServiceRegistry) -> Result<(), BootError> {
        let backend = registry.get::<ModelStoreRef>()?;
        // MNC-019: the PHI lane is a boot requirement, not a field default. A
        // host that reaches the module phase without a sealer cannot write a
        // patient name at all, so the boot says so here — the alternative is a
        // silent plaintext column behind a model that claims to seal it.
        let phi = registry.get::<PhiSealer>()?;
        let store = Arc::new(AppointmentStore::with_sealer(
            backend.0.clone(),
            phi.0.clone(),
        ));
        registry.insert("module.appointments.store", store.clone())?;
        // Wave 1 model binding reference: register the Appointment resolver in
        // the route.bindings service when the platform provides one. Its
        // absence is tolerated so older hosts (and the ModelStore-only boot
        // failure test) are unaffected.
        if let Ok(bindings) = registry.get::<eghil_models::RouteBindingsRef>() {
            bindings
                .0
                .register(Arc::new(AppointmentBindingResolver::new(store.clone())));
        }
        // Wave 4 Phase 4: model.probes — register the Appointment row probe
        // for the `unique`/`exists` validation rules when the platform
        // provides the registry (same tolerance posture as route.bindings).
        if let Ok(probes) = registry.get::<eghil_models::ProbeRegistryRef>() {
            probes.0.register(Arc::new(eghil_models::StoreProbe::new(
                appointment_model(),
                backend.0.clone(),
            )));
        }
        Ok(())
    }
}
