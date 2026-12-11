//! The transactional outbox (ADR 0032 §1): a committed event appended to the
//! outbox store, the pump that dispatches it to a registered listener, and the
//! idempotency gate that refuses a replay — every type reached through the
//! facade door, with the testkit's event recorder reading the result back.

use eghil_framework::eghil_event::{
    idempotency_key, BoxFuture, DeliveryMode, IdempotencyKey, InMemoryIdempotencyGate,
    InMemoryOutbox, ListenerHandler, ListenerRegistry, ListenerSpec, Ordering, OutboxEvent,
    OutboxPump, OutboxStore,
};
use eghil_framework::serde_json::{json, Value};
use eghil_framework::time::OffsetDateTime;
use eghil_framework::tokio;
use eghil_framework::uuid::Uuid;
use eghil_framework::{AppError, TenantId};
use eghil_testkit::{assert_event, EventFake};
use std::sync::{Arc, Mutex};

/// A listener body written against the port an application writes: the handler
/// is `Send + Sync` and answers with a boxed future.
struct Recorder {
    seen: Arc<Mutex<Vec<(String, Value)>>>,
    refuse: bool,
}

impl Recorder {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            seen: Arc::new(Mutex::new(Vec::new())),
            refuse: false,
        })
    }

    fn failing() -> Arc<Self> {
        Arc::new(Self {
            seen: Arc::new(Mutex::new(Vec::new())),
            refuse: true,
        })
    }

    fn seen(&self) -> Vec<(String, Value)> {
        self.seen.lock().unwrap().clone()
    }
}

impl ListenerHandler for Recorder {
    fn handle(&self, event: &OutboxEvent) -> BoxFuture<'_, Result<(), AppError>> {
        let name = event.event.clone();
        let payload = event.payload.clone();
        let seen = Arc::clone(&self.seen);
        let refuse = self.refuse;
        Box::pin(async move {
            if refuse {
                return Err(AppError::internal("the listener refused the event"));
            }
            seen.lock().unwrap().push((name, payload));
            Ok(())
        })
    }
}

fn event(name: &str, tenant: Option<TenantId>, payload: Value) -> OutboxEvent {
    let key = idempotency_key(name, tenant, &payload);
    OutboxEvent {
        id: Uuid::now_v7(),
        event: name.to_string(),
        topic: "eghil.events".to_string(),
        tenant_id: tenant,
        payload,
        idempotency_key: key,
        published: false,
        created_at: OffsetDateTime::UNIX_EPOCH,
    }
}

fn spec(event_name: &str, handler: &str) -> ListenerSpec {
    ListenerSpec {
        event: event_name.to_string(),
        handler: handler.to_string(),
        delivery: DeliveryMode::AtLeastOnce,
        ordering: Ordering::BestEffort,
        retry_max: 3,
        idempotent: true,
        tenant: None,
    }
}

fn registry_with(spec: ListenerSpec, handler: Arc<dyn ListenerHandler>) -> Arc<ListenerRegistry> {
    let mut registry = ListenerRegistry::new();
    registry
        .register(spec, handler)
        .expect("a validated listener registers");
    Arc::new(registry)
}

#[eghil_framework::tokio::test]
async fn a_committed_event_is_dispatched_once_and_then_marked_published() {
    let outbox = Arc::new(InMemoryOutbox::new());
    let recorder = Recorder::new();
    let pump = OutboxPump::new(
        Arc::clone(&outbox) as Arc<dyn OutboxStore>,
        registry_with(spec("patient.updated", "audit"), recorder.clone()),
    );

    outbox.push(event(
        "patient.updated",
        Some(TenantId::new()),
        json!({"correlation_id": "c-1", "status": "stable"}),
    ));

    let report = pump.run_once().await.expect("a pump pass");
    assert_eq!(
        (report.fetched, report.dispatched, report.failed),
        (1, 1, 0),
        "one event, one dispatch, no failures"
    );
    assert!(report.failed_events.is_empty());
    assert_eq!(
        recorder.seen(),
        vec![(
            "patient.updated".to_string(),
            json!({"correlation_id": "c-1", "status": "stable"})
        )],
        "the listener saw the event the outbox held"
    );
    assert_event(&outbox, "patient.updated");

    // Published means published: the second pass finds nothing to do.
    let again = pump.run_once().await.expect("a second pass");
    assert_eq!((again.fetched, again.dispatched), (0, 0));
}

#[eghil_framework::tokio::test]
async fn a_failing_listener_leaves_the_event_for_redelivery() {
    let outbox = Arc::new(InMemoryOutbox::new());
    let failing = Recorder::failing();
    let pump = OutboxPump::new(
        Arc::clone(&outbox) as Arc<dyn OutboxStore>,
        registry_with(spec("appointment.booked", "notify"), failing),
    );
    let booked = event(
        "appointment.booked",
        Some(TenantId::new()),
        json!({"correlation_id": "c-2"}),
    );
    outbox.push(booked.clone());

    let report = pump.run_once().await.expect("a pass with a failure");
    assert_eq!((report.fetched, report.dispatched, report.failed), (1, 0, 1));
    assert_eq!(report.failed_events, vec![booked.id]);
    assert!(
        !outbox
            .claim_unpublished(10)
            .await
            .expect("the queue is re-claimable")
            .is_empty(),
        "a failed event stays unpublished — redelivery is the recovery path"
    );

    // The same pass over an empty outbox dispatches nothing: no event is
    // invented, and none is dropped.
    let idle = pump.run_once().await.expect("an idle pass");
    assert_eq!(idle.fetched, 1, "the redelivery attempt is fetched again");
}

#[eghil_framework::tokio::test]
async fn an_completed_idempotency_key_is_skipped_not_redelivered() {
    let outbox = Arc::new(InMemoryOutbox::new());
    let recorder = Recorder::new();
    let tenant = TenantId::new();
    let payload = json!({"correlation_id": "c-3"});
    let pump = OutboxPump::new(
        Arc::clone(&outbox) as Arc<dyn OutboxStore>,
        registry_with(spec("invoice.paid", "ledger"), recorder.clone()),
    )
    .with_gate(Arc::new(InMemoryIdempotencyGate::new()));

    outbox.push(event("invoice.paid", Some(tenant), payload.clone()));
    let first = pump.run_once().await.expect("the first pass");
    assert_eq!(first.dispatched, 1);
    assert_eq!(first.skipped_duplicate, 0);

    // A replay of the same committed fact: a new row, the same key, and the
    // gate has already seen that key.
    outbox.push(event("invoice.paid", Some(tenant), payload.clone()));
    let second = pump.run_once().await.expect("the replay pass");
    assert_eq!(second.fetched, 1, "the replay is claimed");
    assert_eq!(second.skipped_duplicate, 1, "and recognised as a duplicate");
    assert_eq!(second.dispatched, 0, "so the listener never runs twice");
    assert_eq!(
        recorder.seen().len(),
        1,
        "the ledger heard about the payment once"
    );
    let rows = outbox.events();
    assert_eq!(
        rows[0].idempotency_key, rows[1].idempotency_key,
        "the replay carries the first row's key, because the fact is the same"
    );
    assert!(
        IdempotencyKey(String::new()).is_empty(),
        "an empty key is a legacy row: never deduped"
    );
}

#[test]
fn a_listener_spec_that_cannot_be_honoured_is_refused_at_registration() {
    // Strict ordering means redelivery, and redelivery needs an idempotent
    // handler: the registry refuses the impossible combination.
    let strict = ListenerSpec {
        ordering: Ordering::Strict,
        idempotent: false,
        ..spec("patient.updated", "audit")
    };
    assert!(strict.validate().is_err(), "strict without idempotence is a lie");
    assert!(
        ListenerRegistry::new()
            .register(strict, Recorder::failing())
            .is_err(),
        "and it is refused before it can be dispatched"
    );

    // An empty event or handler name is a validation error, not a wildcard.
    assert!(
        ListenerRegistry::new()
            .register(
                ListenerSpec {
                    event: String::new(),
                    ..spec("patient.updated", "audit")
                },
                Recorder::new()
            )
            .is_err(),
        "a listener must name the event it serves"
    );

    // The same (event, handler) pair registers once; a second tenant's scope
    // is a different listener.
    let tenant = TenantId::new();
    let mut registry = ListenerRegistry::new();
    registry
        .register(spec("patient.updated", "audit"), Recorder::new())
        .expect("the global listener");
    assert!(
        registry
            .register(spec("patient.updated", "audit"), Recorder::new())
            .is_err(),
        "a duplicate registration is refused, not silently replaced"
    );
    registry
        .register(
            ListenerSpec {
                tenant: Some(tenant),
                ..spec("patient.updated", "audit")
            },
            Recorder::new(),
        )
        .expect("the same pair scoped to another tenant is a distinct listener");
}

/// The harness's recorder IS an outbox: an application wires the fake where it
/// would wire the transport, pumps it with the framework's pump, and reads its
/// own emissions back through the testkit door.
#[eghil_framework::tokio::test]
async fn the_harness_recorder_is_the_outbox_the_pump_drains() {
    let events = EventFake::new();
    let tenant = TenantId::new();
    events.dispatch(event(
        "appointment.booked",
        Some(tenant),
        json!({"slot": "09:00", "correlation_id": "c-9"}),
    ));
    let recorder = Recorder::new();
    let pump = OutboxPump::new(
        events.outbox() as Arc<dyn OutboxStore>,
        registry_with(spec("appointment.booked", "notify"), recorder.clone()),
    );

    let report = pump.run_once().await.expect("a pump pass");
    assert_eq!(
        (report.fetched, report.dispatched, report.failed),
        (1, 1, 0),
        "the fake's own outbox is what the pump drained"
    );
    assert_eq!(recorder.seen().len(), 1, "the listener ran once");
    events.assert_dispatched("appointment.booked", |event| event.tenant_id == Some(tenant));
    assert!(
        events.events().iter().all(|event| event.published),
        "a dispatched event is marked published where it was recorded"
    );
    events.assert_not_dispatched("appointment.cancelled");

    // The same pass over an emptied outbox fetches nothing: the recorder is
    // the store, so its state is the proof.
    let again = pump.run_once().await.expect("a second pass");
    assert_eq!((again.fetched, again.dispatched, again.failed), (0, 0, 0));
}
