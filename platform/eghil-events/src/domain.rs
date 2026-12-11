//! Domain events — internal facts emitted within a transaction and pumped
//! post-commit via the transactional outbox (D-53, at-least-once delivery).

use std::sync::{Arc, Mutex};

pub use eghil_contracts::IdempotencyGate;
pub use eghil_foundation::futures::BoxFuture;
pub use eghil_foundation::IdempotencyKey;
use eghil_foundation::{AppError, TenantId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryMode {
    AtLeastOnce,
    AtMostOnce,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ordering {
    /// Strict per-stream ordering (consumes sequence).
    Strict,
    BestEffort,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListenerSpec {
    pub event: String,
    pub handler: String,
    pub delivery: DeliveryMode,
    pub ordering: Ordering,
    pub retry_max: u32,
    pub idempotent: bool,
    /// Tenant scope (target-arch §3.1): `Some(t)` = this listener serves
    /// ONLY tenant `t`'s events (plus nothing else); `None` = a global,
    /// tenant-agnostic listener that receives every tenant's events and is
    /// the only kind that ever sees platform events (tenant `None`).
    #[serde(default)]
    pub tenant: Option<TenantId>,
}

impl ListenerSpec {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.event.is_empty() || self.handler.is_empty() {
            return Err(AppError::validation("listener requires event and handler"));
        }
        if self.ordering == Ordering::Strict && !self.idempotent {
            // strict ordering with redelivery requires idempotent handlers
            return Err(AppError::validation(
                "strict-ordering listener must be idempotent (at-least-once redelivery)",
            ));
        }
        Ok(())
    }
}

/// Compute the §5.2 key at APPEND time (the row shape has no separate
/// correlation column — the formula reads `correlation_id` from the event
/// body when the producer embeds one). Distinct-but-identical occurrences
/// stay distinct exactly when the producer stamps a correlation id (or
/// varies the payload); everything else collapses to one key BY DESIGN —
/// that collapse is the KEEL-006 dedup.
pub fn idempotency_key(
    event: &str,
    tenant_id: Option<TenantId>,
    payload: &serde_json::Value,
) -> IdempotencyKey {
    let correlation_id = payload
        .get("correlation_id")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let payload_hash = eghil_registry::config_hash(payload);
    IdempotencyKey(eghil_registry::config_hash(&serde_json::json!({
        "event": event,
        "tenant": tenant_id,
        "correlation_id": correlation_id,
        "payload_hash": payload_hash,
    })))
}

/// Committed event awaiting dispatch (outbox row shape).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboxEvent {
    pub id: Uuid,
    pub event: String,
    pub topic: String,
    pub tenant_id: Option<eghil_foundation::TenantId>,
    pub payload: serde_json::Value,
    /// §5.2 (KEEL-006/KEEL-V10): computed at append time by
    /// [`idempotency_key`]; empty for pre-migration rows (no dedup).
    #[serde(default)]
    pub idempotency_key: IdempotencyKey,
    pub published: bool,
    #[serde(with = "time::serde::iso8601")]
    pub created_at: time::OffsetDateTime,
}

// ------------------------------------------------------------------ handlers

/// A listener body. Handlers must be idempotent whenever delivery is
/// at-least-once (redelivery after failure is the normal recovery path).
pub trait ListenerHandler: Send + Sync {
    fn handle(&self, event: &OutboxEvent) -> BoxFuture<'_, Result<(), AppError>>;
}

/// Registered listener = validated spec + live handler (item 24 dispatch).
pub struct RegisteredListener {
    pub spec: ListenerSpec,
    handler: Arc<dyn ListenerHandler>,
}

impl RegisteredListener {
    pub fn dispatch(&self, event: &OutboxEvent) -> BoxFuture<'_, Result<(), AppError>> {
        self.handler.handle(event)
    }
}

/// Compile-time-visible catalog of listeners (feeds event:list, item 29).
#[derive(Default)]
pub struct ListenerRegistry {
    listeners: Vec<RegisteredListener>,
}

impl ListenerRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        spec: ListenerSpec,
        handler: Arc<dyn ListenerHandler>,
    ) -> Result<(), AppError> {
        spec.validate()?;
        if self.listeners.iter().any(|l| {
            l.spec.event == spec.event
                && l.spec.handler == spec.handler
                && l.spec.tenant == spec.tenant
        }) {
            return Err(AppError::validation(format!(
                "listener registered twice: {} -> {}",
                spec.event, spec.handler
            )));
        }
        self.listeners.push(RegisteredListener { spec, handler });
        Ok(())
    }

    /// §3.1: listeners for ONE tenant's event — the tenant's own listeners
    /// plus the global (tenant-agnostic) ones.
    pub fn for_event(&self, tenant: TenantId, event: &str) -> Vec<&RegisteredListener> {
        self.listeners
            .iter()
            .filter(|l| {
                l.spec.event == event
                    && match l.spec.tenant {
                        None => true,
                        Some(t) => t == tenant,
                    }
            })
            .collect()
    }

    /// §3.1: listeners for a PLATFORM event (no tenant) — global listeners only.
    pub fn for_event_global(&self, event: &str) -> Vec<&RegisteredListener> {
        self.listeners
            .iter()
            .filter(|l| l.spec.event == event && l.spec.tenant.is_none())
            .collect()
    }

    pub fn specs(&self) -> Vec<ListenerSpec> {
        self.listeners.iter().map(|l| l.spec.clone()).collect()
    }

    pub fn is_empty(&self) -> bool {
        self.listeners.is_empty()
    }

    pub fn len(&self) -> usize {
        self.listeners.len()
    }
}

// ------------------------------------------------------------------- outbox

/// Outbox access port. Implemented by kelson-postgres (outbox table) and by
/// InMemoryOutbox for degraded boot/tests.
pub trait OutboxStore: Send + Sync {
    /// Unpublished rows, oldest first, up to batch.
    fn claim_unpublished(&self, batch: usize) -> BoxFuture<'_, Result<Vec<OutboxEvent>, AppError>>;
    /// Mark events published (called only after all listeners succeeded).
    fn mark_published(&self, ids: &[Uuid]) -> BoxFuture<'_, Result<(), AppError>>;
}

/// Newtype wrapper so trait objects can live in the lifecycle ServiceRegistry.
pub struct OutboxStoreService(pub Arc<dyn OutboxStore>);

/// Degraded-boot/test outbox (D-52).
#[derive(Debug, Default)]
pub struct InMemoryOutbox {
    events: Mutex<Vec<OutboxEvent>>,
}

impl InMemoryOutbox {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&self, event: OutboxEvent) {
        self.events.lock().unwrap().push(event);
    }

    pub fn len(&self) -> usize {
        self.events.lock().unwrap().len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.lock().unwrap().is_empty()
    }

    pub fn events(&self) -> Vec<OutboxEvent> {
        self.events.lock().unwrap().clone()
    }

    pub fn find(&self, name: &str) -> Option<OutboxEvent> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .find(|e| e.event == name)
            .cloned()
    }

    pub fn unpublished(&self) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| !e.published)
            .count()
    }
}

impl OutboxStore for InMemoryOutbox {
    fn claim_unpublished(&self, batch: usize) -> BoxFuture<'_, Result<Vec<OutboxEvent>, AppError>> {
        let out: Vec<OutboxEvent> = self
            .events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| !e.published)
            .take(batch)
            .cloned()
            .collect();
        Box::pin(async move { Ok(out) })
    }

    fn mark_published(&self, ids: &[Uuid]) -> BoxFuture<'_, Result<(), AppError>> {
        let ids: Vec<Uuid> = ids.to_vec();
        {
            let mut events = self.events.lock().unwrap();
            for e in events.iter_mut() {
                if ids.contains(&e.id) {
                    e.published = true;
                }
            }
        }
        Box::pin(async move { Ok(()) })
    }
}

// --------------------------------------------------------------------- pump

/// Default gate: completed keys in a process-local set (degraded boot + tests).
#[derive(Default)]
pub struct InMemoryIdempotencyGate {
    done: Mutex<std::collections::HashSet<String>>,
}

impl InMemoryIdempotencyGate {
    pub fn new() -> Self {
        Self::default()
    }
}

impl IdempotencyGate for InMemoryIdempotencyGate {
    fn check(&self, key: &IdempotencyKey) -> BoxFuture<'_, Result<bool, AppError>> {
        let seen = self.done.lock().unwrap().contains(&key.0);
        Box::pin(async move { Ok(seen) })
    }

    fn mark_done(&self, key: &IdempotencyKey) -> BoxFuture<'_, Result<(), AppError>> {
        self.done.lock().unwrap().insert(key.0.clone());
        Box::pin(async move { Ok(()) })
    }
}

/// One pump pass: what was fetched, dispatched, failed.
#[derive(Debug, Clone, Default)]
pub struct PumpReport {
    pub fetched: usize,
    pub dispatched: usize,
    pub failed: usize,
    pub skipped_duplicate: usize,
    pub failed_events: Vec<Uuid>,
}

/// Outbox pump (item 24): claims committed events and dispatches them to the
/// registered listeners. Delivery is **at-least-once**; consumers rely on
/// canonical [`IdempotencyKey`] deduplication.
pub struct OutboxPump {
    store: Arc<dyn OutboxStore>,
    listeners: Arc<ListenerRegistry>,
    gate: Arc<dyn IdempotencyGate>,
    batch_size: usize,
}

impl OutboxPump {
    pub fn new(store: Arc<dyn OutboxStore>, listeners: Arc<ListenerRegistry>) -> Self {
        Self {
            store,
            listeners,
            gate: Arc::new(InMemoryIdempotencyGate::new()),
            batch_size: 50,
        }
    }

    pub fn with_gate(mut self, gate: Arc<dyn IdempotencyGate>) -> Self {
        self.gate = gate;
        self
    }

    pub fn with_batch_size(mut self, batch_size: usize) -> Self {
        self.batch_size = batch_size.max(1);
        self
    }

    /// One pass over the outbox.
    pub async fn run_once(&self) -> Result<PumpReport, AppError> {
        let events = self.store.claim_unpublished(self.batch_size).await?;
        let mut report = PumpReport {
            fetched: events.len(),
            ..Default::default()
        };
        let mut done = Vec::new();
        for event in &events {
            let gated = !event.idempotency_key.is_empty();
            if gated && self.gate.check(&event.idempotency_key).await? {
                report.skipped_duplicate += 1;
                tracing::debug!(
                    event = %event.event,
                    key = %event.idempotency_key,
                    "duplicate idempotency key: already completed, skipping dispatch"
                );
                done.push(event.id);
                continue;
            }
            let listeners = match event.tenant_id {
                Some(tenant) => self.listeners.for_event(tenant, &event.event),
                None => self.listeners.for_event_global(&event.event),
            };
            let mut ok = true;
            for listener in listeners {
                if let Err(e) = listener.dispatch(event).await {
                    tracing::warn!(
                        event = %event.event,
                        handler = %listener.spec.handler,
                        listener_error = %e.public_message,
                        "listener failed; event stays unpublished for redelivery"
                    );
                    ok = false;
                }
            }
            if ok {
                if gated {
                    self.gate.mark_done(&event.idempotency_key).await?;
                }
                done.push(event.id);
                report.dispatched += 1;
            } else {
                report.failed += 1;
                report.failed_events.push(event.id);
            }
        }
        if !done.is_empty() {
            self.store.mark_published(&done).await?;
        }
        Ok(report)
    }
}
