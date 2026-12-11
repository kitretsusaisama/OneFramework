//! # Eghil Multi-Tenant SaaS Reference Application: Clinic Management System (P7.3).
//!
//! A complete reference SaaS application exercising:
//! - Multi-tenant isolation with TenantId scoping.
//! - Role-based authorization (`Owner`, `Doctor`, `Patient`).
//! - Appointment aggregate with state machine (`Scheduled -> Confirmed -> Completed`).
//! - Pennant feature flags per clinic (e.g., `telehealth_enabled`).
//! - Realtime broadcasting of schedule updates (`eghil-realtime`).
//! - Full-text search over medical notes and patients.
//! - Embedded AI scheduling assistant tool-calls within tenant scope (SDK-008).

use adapters::messaging::outbox::{InMemoryOutboxStore, OutboxRecord};
use application::outbox::{OutboxSink, TransactionalOutboxCoordinator, UnitOfWorkContext};
use eghil_feature_flags::{evaluate, FlagDefinition, FlagInput, FlagState, RolloutStage};
use eghil_framework::{AppError, PrincipalId, TenantId};
use eghil_realtime::BroadcastHub;
pub use eghil_views::{
    attr_escape, html_escape, ActionRegistry, FieldKind, FieldSchema, MvvcAction, MvvcActionResult,
    ViewError, ViewModel,
};
use kernel::domain::{AggregateRoot, DomainEvent, Entity, EventBuffer, GenericDomainEvent};
use platform_services::events::{ConsumerInbox, ConsumerOutcome};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, RwLock};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClinicRole {
    Owner,
    Doctor,
    Patient,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClinicUser {
    pub id: Uuid,
    pub tenant_id: TenantId,
    pub name: String,
    pub email: String,
    pub role: ClinicRole,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppointmentState {
    Scheduled,
    Confirmed,
    Completed,
    Cancelled,
}

fn default_generation_seq() -> u64 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Appointment {
    pub id: Uuid,
    pub tenant_id: TenantId,
    pub patient_id: Uuid,
    pub patient_name: String,
    pub doctor_id: Uuid,
    pub service: String,
    pub notes: String,
    pub state: AppointmentState,
    pub scheduled_at: OffsetDateTime,
    #[serde(default = "default_generation_seq")]
    pub generation_seq: u64,
}

impl Appointment {
    pub fn confirm(&mut self) -> Result<(), AppError> {
        if self.state != AppointmentState::Scheduled {
            return Err(AppError::conflict(format!(
                "Cannot confirm appointment in state '{:?}'",
                self.state
            )));
        }
        self.state = AppointmentState::Confirmed;
        Ok(())
    }

    pub fn complete(&mut self) -> Result<(), AppError> {
        if self.state != AppointmentState::Confirmed {
            return Err(AppError::conflict(format!(
                "Cannot complete appointment in state '{:?}' (must be Confirmed)",
                self.state
            )));
        }
        self.state = AppointmentState::Completed;
        Ok(())
    }

    pub fn cancel(&mut self) -> Result<(), AppError> {
        if self.state == AppointmentState::Completed {
            return Err(AppError::conflict("Cannot cancel a completed appointment"));
        }
        self.state = AppointmentState::Cancelled;
        Ok(())
    }
}

/// Rich DDD Aggregate Root wrapping Appointment and staged domain event buffer (P4.1).
pub struct AppointmentAggregate {
    pub appt: Appointment,
    pub version: u64,
    pub buffer: EventBuffer,
}

impl AppointmentAggregate {
    pub fn new(appt: Appointment) -> Self {
        Self {
            appt,
            version: 1,
            buffer: EventBuffer::new(),
        }
    }

    pub fn record_event(&mut self, event: GenericDomainEvent) {
        self.buffer.record(event);
    }
}

impl Entity for AppointmentAggregate {
    type Id = Uuid;
    fn id(&self) -> &Self::Id {
        &self.appt.id
    }
}

impl AggregateRoot for AppointmentAggregate {
    fn version(&self) -> u64 {
        self.version
    }

    fn pending_events(&self) -> &[Box<dyn DomainEvent>] {
        self.buffer.events()
    }

    fn clear_events(&mut self) {
        self.buffer.clear();
    }

    fn stage_events(&mut self, batch_id: Uuid) -> Result<(), AppError> {
        self.buffer.stage(batch_id)
    }

    fn acknowledge_events(&mut self, batch_id: Uuid) {
        let _ = self.buffer.acknowledge(batch_id);
    }

    fn retain_events(&mut self, batch_id: Uuid) {
        self.buffer.retain(batch_id);
    }
}

/// Simulated PostgreSQL Storage with Row-Level Security (RLS) enforcement and durable transactional outbox/inbox.
pub struct ClinicDatabase {
    users: RwLock<HashMap<Uuid, ClinicUser>>,
    appointments: RwLock<HashMap<Uuid, Appointment>>,
    outbox: Mutex<Vec<(TenantId, String, serde_json::Value)>>,
    revoked_memberships: RwLock<HashSet<(TenantId, Uuid)>>,
    pub outbox_store: Arc<InMemoryOutboxStore>,
    pub inbox: Arc<ConsumerInbox>,
    audit_log: Mutex<Vec<(Uuid, String, String)>>,
}

impl Default for ClinicDatabase {
    fn default() -> Self {
        Self {
            users: RwLock::new(HashMap::new()),
            appointments: RwLock::new(HashMap::new()),
            outbox: Mutex::new(Vec::new()),
            revoked_memberships: RwLock::new(HashSet::new()),
            outbox_store: Arc::new(InMemoryOutboxStore::new()),
            inbox: Arc::new(ConsumerInbox::new()),
            audit_log: Mutex::new(Vec::new()),
        }
    }
}

impl ClinicDatabase {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin_session(&self) -> ClinicTxSession<'_> {
        ClinicTxSession::new(self)
    }

    pub fn record_audit_log(&self, event_id: Uuid, event_name: &str, details: &str) {
        self.audit_log.lock().unwrap().push((
            event_id,
            event_name.to_string(),
            details.to_string(),
        ));
    }

    pub fn audit_log_count(&self) -> usize {
        self.audit_log.lock().unwrap().len()
    }

    pub fn audit_logs(&self) -> Vec<(Uuid, String, String)> {
        self.audit_log.lock().unwrap().clone()
    }

    pub fn insert_user(&self, user: ClinicUser) {
        self.users.write().unwrap().insert(user.id, user);
    }

    pub fn get_user(&self, user_id: Uuid) -> Option<ClinicUser> {
        self.users.read().unwrap().get(&user_id).cloned()
    }

    pub fn revoke_membership(&self, tenant: TenantId, user_id: Uuid) {
        self.revoked_memberships
            .write()
            .unwrap()
            .insert((tenant, user_id));
    }

    pub fn is_revoked(&self, tenant: TenantId, user_id: Uuid) -> bool {
        self.revoked_memberships
            .read()
            .unwrap()
            .contains(&(tenant, user_id))
    }

    pub fn insert_appointment(&self, appt: Appointment) -> Result<(), AppError> {
        self.appointments.write().unwrap().insert(appt.id, appt);
        Ok(())
    }

    pub fn update_appointment(&self, appt: Appointment) -> Result<(), AppError> {
        self.appointments.write().unwrap().insert(appt.id, appt);
        Ok(())
    }

    pub fn get_appointment(
        &self,
        tenant: TenantId,
        appt_id: Uuid,
    ) -> Result<Option<Appointment>, AppError> {
        let guard = self.appointments.read().unwrap();
        match guard.get(&appt_id) {
            Some(appt) => {
                // RLS Check: Tenant ID must match connection context
                if appt.tenant_id != tenant {
                    return Err(AppError::denied(
                        "RLS Violation: Cross-tenant appointment access blocked",
                    ));
                }
                Ok(Some(appt.clone()))
            }
            None => Ok(None),
        }
    }

    pub fn list_appointments(&self, tenant: TenantId) -> Vec<Appointment> {
        let guard = self.appointments.read().unwrap();
        guard
            .values()
            .filter(|a| a.tenant_id == tenant)
            .cloned()
            .collect()
    }

    pub fn record_outbox(&self, tenant: TenantId, event_name: &str, payload: serde_json::Value) {
        self.outbox
            .lock()
            .unwrap()
            .push((tenant, event_name.to_string(), payload));
    }

    pub fn outbox_count(&self) -> usize {
        self.outbox.lock().unwrap().len()
    }

    /// Full-text search simulation across patient names, service, and medical notes within tenant.
    pub fn search(&self, tenant: TenantId, query: &str) -> Vec<Appointment> {
        let q = query.to_lowercase();
        let guard = self.appointments.read().unwrap();
        guard
            .values()
            .filter(|a| {
                a.tenant_id == tenant
                    && (a.patient_name.to_lowercase().contains(&q)
                        || a.service.to_lowercase().contains(&q)
                        || a.notes.to_lowercase().contains(&q))
            })
            .cloned()
            .collect()
    }
}

/// Transactional unit-of-work session coordinating aggregate state and durable outbox writes (P4.2).
pub struct ClinicTxSession<'a> {
    db: &'a ClinicDatabase,
    staged_appointments: Vec<Appointment>,
    staged_outbox: Vec<OutboxRecord>,
}

impl<'a> ClinicTxSession<'a> {
    pub fn new(db: &'a ClinicDatabase) -> Self {
        Self {
            db,
            staged_appointments: Vec::new(),
            staged_outbox: Vec::new(),
        }
    }

    pub fn save_appointment(&mut self, appt: Appointment) -> Result<(), AppError> {
        self.staged_appointments.push(appt);
        Ok(())
    }
}

impl<'a> OutboxSink for ClinicTxSession<'a> {
    fn append_outbox_event(
        &mut self,
        event_id: Uuid,
        event_type: &str,
        tenant_id: Option<String>,
        aggregate_type: Option<&str>,
        aggregate_id: Option<&str>,
        aggregate_version: Option<u64>,
        payload: Vec<u8>,
    ) -> Result<(), AppError> {
        let idempotency_key = format!(
            "{}:{}:{}",
            tenant_id.as_deref().unwrap_or("none"),
            aggregate_id.unwrap_or("none"),
            event_id
        );
        let payload_json: serde_json::Value =
            serde_json::from_slice(&payload).unwrap_or_else(|_| {
                serde_json::Value::String(String::from_utf8_lossy(&payload).into_owned())
            });

        let now_epoch_ms = OffsetDateTime::now_utc().unix_timestamp() as u64 * 1000;
        let mut record = OutboxRecord::new(
            idempotency_key,
            tenant_id,
            event_type,
            payload_json,
            now_epoch_ms,
        );
        record.id = event_id;
        if let (Some(at), Some(aid), Some(v)) = (aggregate_type, aggregate_id, aggregate_version) {
            record = record.with_aggregate(at, aid, v, 1);
        }
        self.staged_outbox.push(record);
        Ok(())
    }
}

impl<'a> UnitOfWorkContext for ClinicTxSession<'a> {
    fn commit_transaction(&mut self) -> Result<(), AppError> {
        for appt in self.staged_appointments.drain(..) {
            self.db.insert_appointment(appt)?;
        }
        for record in self.staged_outbox.drain(..) {
            let tenant = record
                .tenant_id
                .as_deref()
                .and_then(|t| Uuid::parse_str(t).ok())
                .map(TenantId::from_uuid)
                .unwrap_or_else(|| TenantId::from_uuid(Uuid::nil()));
            self.db
                .record_outbox(tenant, &record.event_type, record.payload.clone());
            self.db
                .outbox_store
                .enqueue_record(record)
                .map_err(|e| AppError::conflict(e.to_string()))?;
        }
        Ok(())
    }

    fn rollback_transaction(&mut self) -> Result<(), AppError> {
        self.staged_appointments.clear();
        self.staged_outbox.clear();
        Ok(())
    }
}

/// Clinic Application Service coordinating business logic, security, feature flags, realtime events, and no-rebuild generations.
#[derive(Clone)]
pub struct ClinicService {
    pub db: Arc<ClinicDatabase>,
    pub realtime: Arc<BroadcastHub>,
    flag_def: FlagDefinition,
    flag_states: Arc<RwLock<HashMap<String, FlagState>>>,
    pub generation_registry: Arc<runtime::generation::GenerationRegistry>,
    pub resource_topology: Arc<RwLock<build::graph::ResourceTopologySnapshot>>,
}

impl ClinicService {
    pub fn new() -> Self {
        let flag_def = FlagDefinition {
            name: "telehealth_enabled".to_string(),
            description: "Enables virtual video consultations for clinic".to_string(),
            default_stage: RolloutStage::Disabled,
            rules: Vec::new(),
        };

        let mut flag_states = HashMap::new();
        flag_states.insert(
            "telehealth_enabled".to_string(),
            FlagState {
                name: "telehealth_enabled".to_string(),
                stage: RolloutStage::Disabled,
                tenant_stages: Vec::new(),
            },
        );

        let generation_registry = Arc::new(runtime::generation::GenerationRegistry::new(
            "clinic-gen-v1",
        ));
        let mut initial_topology = build::graph::ResourceTopologySnapshot::new();
        initial_topology
            .add_resource(kernel::lifecycle::DynamicResourceEnvelope::new(
                "clinic_config",
                kernel::lifecycle::DynamicResourceKind::Configuration,
                kernel::lifecycle::TrustTier::D0TypedData,
                kernel::lifecycle::ResourceScope::Platform,
                kernel::version::SemVer::new(1, 0, 0),
                1,
                kernel::digest::ContentDigest::of_bytes(b"clinic_config_v1"),
                kernel::identity::ActorId::new(),
            ))
            .unwrap();
        initial_topology
            .add_resource(
                kernel::lifecycle::DynamicResourceEnvelope::new(
                    "appointment_route",
                    kernel::lifecycle::DynamicResourceKind::RouteManifest,
                    kernel::lifecycle::TrustTier::D0TypedData,
                    kernel::lifecycle::ResourceScope::Platform,
                    kernel::version::SemVer::new(1, 0, 0),
                    1,
                    kernel::digest::ContentDigest::of_bytes(b"route:appointments:book"),
                    kernel::identity::ActorId::new(),
                )
                .with_dependency(kernel::lifecycle::ResourceDependency {
                    name: "clinic_config".to_string(),
                    kind: kernel::lifecycle::DynamicResourceKind::Configuration,
                    version_req: ">=1.0.0".to_string(),
                    required: true,
                }),
            )
            .unwrap();

        Self {
            db: Arc::new(ClinicDatabase::new()),
            realtime: Arc::new(BroadcastHub::new()),
            flag_def,
            flag_states: Arc::new(RwLock::new(flag_states)),
            generation_registry,
            resource_topology: Arc::new(RwLock::new(initial_topology)),
        }
    }

    pub fn register_user(
        &self,
        tenant_id: TenantId,
        name: &str,
        email: &str,
        role: ClinicRole,
    ) -> ClinicUser {
        let user = ClinicUser {
            id: Uuid::new_v4(),
            tenant_id,
            name: name.to_string(),
            email: email.to_string(),
            role,
        };
        self.db.insert_user(user.clone());
        user
    }

    pub fn is_telehealth_enabled(&self, tenant_id: TenantId) -> bool {
        let guard = self.flag_states.read().unwrap();
        let state = guard.get("telehealth_enabled");
        let capabilities = BTreeSet::new();
        let foundation_tenant =
            eghil_framework::eghil_foundation::TenantId::from_uuid(*tenant_id.as_uuid());
        let flag_input = FlagInput {
            environment: "production",
            tenant: Some(foundation_tenant),
            region: Some("us-east-1"),
            capabilities: &capabilities,
            actor: PrincipalId::new(),
            internal_actor: false,
        };
        evaluate(&self.flag_def, state, &flag_input)
    }

    pub fn enable_telehealth_for_tenant(&self, tenant_id: TenantId) {
        let mut guard = self.flag_states.write().unwrap();
        if let Some(state) = guard.get_mut("telehealth_enabled") {
            let foundation_tenant =
                eghil_framework::eghil_foundation::TenantId::from_uuid(*tenant_id.as_uuid());
            state.tenant_stages.retain(|(t, _)| *t != foundation_tenant);
            state
                .tenant_stages
                .push((foundation_tenant, RolloutStage::Percent100));
        }
    }

    /// Evolve the clinic runtime by adding/updating a dynamic resource without rebuilding the binary (P5.1 - P5.6).
    pub fn evolve_runtime(
        &self,
        new_resource: kernel::lifecycle::DynamicResourceEnvelope,
    ) -> Result<build::planner::DeltaPlan, AppError> {
        let mut topology = self.resource_topology.write().unwrap();
        let base_snapshot = topology.clone();
        topology
            .add_resource(new_resource)
            .map_err(|e| AppError::conflict(format!("Resource error: {e}")))?;

        let plan = build::planner::DeltaEngine::plan(&base_snapshot, &topology)
            .map_err(|e| AppError::conflict(format!("Delta engine error: {e}")))?;

        // Promote generation in GenerationRegistry (P5.4)
        let next_seq = self.generation_registry.current_sequence() + 1;
        let gen_id = format!("clinic-gen-v{}", next_seq);
        let generation = runtime::generation::Generation::new(next_seq, gen_id);
        self.generation_registry
            .promote_generation(generation)
            .map_err(|e| AppError::conflict(format!("Generation promotion error: {e}")))?;

        Ok(plan)
    }

    pub fn book_appointment(
        &self,
        tenant_id: TenantId,
        patient_id: Uuid,
        patient_name: &str,
        doctor_id: Uuid,
        service: &str,
        notes: &str,
        scheduled_at: OffsetDateTime,
    ) -> Result<Appointment, AppError> {
        // Pin request to active runtime generation (Release Blocker 2 / P5.4)
        let lease = self.generation_registry.acquire_lease();
        let appt = Appointment {
            id: Uuid::new_v4(),
            tenant_id,
            patient_id,
            patient_name: patient_name.to_string(),
            doctor_id,
            service: service.to_string(),
            notes: notes.to_string(),
            state: AppointmentState::Scheduled,
            scheduled_at,
            generation_seq: lease.sequence(),
        };

        // Construct AggregateRoot and record DomainEvent into staged buffer (P4.1)
        let mut agg = AppointmentAggregate::new(appt.clone());
        let event_payload = serde_json::json!({
            "appointment_id": appt.id,
            "patient_name": appt.patient_name,
            "scheduled_at": appt.scheduled_at.unix_timestamp()
        });
        let payload_bytes =
            serde_json::to_vec(&event_payload).map_err(|e| AppError::internal(e.to_string()))?;

        let kernel_tenant = kernel::identity::TenantId::from_uuid(*tenant_id.as_uuid());
        let domain_event = GenericDomainEvent::new(
            "appointment.booked",
            OffsetDateTime::now_utc().unix_timestamp(),
            Some(kernel_tenant),
            payload_bytes,
        )
        .with_aggregate("Appointment", appt.id.to_string(), 1, 1);
        agg.record_event(domain_event);

        // Persist appointment atomically with Outbox record via Unit of Work (P4.2)
        let mut session = self.db.begin_session();
        TransactionalOutboxCoordinator::persist_with_outbox(&mut agg, &mut session, |a, s| {
            s.save_appointment(a.appt.clone())
        })?;

        // Broadcast realtime update on tenant channel
        let channel = format!("tenant:{tenant_id}:appointments");
        self.realtime.publish_value(
            &channel,
            "appointment.created",
            serde_json::json!({
                "id": appt.id,
                "state": "Scheduled",
                "service": appt.service
            }),
            OffsetDateTime::now_utc(),
        );

        Ok(appt)
    }

    /// Pumps and dispatches pending outbox records with lease fencing and consumer inbox deduplication (P4.3-P4.7).
    pub async fn pump_and_dispatch_outbox(
        &self,
        worker_id: &str,
        limit: usize,
        now_epoch_ms: u64,
    ) -> Result<usize, AppError> {
        let records = self
            .db
            .outbox_store
            .claim_batch(worker_id, 30_000, limit, None, now_epoch_ms)
            .map_err(|e| AppError::internal(e.to_string()))?;

        let mut processed_count = 0;
        for record in records {
            let lease_token = record
                .lease_token
                .ok_or_else(|| AppError::internal("Claimed record missing lease token"))?;

            let db_clone = self.db.clone();
            let event_id = record.id;
            let event_type = record.event_type.clone();
            let payload_str = record.payload.to_string();

            let outcome = self
                .db
                .inbox
                .execute_idempotent("appointment_audit_consumer", event_id, || async {
                    db_clone.record_audit_log(event_id, &event_type, &payload_str);
                    Ok(())
                })
                .await?;

            self.db
                .outbox_store
                .mark_published_fenced(record.id, worker_id, lease_token, now_epoch_ms)
                .map_err(|e| AppError::internal(e.to_string()))?;

            if outcome == ConsumerOutcome::Processed {
                processed_count += 1;
            }
        }

        Ok(processed_count)
    }

    pub fn confirm_appointment(
        &self,
        tenant_id: TenantId,
        appt_id: Uuid,
    ) -> Result<Appointment, AppError> {
        let mut appt = self
            .db
            .get_appointment(tenant_id, appt_id)?
            .ok_or_else(|| AppError::not_found("Appointment not found"))?;

        appt.confirm()?;
        self.db.update_appointment(appt.clone())?;

        // Realtime broadcast
        let channel = format!("tenant:{tenant_id}:appointments");
        self.realtime.publish_value(
            &channel,
            "appointment.confirmed",
            serde_json::json!({ "id": appt.id, "state": "Confirmed" }),
            OffsetDateTime::now_utc(),
        );

        Ok(appt)
    }

    pub fn complete_appointment(
        &self,
        tenant_id: TenantId,
        appt_id: Uuid,
    ) -> Result<Appointment, AppError> {
        let mut appt = self
            .db
            .get_appointment(tenant_id, appt_id)?
            .ok_or_else(|| AppError::not_found("Appointment not found"))?;

        appt.complete()?;
        self.db.update_appointment(appt.clone())?;

        // Realtime broadcast
        let channel = format!("tenant:{tenant_id}:appointments");
        self.realtime.publish_value(
            &channel,
            "appointment.completed",
            serde_json::json!({ "id": appt.id, "state": "Completed" }),
            OffsetDateTime::now_utc(),
        );

        Ok(appt)
    }
}

impl Default for ClinicService {
    fn default() -> Self {
        Self::new()
    }
}

/// Embedded AI Scheduling Assistant executing tool calls bounded by tenant context (SDK-008).
pub struct AiSchedulingAssistant {
    service: ClinicService,
}

impl AiSchedulingAssistant {
    pub fn new(service: ClinicService) -> Self {
        Self { service }
    }

    /// Process a natural language scheduling request under strict tenant authorization.
    pub fn process_scheduling_intent(
        &self,
        tenant_id: TenantId,
        patient: &ClinicUser,
        doctor: &ClinicUser,
        service: &str,
        notes: &str,
    ) -> Result<Appointment, AppError> {
        // Enforce tenant boundary: assistant cannot schedule across tenants
        if patient.tenant_id != tenant_id || doctor.tenant_id != tenant_id {
            return Err(AppError::denied(
                "AI Agent Boundary Violation: Cannot schedule appointment across tenant boundaries",
            ));
        }

        let scheduled_at = OffsetDateTime::now_utc() + time::Duration::days(1);
        self.service.book_appointment(
            tenant_id,
            patient.id,
            &patient.name,
            doctor.id,
            service,
            notes,
            scheduled_at,
        )
    }
}

// ---------------------------------------------------------------------------
// P3: Unified Domain Core & Cross-Presentation Integration
// ---------------------------------------------------------------------------

pub struct AppointmentPolicy;

impl AppointmentPolicy {
    pub fn authorize_booking(
        db: &ClinicDatabase,
        tenant_id: TenantId,
        actor_id: Uuid,
    ) -> Result<ClinicRole, AppError> {
        if db.is_revoked(tenant_id, actor_id) {
            return Err(AppError::denied("Membership revoked for tenant"));
        }
        let user = db
            .get_user(actor_id)
            .ok_or_else(|| AppError::unauthorized("User not found"))?;
        if user.tenant_id != tenant_id {
            return Err(AppError::denied("Cross-tenant user access forbidden"));
        }
        Ok(user.role)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookAppointmentCommand {
    pub tenant_id: TenantId,
    pub actor_id: Uuid,
    pub patient_id: Uuid,
    pub patient_name: String,
    pub doctor_id: Uuid,
    pub service: String,
    pub notes: String,
    pub scheduled_at: OffsetDateTime,
}

pub struct BookAppointmentUseCase;

impl BookAppointmentUseCase {
    pub fn execute(
        service: &ClinicService,
        cmd: BookAppointmentCommand,
    ) -> Result<Appointment, AppError> {
        // 1. Authorize actor & check revocation
        AppointmentPolicy::authorize_booking(&service.db, cmd.tenant_id, cmd.actor_id)?;

        // 2. Validate input fields using RFC 6901 pointer rules
        if cmd.service.trim().is_empty() {
            return Err(AppError::validation("service cannot be empty")
                .with_details(serde_json::json!({ "pointer": "/service" })));
        }
        if cmd.patient_name.trim().is_empty() {
            return Err(AppError::validation("patient_name cannot be empty")
                .with_details(serde_json::json!({ "pointer": "/patient_name" })));
        }

        // 3. Atomically persist & outbox & realtime broadcast
        service.book_appointment(
            cmd.tenant_id,
            cmd.patient_id,
            &cmd.patient_name,
            cmd.doctor_id,
            &cmd.service,
            &cmd.notes,
            cmd.scheduled_at,
        )
    }
}

/// MVC Presentation Layer: Controller handling traditional HTML form submissions
pub struct AppointmentController {
    service: ClinicService,
}

impl AppointmentController {
    pub fn new(service: ClinicService) -> Self {
        Self { service }
    }

    pub fn submit_form(
        &self,
        tenant_id: TenantId,
        actor_id: Uuid,
        form: HashMap<String, String>,
    ) -> Result<String, AppError> {
        let patient_name = form.get("patient_name").cloned().unwrap_or_default();
        let service_name = form.get("service").cloned().unwrap_or_default();
        let notes = form.get("notes").cloned().unwrap_or_default();
        let doctor_id_str = form.get("doctor_id").cloned().unwrap_or_default();
        let doctor_id = Uuid::parse_str(&doctor_id_str).map_err(|_| {
            AppError::validation("invalid doctor_id")
                .with_details(serde_json::json!({ "pointer": "/doctor_id" }))
        })?;

        let scheduled_at = OffsetDateTime::now_utc() + time::Duration::days(1);
        let cmd = BookAppointmentCommand {
            tenant_id,
            actor_id,
            patient_id: actor_id,
            patient_name,
            doctor_id,
            service: service_name,
            notes,
            scheduled_at,
        };

        let appt = BookAppointmentUseCase::execute(&self.service, cmd)?;

        let safe_id = attr_escape(&appt.id.to_string());
        let safe_service = html_escape(&appt.service);
        let safe_patient = html_escape(&appt.patient_name);

        Ok(format!(
            r#"<div id="appt-{}" class="appointment-card"><h3>{}</h3><p>Patient: {}</p><span class="badge">Scheduled</span></div>"#,
            safe_id, safe_service, safe_patient
        ))
    }
}

/// MVVC Presentation Layer: Reactive ViewModel with monotonic revision CAS
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppointmentScheduleViewModel {
    pub tenant_id: String,
    pub total_appointments: usize,
    pub last_booked_service: String,
    pub revision: u64,
}

impl ViewModel for AppointmentScheduleViewModel {
    const VIEW: &'static str = "appointments/schedule";

    fn schema() -> &'static [FieldSchema] {
        static SCHEMA: &[FieldSchema] = &[
            FieldSchema::required("tenant_id", FieldKind::String),
            FieldSchema::required("total_appointments", FieldKind::Int),
            FieldSchema::required("last_booked_service", FieldKind::String),
            FieldSchema::required("revision", FieldKind::Int),
        ];
        SCHEMA
    }
}

pub fn create_appointment_action_registry(service: ClinicService) -> ActionRegistry {
    let mut registry = ActionRegistry::new();
    let svc = service.clone();

    registry.register(
        "AppointmentScheduleViewModel",
        "book_appointment",
        Some("appointment:book"),
        move |state: &mut serde_json::Value, payload: &serde_json::Value| {
            let tenant_str = state
                .get("tenant_id")
                .and_then(|v| v.as_str())
                .ok_or_else(|| ViewError::new("ACTION_ERROR", "missing tenant_id in state"))?;
            let tenant_uuid = Uuid::parse_str(tenant_str)
                .map_err(|e| ViewError::new("ACTION_ERROR", e.to_string()))?;
            let tenant_id = TenantId::from_uuid(tenant_uuid);

            let actor_id = payload
                .get("actor_id")
                .and_then(|v| v.as_str())
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| ViewError::new("ACTION_ERROR", "missing actor_id"))?;

            let doctor_id = payload
                .get("doctor_id")
                .and_then(|v| v.as_str())
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| ViewError::new("ACTION_ERROR", "missing doctor_id"))?;

            let patient_name = payload
                .get("patient_name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let service_name = payload
                .get("service")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let notes = payload
                .get("notes")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let cmd = BookAppointmentCommand {
                tenant_id,
                actor_id,
                patient_id: actor_id,
                patient_name,
                doctor_id,
                service: service_name,
                notes,
                scheduled_at: OffsetDateTime::now_utc() + time::Duration::days(1),
            };

            let appt = BookAppointmentUseCase::execute(&svc, cmd)
                .map_err(|e| ViewError::new("ACTION_ERROR", e.message))?;

            if let Some(obj) = state.as_object_mut() {
                let current_total = obj
                    .get("total_appointments")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                obj.insert(
                    "total_appointments".to_string(),
                    serde_json::json!(current_total + 1),
                );
                obj.insert(
                    "last_booked_service".to_string(),
                    serde_json::json!(appt.service),
                );
            }

            Ok(serde_json::json!({ "appointment_id": appt.id }))
        },
    );

    registry
}

/// API Presentation Layer: Direct HTTP JSON API Endpoint
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookAppointmentApiRequest {
    pub actor_id: Option<Uuid>,
    pub patient_id: Option<Uuid>,
    pub patient_name: Option<String>,
    pub doctor_id: Option<Uuid>,
    pub service: Option<String>,
    pub notes: Option<String>,
}

pub struct AppointmentApiEndpoint {
    service: ClinicService,
}

impl AppointmentApiEndpoint {
    pub fn new(service: ClinicService) -> Self {
        Self { service }
    }

    pub fn handle_post(
        &self,
        tenant_id: TenantId,
        req: BookAppointmentApiRequest,
    ) -> Result<serde_json::Value, AppError> {
        let actor_id = req.actor_id.ok_or_else(|| {
            AppError::validation("actor_id is required")
                .with_details(serde_json::json!({ "pointer": "/actor_id" }))
        })?;
        let doctor_id = req.doctor_id.ok_or_else(|| {
            AppError::validation("doctor_id is required")
                .with_details(serde_json::json!({ "pointer": "/doctor_id" }))
        })?;
        let patient_name = req
            .patient_name
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                AppError::validation("patient_name is required")
                    .with_details(serde_json::json!({ "pointer": "/patient_name" }))
            })?;
        let service = req
            .service
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                AppError::validation("service is required")
                    .with_details(serde_json::json!({ "pointer": "/service" }))
            })?;

        let cmd = BookAppointmentCommand {
            tenant_id,
            actor_id,
            patient_id: req.patient_id.unwrap_or(actor_id),
            patient_name,
            doctor_id,
            service,
            notes: req.notes.unwrap_or_default(),
            scheduled_at: OffsetDateTime::now_utc() + time::Duration::days(1),
        };

        let appt = BookAppointmentUseCase::execute(&self.service, cmd)?;

        Ok(serde_json::json!({
            "status": "success",
            "appointment": {
                "id": appt.id,
                "tenant_id": appt.tenant_id,
                "service": appt.service,
                "patient_name": appt.patient_name,
                "state": "Scheduled"
            }
        }))
    }
}
