//! Store conformance suite for the Orders persistence adapter.
//!
//! Real execution over `InMemoryModelStore` (the framework port): round-trip
//! rehydration, the tenant veil, the full lifecycle through the store, caller-base
//! optimistic concurrency (including a genuine two-writer race), the double-invoice
//! guard, and the producer notification projections. The `pending_events` ->
//! `OutboxMessage` bridge is proven in the guest suite (Phase 4), where a real
//! `ExecutionUnit` exists; here we assert the store raises the events the guest drains.

use std::sync::Arc;

use eghil_foundation::{codes, ErrorCategory};
use eghil_notifications::NotificationDef;
use eghil_orders_contract::{
    Email, InvoiceIssuedNotification, Money, Order, OrderId, OrderLine, OrderPaidNotification,
    OrderPlacedNotification, OrderStatus, OrderStore, Quantity,
};
use kernel::domain::{AggregateRoot, Entity};
use kernel::identity::TenantId;

fn buyer() -> Email {
    Email::new("buyer@acme.corp").unwrap()
}
fn usd(cents: i64) -> Money {
    Money::new(cents, "USD").unwrap()
}
fn line(id: &str, sku: &str, qty: u32, cents: i64) -> OrderLine {
    OrderLine::new(id, sku, Quantity::new(qty).unwrap(), usd(cents))
}
fn draft(tenant: TenantId) -> Order {
    Order::draft(OrderId::new(), tenant, buyer(), "USD").unwrap()
}

#[test]
fn insert_then_get_round_trips_the_aggregate() {
    let store = OrderStore::in_memory();
    let tenant = TenantId::new();
    let mut order = draft(tenant);
    order.add_line(1, line("l1", "SKU-A", 2, 500)).unwrap();
    order.add_line(2, line("l2", "SKU-B", 1, 250)).unwrap();
    let id = *order.id();

    let stored = store.insert(&order).unwrap();
    assert_eq!(stored.status(), OrderStatus::Draft);
    assert_eq!(stored.version(), 3);
    assert_eq!(stored.lines().len(), 2);
    assert_eq!(stored.total().unwrap().amount(), 1250);

    let got = store
        .get(tenant, id)
        .unwrap()
        .expect("order must be readable");
    assert_eq!(got.id(), &id);
    assert_eq!(got.tenant_id(), tenant);
    assert_eq!(got.customer_email().as_str(), "buyer@acme.corp");
    assert_eq!(got.currency_str(), "USD");
    assert_eq!(got.version(), 3);
    assert_eq!(got.total().unwrap().amount(), 1250);
    // Line order is preserved by line_no on rehydration.
    assert_eq!(got.lines()[0].sku, "SKU-A");
    assert_eq!(got.lines()[1].sku, "SKU-B");
    assert!(
        got.pending_events().is_empty(),
        "a store load raises no events"
    );
}

#[test]
fn cross_tenant_read_is_invisible() {
    let store = OrderStore::in_memory();
    let alice = TenantId::new();
    let bob = TenantId::new();
    let mut order = draft(alice);
    order.add_line(1, line("l1", "SKU-A", 1, 100)).unwrap();
    let id = *order.id();
    store.insert(&order).unwrap();

    assert!(
        store.get(bob, id).unwrap().is_none(),
        "bob must not see alice's order"
    );
    assert!(store
        .list(bob, eghil_query::PageReq::default())
        .unwrap()
        .items
        .is_empty());
    assert_eq!(
        store
            .list(alice, eghil_query::PageReq::default())
            .unwrap()
            .items
            .len(),
        1
    );
    // A neighbour's id answers exactly what a missing id answers.
    assert!(store.get(alice, OrderId::new()).unwrap().is_none());
}

#[test]
fn lifecycle_through_store_raises_one_event_per_transition() {
    let store = OrderStore::in_memory();
    let tenant = TenantId::new();
    let mut order = draft(tenant);
    order.add_line(1, line("l1", "SKU-A", 2, 500)).unwrap();
    let id = *order.id();
    store.insert(&order).unwrap(); // version 2

    let placed = store.place(tenant, id, 2, 1_000).unwrap();
    assert_eq!(placed.status(), OrderStatus::Placed);
    assert_eq!(placed.version(), 3);
    assert_eq!(placed.pending_events().len(), 1);
    assert_eq!(placed.pending_events()[0].event_type(), "order.placed");
    assert_eq!(placed.pending_events()[0].tenant_id(), Some(&tenant));

    let paid = store.pay(tenant, id, 3, 2_000).unwrap();
    assert_eq!(paid.status(), OrderStatus::Paid);
    assert_eq!(paid.version(), 4);
    assert_eq!(paid.pending_events()[0].event_type(), "order.paid");

    let invoiced = store
        .issue_invoice(tenant, id, 4, "INV-2027-0001", 3_000)
        .unwrap();
    assert_eq!(invoiced.status(), OrderStatus::Invoiced);
    assert_eq!(invoiced.version(), 5);
    assert_eq!(invoiced.invoice_id(), Some("INV-2027-0001"));
    assert_eq!(invoiced.pending_events()[0].event_type(), "invoice.issued");

    let invoice = store
        .invoice_for(tenant, id)
        .unwrap()
        .expect("invoice row written");
    assert_eq!(
        invoice.get("invoice_key").unwrap().as_str().unwrap(),
        "INV-2027-0001"
    );
    assert_eq!(
        invoice.get("total_amount").unwrap().as_i64().unwrap(),
        1_000
    );
    assert_eq!(
        invoice.get("total_currency").unwrap().as_str().unwrap(),
        "USD"
    );

    let got = store.get(tenant, id).unwrap().unwrap();
    assert_eq!(got.status(), OrderStatus::Invoiced);
    assert_eq!(got.version(), 5);
    assert_eq!(got.invoice_id(), Some("INV-2027-0001"));
    assert!(got.pending_events().is_empty());
}

#[test]
fn stale_base_version_is_conflict_and_never_mutates() {
    let store = OrderStore::in_memory();
    let tenant = TenantId::new();
    let mut order = draft(tenant);
    order.add_line(1, line("l1", "SKU-A", 1, 100)).unwrap();
    let id = *order.id();
    store.insert(&order).unwrap(); // v2
    store.place(tenant, id, 2, 1_000).unwrap(); // v3
    store.pay(tenant, id, 3, 2_000).unwrap(); // v4 Paid

    let err = store.pay(tenant, id, 3, 2_500).unwrap_err();
    assert_eq!(err.code, codes::STALE_RECORD);
    assert_eq!(err.category, ErrorCategory::Conflict);

    let got = store.get(tenant, id).unwrap().unwrap();
    assert_eq!(
        got.version(),
        4,
        "a stale mutation must not advance the version"
    );
    assert_eq!(got.status(), OrderStatus::Paid);
}

#[test]
fn concurrent_writers_on_one_base_serialize_exactly_one_winner() {
    let store = Arc::new(OrderStore::in_memory());
    let tenant = TenantId::new();
    let mut order = draft(tenant);
    order.add_line(1, line("l1", "SKU-A", 1, 100)).unwrap();
    let id = *order.id();
    store.insert(&order).unwrap(); // v2
    store.place(tenant, id, 2, 1_000).unwrap(); // v3 Placed
    let base = 3;

    let mut handles = Vec::new();
    for i in 0..2 {
        let store = Arc::clone(&store);
        handles.push(std::thread::spawn(move || {
            store.pay(tenant, id, base, 2_000 + i)
        }));
    }
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();

    let winners = results.iter().filter(|r| r.is_ok()).count();
    let stale = results
        .iter()
        .filter(|r| {
            r.as_ref()
                .err()
                .map(|e| e.code == codes::STALE_RECORD)
                .unwrap_or(false)
        })
        .count();
    assert_eq!(winners, 1, "exactly one writer wins the base version");
    assert_eq!(stale, 1, "the loser answers STALE_RECORD");

    let got = store.get(tenant, id).unwrap().unwrap();
    assert_eq!(got.version(), 4);
    assert_eq!(got.status(), OrderStatus::Paid);
}

#[test]
fn double_invoice_is_refused_and_keeps_one_invoice_row() {
    let store = OrderStore::in_memory();
    let tenant = TenantId::new();
    let mut order = draft(tenant);
    order.add_line(1, line("l1", "SKU-A", 1, 100)).unwrap();
    let id = *order.id();
    store.insert(&order).unwrap();
    store.place(tenant, id, 2, 1_000).unwrap();
    store.pay(tenant, id, 3, 2_000).unwrap();
    store.issue_invoice(tenant, id, 4, "INV-1", 3_000).unwrap(); // v5 Invoiced

    let err = store
        .issue_invoice(tenant, id, 4, "INV-2", 4_000)
        .unwrap_err();
    assert_eq!(err.code, codes::STALE_RECORD);
    let invoice = store.invoice_for(tenant, id).unwrap().unwrap();
    assert_eq!(
        invoice.get("invoice_key").unwrap().as_str().unwrap(),
        "INV-1"
    );
}

#[test]
fn lifecycle_guards_are_enforced_through_the_store() {
    let store = OrderStore::in_memory();
    let tenant = TenantId::new();
    let mut order = draft(tenant);
    order.add_line(1, line("l1", "SKU-A", 1, 100)).unwrap();
    let id = *order.id();
    store.insert(&order).unwrap(); // v2 Draft

    // pay before place
    assert_eq!(
        store.pay(tenant, id, 2, 1_000).unwrap_err().code,
        codes::WORKFLOW
    );
    // invoice before paid
    assert_eq!(
        store
            .issue_invoice(tenant, id, 2, "INV-X", 1_000)
            .unwrap_err()
            .code,
        codes::WORKFLOW
    );

    store.place(tenant, id, 2, 1_000).unwrap(); // v3 Placed
                                                // add_line after place
    let err = store
        .add_line(tenant, id, 3, line("l2", "SKU-B", 1, 50))
        .unwrap_err();
    assert_eq!(err.code, codes::WORKFLOW);
    // invoice before paid (now Placed)
    assert_eq!(
        store
            .issue_invoice(tenant, id, 3, "INV-X", 2_000)
            .unwrap_err()
            .code,
        codes::WORKFLOW
    );
}

#[test]
fn place_requires_at_least_one_line() {
    let store = OrderStore::in_memory();
    let tenant = TenantId::new();
    let order = draft(tenant);
    let id = *order.id();
    store.insert(&order).unwrap(); // v1 Draft, no lines
    let err = store.place(tenant, id, 1, 1_000).unwrap_err();
    assert_eq!(err.code, codes::WORKFLOW);
    assert_eq!(
        store.get(tenant, id).unwrap().unwrap().status(),
        OrderStatus::Draft
    );
}

#[test]
fn add_line_rejects_currency_mismatch_without_mutation() {
    let store = OrderStore::in_memory();
    let tenant = TenantId::new();
    let order = draft(tenant); // USD
    let id = *order.id();
    store.insert(&order).unwrap(); // v1

    let eur = OrderLine::new(
        "l1",
        "SKU-E",
        Quantity::new(1).unwrap(),
        Money::new(100, "EUR").unwrap(),
    );
    let err = store.add_line(tenant, id, 1, eur).unwrap_err();
    assert_eq!(err.code, codes::VALIDATION);

    let got = store.get(tenant, id).unwrap().unwrap();
    assert_eq!(got.version(), 1);
    assert!(got.lines().is_empty());
}

#[test]
fn add_line_appends_child_row_and_bumps_version() {
    let store = OrderStore::in_memory();
    let tenant = TenantId::new();
    let order = draft(tenant);
    let id = *order.id();
    store.insert(&order).unwrap(); // v1, no lines

    let updated = store
        .add_line(tenant, id, 1, line("l1", "SKU-A", 3, 200))
        .unwrap();
    assert_eq!(updated.version(), 2);
    assert_eq!(updated.lines().len(), 1);
    assert_eq!(updated.total().unwrap().amount(), 600);

    let got = store.get(tenant, id).unwrap().unwrap();
    assert_eq!(got.lines().len(), 1);
    assert_eq!(got.lines()[0].sku, "SKU-A");
    assert_eq!(got.total().unwrap().amount(), 600);
}

#[test]
fn list_rehydrates_each_order_with_its_lines() {
    let store = OrderStore::in_memory();
    let tenant = TenantId::new();
    for sku in ["SKU-A", "SKU-B", "SKU-C"] {
        let mut order = draft(tenant);
        order.add_line(1, line("l1", sku, 1, 100)).unwrap();
        store.insert(&order).unwrap();
    }
    let page = store.list(tenant, eghil_query::PageReq::default()).unwrap();
    assert_eq!(page.items.len(), 3);
    for order in &page.items {
        assert_eq!(order.lines().len(), 1);
        assert_eq!(order.total().unwrap().amount(), 100);
    }
}

#[test]
fn notification_defs_project_the_domain_events() {
    let placed = OrderPlacedNotification {
        order_id: "o1".into(),
        total_amount: 1_250,
        currency: "USD".into(),
        locale: Some("en".into()),
    };
    assert_eq!(placed.type_key(), "order.placed");
    assert_eq!(placed.to_mail().subject, "notifications.order_placed");
    assert!(placed.to_mail().text.is_some());
    assert!(placed.template().is_none());
    let db = placed.to_database();
    assert_eq!(db["order_id"], "o1");
    assert_eq!(db["total_amount"], 1_250);
    assert_eq!(db["currency"], "USD");
    assert!(
        db.get("customer_email").is_none(),
        "minimum necessary: no PII in the payload"
    );

    let paid = OrderPaidNotification {
        order_id: "o1".into(),
        total_amount: 1_250,
        currency: "USD".into(),
        locale: None,
    };
    assert_eq!(paid.type_key(), "order.paid");
    assert_eq!(paid.to_sms(), "notifications.order_paid");

    let issued = InvoiceIssuedNotification {
        order_id: "o1".into(),
        invoice_id: "INV-1".into(),
        total_amount: 1_250,
        currency: "USD".into(),
        locale: None,
    };
    assert_eq!(issued.type_key(), "invoice.issued");
    assert_eq!(issued.to_database()["invoice_id"], "INV-1");
}
