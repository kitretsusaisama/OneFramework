//! # kelson-event
//! Events are business facts, split into:
//! - `domain`: internal transactional facts & outbox pump (`at-least-once`)
//! - `integration`: external cross-boundary `IntegrationEnvelope` (`ARC-040`)

pub mod domain;
pub mod integration;

pub use domain::*;
pub use integration::*;

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_foundation::{AppError, TenantId};
    use serde_json::json;
    use std::sync::atomic::{AtomicU32, Ordering as AtomicOrdering};
    use std::sync::Arc;
    use time::OffsetDateTime;
    use uuid::Uuid;

    fn event(name: &str) -> OutboxEvent {
        event_for(name, None, json!({"k": "v"}))
    }

    /// Append-time fixture: computes the Â§5.2 key exactly like the real
    /// append paths do (key = f(event, tenant, payload)).
    fn event_for(name: &str, tenant: Option<TenantId>, payload: serde_json::Value) -> OutboxEvent {
        let key = idempotency_key(name, tenant, &payload);
        OutboxEvent {
            id: Uuid::now_v7(),
            event: name.into(),
            topic: "test".into(),
            tenant_id: tenant,
            payload,
            idempotency_key: key,
            published: false,
            created_at: OffsetDateTime::now_utc(),
        }
    }

    struct Recorder {
        calls: AtomicU32,
        fail_next: AtomicU32,
    }

    impl Recorder {
        fn new(fail_next: u32) -> Arc<Self> {
            Arc::new(Self {
                calls: AtomicU32::new(0),
                fail_next: AtomicU32::new(fail_next),
            })
        }
    }

    impl ListenerHandler for Recorder {
        fn handle(&self, _event: &OutboxEvent) -> BoxFuture<'_, Result<(), AppError>> {
            self.calls.fetch_add(1, AtomicOrdering::SeqCst);
            let fails_left = self.fail_next.load(AtomicOrdering::SeqCst);
            if fails_left > 0 {
                self.fail_next.fetch_sub(1, AtomicOrdering::SeqCst);
                return Box::pin(async move { Err(AppError::external("test", "boom")) });
            }
            Box::pin(async move { Ok(()) })
        }
    }

    #[test]
    fn strict_ordering_requires_idempotence() {
        let bad = ListenerSpec {
            event: "StockAdjusted".into(),
            handler: "sync".into(),
            delivery: DeliveryMode::AtLeastOnce,
            ordering: Ordering::Strict,
            retry_max: 3,
            idempotent: false,
            tenant: None,
        };
        assert!(bad.validate().is_err());
    }

    #[tokio::test]
    async fn pump_dispatches_and_publishes() {
        let outbox = Arc::new(InMemoryOutbox::new());
        // Content-distinct rows: Â§5.2 keys are content-based, so two
        // IDENTICAL OrderPlaced bodies would (correctly) dedup â€” vary the
        // payload the way a producer varying quantity/correlation does.
        outbox.push(event_for("OrderPlaced", None, json!({"seq": 1})));
        outbox.push(event_for("OrderPlaced", None, json!({"seq": 2})));
        outbox.push(event("Unrelated"));
        let recorder = Recorder::new(0);
        let mut registry = ListenerRegistry::new();
        registry
            .register(
                ListenerSpec {
                    event: "OrderPlaced".into(),
                    handler: "record".into(),
                    delivery: DeliveryMode::AtLeastOnce,
                    ordering: Ordering::BestEffort,
                    retry_max: 3,
                    idempotent: true,
                    tenant: None,
                },
                recorder.clone(),
            )
            .unwrap();
        let pump = OutboxPump::new(outbox.clone(), Arc::new(registry));

        let report = pump.run_once().await.unwrap();
        assert_eq!(report.fetched, 3);
        assert_eq!(report.dispatched, 3);
        assert_eq!(report.failed, 0);
        assert_eq!(
            recorder.calls.load(AtomicOrdering::SeqCst),
            2,
            "only matching events dispatch"
        );
        assert_eq!(outbox.unpublished(), 0, "all marked published");
    }

    #[tokio::test]
    async fn failed_listener_keeps_event_unpublished_for_redelivery() {
        let outbox = Arc::new(InMemoryOutbox::new());
        outbox.push(event("StockAdjusted"));
        let recorder = Recorder::new(1); // first call fails, redelivery succeeds
        let mut registry = ListenerRegistry::new();
        registry
            .register(
                ListenerSpec {
                    event: "StockAdjusted".into(),
                    handler: "sync".into(),
                    delivery: DeliveryMode::AtLeastOnce,
                    ordering: Ordering::BestEffort,
                    retry_max: 3,
                    idempotent: true,
                    tenant: None,
                },
                recorder.clone(),
            )
            .unwrap();
        let pump = OutboxPump::new(outbox.clone(), Arc::new(registry));

        let first = pump.run_once().await.unwrap();
        assert_eq!(first.failed, 1);
        assert_eq!(outbox.unpublished(), 1, "failed event stays for redelivery");

        let second = pump.run_once().await.unwrap();
        assert_eq!(second.dispatched, 1);
        assert_eq!(outbox.unpublished(), 0);
        assert_eq!(recorder.calls.load(AtomicOrdering::SeqCst), 2);
    }

    #[test]
    fn registry_rejects_duplicates_and_filters() {
        let mut registry = ListenerRegistry::new();
        let spec = || ListenerSpec {
            event: "E".into(),
            handler: "h1".into(),
            delivery: DeliveryMode::AtMostOnce,
            ordering: Ordering::BestEffort,
            retry_max: 0,
            idempotent: false,
            tenant: None,
        };
        registry.register(spec(), Recorder::new(0)).unwrap();
        assert!(registry.register(spec(), Recorder::new(0)).is_err());
        assert_eq!(registry.for_event_global("E").len(), 1);
        assert!(registry.for_event_global("Other").is_empty());
        assert_eq!(registry.specs().len(), 1);
    }

    // ------------------------------------------- tenant isolation probes (DoD)

    /// Registry views: a tenant's view = its own listeners + globals; the
    /// platform view = globals only; same eventâ†’handler pair may exist once
    /// per tenant (scope-qualified dedup).
    #[test]
    fn tenant_isolation_events_registry_views_are_scoped() {
        let a = TenantId::new();
        let b = TenantId::new();
        let base = ListenerSpec {
            event: "E".into(),
            handler: "same-name".into(),
            delivery: DeliveryMode::AtLeastOnce,
            ordering: Ordering::BestEffort,
            retry_max: 0,
            idempotent: true,
            tenant: None,
        };

        let mut registry = ListenerRegistry::new();
        registry.register(base.clone(), Recorder::new(0)).unwrap(); // global
        let mut for_a = base.clone();
        for_a.tenant = Some(a);
        registry.register(for_a.clone(), Recorder::new(0)).unwrap();
        let mut for_b = base;
        for_b.tenant = Some(b);
        // Identical event + handler under another tenant is legal.
        registry.register(for_b, Recorder::new(0)).unwrap();

        let view_a = registry.for_event(a, "E");
        assert_eq!(view_a.len(), 2, "tenant A sees global + its own listener");
        assert!(view_a.iter().any(|l| l.spec.tenant == Some(a)));
        assert!(
            !view_a.iter().any(|l| l.spec.tenant == Some(b)),
            "tenant B's listener must never appear in A's view"
        );

        let view_b = registry.for_event(b, "E");
        assert_eq!(view_b.len(), 2, "tenant B sees global + its own listener");
        assert!(!view_b.iter().any(|l| l.spec.tenant == Some(a)));

        let platform = registry.for_event_global("E");
        assert_eq!(
            platform.len(),
            1,
            "platform view is globals only â€” tenant listeners excluded"
        );
        assert!(platform[0].spec.tenant.is_none());
    }

    /// End-to-end pump routing: a tenant event reaches its tenant's
    /// listener + globals; a platform event reaches globals only; another
    /// tenant's listener is never invoked.
    #[tokio::test]
    async fn tenant_isolation_events_pump_routes_only_to_owner_tenant() {
        let a = TenantId::new();
        let b = TenantId::new();
        let outbox = Arc::new(InMemoryOutbox::new());
        // Key computed WITH the tenant (append-time parity): tenant feeds
        // the Â§5.2 formula, so the tenant row never collides with the
        // platform twin even at identical content.
        outbox.push(event_for("E", Some(a), json!({"k": "v"})));
        outbox.push(event("E")); // platform event (tenant_id = None)

        let global_h = Recorder::new(0);
        let a_h = Recorder::new(0);
        let b_h = Recorder::new(0);
        let mut registry = ListenerRegistry::new();
        let mut spec = ListenerSpec {
            event: "E".into(),
            handler: "global".into(),
            delivery: DeliveryMode::AtLeastOnce,
            ordering: Ordering::BestEffort,
            retry_max: 0,
            idempotent: true,
            tenant: None,
        };
        registry.register(spec.clone(), global_h.clone()).unwrap();
        spec.handler = "for-a".into();
        spec.tenant = Some(a);
        registry.register(spec.clone(), a_h.clone()).unwrap();
        spec.handler = "for-b".into();
        spec.tenant = Some(b);
        registry.register(spec, b_h.clone()).unwrap();

        let pump = OutboxPump::new(outbox.clone(), Arc::new(registry));
        let report = pump.run_once().await.unwrap();
        assert_eq!(report.fetched, 2);
        assert_eq!(report.dispatched, 2, "both events dispatch successfully");

        assert_eq!(
            global_h.calls.load(AtomicOrdering::SeqCst),
            2,
            "the global listener receives tenant AND platform events"
        );
        assert_eq!(
            a_h.calls.load(AtomicOrdering::SeqCst),
            1,
            "tenant A's listener receives A's event"
        );
        assert_eq!(
            b_h.calls.load(AtomicOrdering::SeqCst),
            0,
            "tenant B's listener must never observe A's or platform events"
        );
    }

    // -------------------------------------- event idempotency probes (Â§5.2 DoD)

    /// Â§5.2 formula: deterministic, and every input the doc names â€” event,
    /// tenant, correlation_id (read from the body), payload â€” separates
    /// keys.
    #[test]
    fn outbox_idempotency_key_is_stable_and_content_sensitive() {
        let t = TenantId::new();
        let payload = json!({"sku": "x1", "correlation_id": "c-1"});
        let base = idempotency_key("order.created", Some(t), &payload);
        assert!(!base.is_empty());
        assert_eq!(
            base,
            idempotency_key("order.created", Some(t), &payload),
            "same inputs => same key (deterministic across processes)"
        );
        assert_ne!(
            base,
            idempotency_key("order.updated", Some(t), &payload),
            "event name separates"
        );
        assert_ne!(
            base,
            idempotency_key("order.created", None, &payload),
            "tenant separates"
        );
        let mut other_corr = payload.clone();
        other_corr["correlation_id"] = json!("c-2");
        assert_ne!(
            base,
            idempotency_key("order.created", Some(t), &other_corr),
            "correlation id separates (distinct occurrences stay distinct)"
        );
        let mut other_body = payload.clone();
        other_body["sku"] = json!("x2");
        assert_ne!(
            base,
            idempotency_key("order.created", Some(t), &other_body),
            "payload separates"
        );
    }

    /// Back-compat: a row written BEFORE the migration (no key member in
    /// its JSON) deserializes to the EMPTY key â€” legacy rows are never
    /// deduped and never reach the gate.
    #[test]
    fn outbox_event_serde_defaults_empty_key_for_pre_migration_rows() {
        let mut legacy = serde_json::to_value(event("legacy")).unwrap();
        legacy.as_object_mut().unwrap().remove("idempotency_key");
        let row: OutboxEvent = serde_json::from_value(legacy).unwrap();
        assert!(row.idempotency_key.is_empty());
        assert!(IdempotencyKey::default().is_empty());
    }

    /// KEEL-006: a re-appended duplicate (same logical content, new row
    /// id) is skipped BEFORE dispatch â€” the listener runs exactly once and
    /// both rows end published.
    #[tokio::test]
    async fn outbox_pump_skips_reappended_duplicate_by_idempotency_key() {
        let outbox = Arc::new(InMemoryOutbox::new());
        outbox.push(event("OrderPlaced"));
        outbox.push(event("OrderPlaced")); // same content => same key => duplicate
        let recorder = Recorder::new(0);
        let mut registry = ListenerRegistry::new();
        registry
            .register(
                ListenerSpec {
                    event: "OrderPlaced".into(),
                    handler: "record".into(),
                    delivery: DeliveryMode::AtLeastOnce,
                    ordering: Ordering::BestEffort,
                    retry_max: 3,
                    idempotent: true,
                    tenant: None,
                },
                recorder.clone(),
            )
            .unwrap();
        let pump = OutboxPump::new(outbox.clone(), Arc::new(registry));

        let report = pump.run_once().await.unwrap();
        assert_eq!(report.fetched, 2);
        assert_eq!(report.dispatched, 1, "first row dispatches");
        assert_eq!(report.skipped_duplicate, 1, "re-appended duplicate skipped");
        assert_eq!(
            recorder.calls.load(AtomicOrdering::SeqCst),
            1,
            "listener ran once"
        );
        assert_eq!(outbox.unpublished(), 0, "both rows end published");
    }

    /// Tenant scoping in the key: tenant A's "OrderPlaced" + same payload
    /// gets a DIFFERENT key from tenant B's identical "OrderPlaced" â€”
    /// tenant is part of the formula.
    #[tokio::test]
    async fn outbox_idempotency_key_scopes_by_tenant() {
        let a = TenantId::new();
        let b = TenantId::new();
        let outbox = Arc::new(InMemoryOutbox::new());
        outbox.push(event_for("OrderPlaced", Some(a), json!({"k": "v"})));
        outbox.push(event_for("OrderPlaced", Some(b), json!({"k": "v"}))); // same content, different tenant
        let mut registry = ListenerRegistry::new();
        let recorder = Recorder::new(0);
        registry
            .register(
                ListenerSpec {
                    event: "OrderPlaced".into(),
                    handler: "record".into(),
                    delivery: DeliveryMode::AtLeastOnce,
                    ordering: Ordering::BestEffort,
                    retry_max: 3,
                    idempotent: true,
                    tenant: None, // global listener for both
                },
                recorder.clone(),
            )
            .unwrap();
        let pump = OutboxPump::new(outbox.clone(), Arc::new(registry));

        let report = pump.run_once().await.unwrap();
        assert_eq!(report.fetched, 2);
        assert_eq!(report.dispatched, 2, "tenant-scoped keys are distinct");
        assert_eq!(report.skipped_duplicate, 0);
        assert_eq!(
            recorder.calls.load(AtomicOrdering::SeqCst),
            2,
            "both tenants' events dispatched"
        );
        assert_eq!(outbox.unpublished(), 0);
    }

    // -------------------------------------- pentest (Phase 5, Â§9 box 2)

    /// Penetration test: cross-tenant idempotency-gate POISONING.
    ///
    /// A completed event marks its key done in the gate. If that key ignored
    /// the tenant, tenant A finishing first would mark B's key too â€” and B's
    /// later, genuinely new event would be skipped forever: silent
    /// cross-tenant suppression with no error anywhere.
    ///
    /// Deliberately SEQUENTIAL, unlike `outbox_idempotency_key_scopes_by_tenant`
    /// which pushes both rows at once: this exercises the gate's *stored*
    /// state carrying across runs, which is where poisoning would land.
    #[tokio::test]
    async fn pentest_events_completed_key_of_one_tenant_cannot_suppress_another() {
        let a = TenantId::new();
        let b = TenantId::new();
        let outbox = Arc::new(InMemoryOutbox::new());
        let mut registry = ListenerRegistry::new();
        let recorder = Recorder::new(0);
        registry
            .register(
                ListenerSpec {
                    event: "PaymentCaptured".into(),
                    handler: "record".into(),
                    delivery: DeliveryMode::AtLeastOnce,
                    ordering: Ordering::BestEffort,
                    retry_max: 3,
                    idempotent: true,
                    tenant: None, // global listener sees both tenants
                },
                recorder.clone(),
            )
            .unwrap();
        let pump = OutboxPump::new(outbox.clone(), Arc::new(registry));

        // Round 1 â€” A's event dispatches and marks its key done.
        outbox.push(event_for(
            "PaymentCaptured",
            Some(a),
            json!({"amount": 100}),
        ));
        let first = pump.run_once().await.unwrap();
        assert_eq!(first.dispatched, 1, "A's event dispatches");
        assert_eq!(first.skipped_duplicate, 0);

        // Round 2 â€” B appends BYTE-IDENTICAL content afterwards. A's
        // completed key must not have poisoned B's.
        outbox.push(event_for(
            "PaymentCaptured",
            Some(b),
            json!({"amount": 100}),
        ));
        let second = pump.run_once().await.unwrap();
        assert_eq!(
            second.skipped_duplicate, 0,
            "A's completed key must not suppress B's identical event"
        );
        assert_eq!(second.dispatched, 1, "B's event still dispatches");
        assert_eq!(
            recorder.calls.load(AtomicOrdering::SeqCst),
            2,
            "the listener observed both tenants"
        );
    }

    /// A failed dispatch does NOT mark the key done â€” redelivery
    /// retries the same key (at-least-once). When it eventually
    /// succeeds, the key is marked and a subsequent duplicate skips.
    #[tokio::test]
    async fn outbox_failed_dispatch_does_not_mark_key_redelivery_works() {
        let outbox = Arc::new(InMemoryOutbox::new());
        outbox.push(event("StockAdjusted")); // key computed at push
        let mut registry = ListenerRegistry::new();
        let recorder = Recorder::new(1); // first call fails
        registry
            .register(
                ListenerSpec {
                    event: "StockAdjusted".into(),
                    handler: "sync".into(),
                    delivery: DeliveryMode::AtLeastOnce,
                    ordering: Ordering::BestEffort,
                    retry_max: 3,
                    idempotent: true,
                    tenant: None,
                },
                recorder.clone(),
            )
            .unwrap();
        let pump = OutboxPump::new(outbox.clone(), Arc::new(registry));

        let first = pump.run_once().await.unwrap();
        assert_eq!(first.failed, 1);
        assert_eq!(first.skipped_duplicate, 0, "failed key not marked");
        assert_eq!(outbox.unpublished(), 1, "row stays for redelivery");

        let second = pump.run_once().await.unwrap();
        assert_eq!(second.dispatched, 1, "redelivery succeeds");
        assert_eq!(outbox.unpublished(), 0, "published after success");

        // A THIRD pass with the SAME key (re-appended duplicate) skips.
        outbox.push(event("StockAdjusted"));
        let third = pump.run_once().await.unwrap();
        assert_eq!(third.fetched, 1);
        assert_eq!(third.dispatched, 0);
        assert_eq!(
            third.skipped_duplicate, 1,
            "now the key is known, duplicate skipped"
        );
        assert_eq!(outbox.unpublished(), 0);
    }

    /// The gate is swappable: InMemory for tests/degraded boot, durable
    /// table-backed for production (injected via with_gate).
    #[test]
    fn outbox_pump_gate_is_swappable() {
        let gate = Arc::new(InMemoryIdempotencyGate::new());
        let pump = OutboxPump::new(
            Arc::new(InMemoryOutbox::new()),
            Arc::new(ListenerRegistry::new()),
        )
        .with_gate(gate);
        let _ = pump;
    }
}
