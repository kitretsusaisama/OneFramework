//! Domain invariant suite for the Orders & Invoicing bounded context.
//!
//! Exercises the real aggregate behaviour: lifecycle guards, optimistic
//! concurrency (stale -> conflict, no mutation on failure), value-object
//! validation and arithmetic, domain-event collection/payload/tenant scope,
//! serde re-validation, and specification composition. These are the business
//! rules the guest handlers and the persistence store rely on.

use eghil_orders_contract::{
    Email, HasLines, HighValueOrder, IsInvoiced, IsPaid, Money, Order, OrderId, OrderLine,
    OrderStatus, Quantity,
};
use kernel::domain::{
    AggregateRoot, AndSpecification, Entity, NotSpecification, OrSpecification, Specification,
    ValueObject,
};
use kernel::error::{code, ErrorCategory};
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
fn draft() -> Order {
    Order::draft(OrderId::new(), TenantId::new(), buyer(), "USD").unwrap()
}
fn draft_with_line() -> Order {
    let mut o = draft();
    o.add_line(1, line("l1", "SKU-A", 2, 500)).unwrap();
    o
}

// --- Value objects ---------------------------------------------------------

#[test]
fn money_validation_and_structural_equality() {
    assert!(usd(1000).validate().is_ok());
    assert_eq!(usd(1000), usd(1000), "value objects compare by structure");
    assert_ne!(usd(1000), usd(1001));

    let negative = Money::new(-1, "USD").unwrap_err();
    assert_eq!(negative.code, code::VALIDATION);
    let bad_currency = Money::new(100, "usd").unwrap_err(); // lowercase rejected
    assert_eq!(bad_currency.code, code::VALIDATION);
    let long_currency = Money::new(100, "USDD").unwrap_err();
    assert_eq!(long_currency.code, code::VALIDATION);
}

#[test]
fn money_arithmetic_currency_consistency_and_overflow() {
    let a = usd(1000);
    let b = usd(250);
    assert_eq!(a.checked_add(&b).unwrap().amount(), 1250);

    let eur = Money::new(100, "EUR").unwrap();
    let mismatch = a.checked_add(&eur).unwrap_err();
    assert_eq!(mismatch.code, code::VALIDATION);

    let max = Money::new(i64::MAX, "USD").unwrap();
    assert_eq!(max.checked_add(&usd(1)).unwrap_err().code, code::VALIDATION);
    assert_eq!(
        max.mul_quantity(Quantity::new(2).unwrap())
            .unwrap_err()
            .code,
        code::VALIDATION
    );
    assert_eq!(
        usd(500)
            .mul_quantity(Quantity::new(3).unwrap())
            .unwrap()
            .amount(),
        1500
    );
}

#[test]
fn quantity_must_be_positive() {
    assert!(Quantity::new(1).unwrap().validate().is_ok());
    let zero = Quantity::new(0).unwrap_err();
    assert_eq!(zero.code, code::VALIDATION);
    assert_eq!(Quantity::new(7).unwrap().get(), 7);
}

#[test]
fn email_validation_fail_closed() {
    assert!(buyer().validate().is_ok());
    assert_eq!(buyer().as_str(), "buyer@acme.corp");
    for bad in [
        "no-at-sign",
        "a@b",       // undotted domain
        "a@@b.com",  // two @
        "@b.com",    // empty local
        "a@.com",    // leading dot
        "a@b..com",  // double dot
        "a b@c.com", // whitespace
        "a@b.com ",  // trailing whitespace
    ] {
        let err = Email::new(bad).unwrap_err();
        assert_eq!(
            err.code,
            code::VALIDATION,
            "accepted malformed email {bad:?}"
        );
    }
}

#[test]
fn vo_serde_roundtrip_revalidates_on_deserialize() {
    let money = usd(1250);
    let json = serde_json::to_string(&money).unwrap();
    assert_eq!(json, r#"{"amount":1250,"currency":"USD"}"#);
    assert_eq!(serde_json::from_str::<Money>(&json).unwrap(), money);
    // Deserialization must re-run the constructor guards, not bypass them.
    assert!(serde_json::from_str::<Money>(r#"{"amount":-5,"currency":"USD"}"#).is_err());
    assert!(serde_json::from_str::<Money>(r#"{"amount":5,"currency":"xx"}"#).is_err());

    assert_eq!(
        serde_json::to_string(&Quantity::new(3).unwrap()).unwrap(),
        "3"
    );
    assert!(serde_json::from_str::<Quantity>("0").is_err());
    assert_eq!(serde_json::from_str::<Quantity>("3").unwrap().get(), 3);

    assert_eq!(
        serde_json::to_string(&buyer()).unwrap(),
        "\"buyer@acme.corp\""
    );
    assert!(serde_json::from_str::<Email>("\"bad\"").is_err());

    let l = line("l1", "SKU-A", 2, 500);
    let lj = serde_json::to_string(&l).unwrap();
    assert_eq!(serde_json::from_str::<OrderLine>(&lj).unwrap(), l);
}

// --- Aggregate lifecycle ---------------------------------------------------

#[test]
fn lifecycle_draft_to_invoiced_happy_path() {
    let tenant = TenantId::new();
    let id = OrderId::new();
    let mut o = Order::draft(id, tenant, buyer(), "USD").unwrap();
    assert_eq!(o.version(), 1);
    assert_eq!(o.status(), OrderStatus::Draft);
    assert_eq!(o.id(), &id);
    assert!(
        o.pending_events().is_empty(),
        "a draft raises no business event"
    );

    o.add_line(1, line("l1", "SKU-A", 2, 500)).unwrap(); // 1000
    o.add_line(2, line("l2", "SKU-B", 1, 250)).unwrap(); // +250
    assert_eq!(o.version(), 3);
    assert_eq!(o.total().unwrap().amount(), 1250);

    o.place(3, 1_000).unwrap();
    assert_eq!(o.status(), OrderStatus::Placed);
    assert_eq!(o.version(), 4);
    o.pay(4, 2_000).unwrap();
    assert_eq!(o.status(), OrderStatus::Paid);
    assert_eq!(o.version(), 5);
    o.issue_invoice(5, "inv-001", 3_000).unwrap();
    assert_eq!(o.status(), OrderStatus::Invoiced);
    assert_eq!(o.version(), 6);
    assert_eq!(o.invoice_id(), Some("inv-001"));

    let events = o.pending_events();
    assert_eq!(events.len(), 3);
    assert_eq!(events[0].event_type(), "order.placed");
    assert_eq!(events[1].event_type(), "order.paid");
    assert_eq!(events[2].event_type(), "invoice.issued");
    for e in events {
        assert_eq!(e.tenant_id(), Some(&tenant));
        assert_eq!(e.schema_version(), 1);
    }
    assert_eq!(events[0].occurred_at(), 1_000);
    assert_eq!(events[2].occurred_at(), 3_000);
}

#[test]
fn place_requires_at_least_one_line() {
    let mut o = draft();
    let err = o.place(1, 1_000).unwrap_err();
    assert_eq!(err.code, code::WORKFLOW);
    assert_eq!(o.status(), OrderStatus::Draft);
    assert_eq!(o.version(), 1, "failed place must not bump version");
    assert!(o.pending_events().is_empty());
}

#[test]
fn pay_requires_placed_status() {
    let mut o = draft_with_line(); // Draft, version 2
    let err = o.pay(2, 1_000).unwrap_err();
    assert_eq!(err.code, code::WORKFLOW);
    assert_eq!(o.status(), OrderStatus::Draft);
    assert_eq!(o.version(), 2);
}

#[test]
fn invoice_requires_paid_status() {
    let mut o = draft_with_line();
    o.place(2, 1_000).unwrap(); // Placed, version 3
    let err = o.issue_invoice(3, "inv-x", 2_000).unwrap_err();
    assert_eq!(err.code, code::WORKFLOW);
    assert_eq!(o.status(), OrderStatus::Placed);
    assert!(o.invoice_id().is_none());
    assert_eq!(o.version(), 3);
}

#[test]
fn add_line_requires_draft_status() {
    let mut o = draft_with_line();
    o.place(2, 1_000).unwrap(); // Placed, version 3
    let err = o.add_line(3, line("l2", "SKU-B", 1, 100)).unwrap_err();
    assert_eq!(err.code, code::WORKFLOW);
    assert_eq!(o.lines().len(), 1, "no line added to a placed order");
    assert_eq!(o.version(), 3);
}

#[test]
fn line_currency_must_match_order_currency() {
    let mut o = draft(); // USD
    let eur_line = OrderLine::new(
        "l1",
        "SKU-EU",
        Quantity::new(1).unwrap(),
        Money::new(100, "EUR").unwrap(),
    );
    let err = o.add_line(1, eur_line).unwrap_err();
    assert_eq!(err.code, code::VALIDATION);
    assert!(o.lines().is_empty());
    assert_eq!(o.version(), 1);
}

// --- Optimistic concurrency ------------------------------------------------

#[test]
fn stale_version_rejected_without_mutation() {
    let mut o = draft_with_line(); // version 2
    let err = o.place(1, 1_000).unwrap_err(); // expected 1, current 2
    assert_eq!(err.code, code::STALE_REVISION);
    assert_eq!(err.category, ErrorCategory::Conflict);
    assert_eq!(o.version(), 2, "stale write must not mutate version");
    assert_eq!(o.status(), OrderStatus::Draft);
    assert!(
        o.pending_events().is_empty(),
        "stale write must not raise events"
    );
}

#[test]
fn double_pay_is_a_conflict() {
    let mut o = draft_with_line();
    o.place(2, 1_000).unwrap(); // version 3
    o.pay(3, 2_000).unwrap(); // version 4, Paid
                              // Replaying pay with the now-stale version 3 is rejected.
    let err = o.pay(3, 2_500).unwrap_err();
    assert_eq!(err.code, code::STALE_REVISION);
    assert_eq!(o.version(), 4);
    assert_eq!(o.status(), OrderStatus::Paid);
    // Only one OrderPaid event despite the replay attempt.
    let paid = o
        .pending_events()
        .iter()
        .filter(|e| e.event_type() == "order.paid")
        .count();
    assert_eq!(paid, 1);
}

// --- Domain events / outbox bridge contract --------------------------------

#[test]
fn event_payload_is_serializable_and_tenant_scoped() {
    let tenant = TenantId::new();
    let mut o = Order::draft(OrderId::new(), tenant, buyer(), "USD").unwrap();
    o.add_line(1, line("l1", "SKU-A", 2, 500)).unwrap();
    o.place(2, 1_000).unwrap();

    let event = &o.pending_events()[0];
    assert_eq!(event.event_type(), "order.placed");
    let payload = event.payload();
    assert!(!payload.is_empty(), "outbox bridge needs a real payload");
    let v: serde_json::Value = serde_json::from_slice(&payload).unwrap();
    assert_eq!(v["total"]["amount"], 1000);
    assert_eq!(v["total"]["currency"], "USD");
    assert_eq!(v["tenant_id"], tenant.to_string());
    assert_eq!(v["occurred_at"], 1_000);

    // Draining after persistence clears the buffer.
    o.clear_events();
    assert!(o.pending_events().is_empty());
}

// --- Specifications --------------------------------------------------------

#[test]
fn specification_composites_over_orders() {
    let mut rich = draft();
    rich.add_line(1, line("l1", "SKU-LUX", 1, 15_000)).unwrap();
    rich.place(2, 1_000).unwrap();
    rich.pay(3, 2_000).unwrap(); // Paid, total 15000

    let mut cheap = draft();
    cheap.add_line(1, line("l1", "SKU-CHEAP", 1, 100)).unwrap(); // Draft, total 100

    let high = HighValueOrder {
        threshold: usd(10_000),
    };
    assert!(high.is_satisfied_by(&rich));
    assert!(!high.is_satisfied_by(&cheap));
    assert!(IsPaid.is_satisfied_by(&rich));
    assert!(!IsPaid.is_satisfied_by(&cheap));
    assert!(HasLines.is_satisfied_by(&cheap));
    assert!(!IsInvoiced.is_satisfied_by(&rich));

    let high_and_paid = AndSpecification::new(
        Box::new(HighValueOrder {
            threshold: usd(10_000),
        }),
        Box::new(IsPaid),
    );
    assert!(high_and_paid.is_satisfied_by(&rich));
    assert!(!high_and_paid.is_satisfied_by(&cheap));

    let high_or_paid = OrSpecification::new(
        Box::new(HighValueOrder {
            threshold: usd(10_000),
        }),
        Box::new(IsPaid),
    );
    assert!(high_or_paid.is_satisfied_by(&rich));
    assert!(!high_or_paid.is_satisfied_by(&cheap));

    let not_high = NotSpecification::new(Box::new(HighValueOrder {
        threshold: usd(10_000),
    }));
    assert!(not_high.is_satisfied_by(&cheap));
    assert!(!not_high.is_satisfied_by(&rich));
}

#[test]
fn entity_identity_is_stable_across_attribute_change() {
    let l1 = line("line-1", "SKU-A", 1, 100);
    let l2 = OrderLine::new("line-1", "SKU-MUTATED", Quantity::new(9).unwrap(), usd(999));
    assert_eq!(
        l1.id(),
        l2.id(),
        "entities match by identity, not attributes"
    );
    let l3 = line("line-2", "SKU-A", 1, 100);
    assert_ne!(l1.id(), l3.id());
}
