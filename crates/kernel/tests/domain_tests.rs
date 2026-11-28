//! Domain-Driven Design (DDD) contracts and building blocks tests.

use kernel::domain::{
    AggregateRoot, AndSpecification, BufferState, DomainEvent, Entity, EventBuffer,
    GenericDomainEvent, NotSpecification, OrSpecification, Specification, ValueObject,
};
use kernel::error::AppError;
use kernel::identity::TenantId;

// 1. Entity and Identifiable test model
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct OrderId(String);

#[derive(Debug, Clone)]
#[allow(dead_code)]
struct OrderItem {
    id: String,
    product_sku: String,
    quantity: u32,
}

impl Entity for OrderItem {
    type Id = String;
    fn id(&self) -> &Self::Id {
        &self.id
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Money {
    amount_cents: u64,
    currency: String,
}

impl ValueObject for Money {
    fn validate(&self) -> Result<(), AppError> {
        if self.currency.len() != 3 {
            return Err(AppError::validation(
                "Currency code must be a 3-letter ISO code",
            ));
        }
        Ok(())
    }
}

struct OrderAggregate {
    id: OrderId,
    version: u64,
    tenant_id: TenantId,
    items: Vec<OrderItem>,
    total: Money,
    events: EventBuffer,
}

impl Entity for OrderAggregate {
    type Id = OrderId;
    fn id(&self) -> &Self::Id {
        &self.id
    }
}

impl AggregateRoot for OrderAggregate {
    fn version(&self) -> u64 {
        self.version
    }

    fn pending_events(&self) -> &[Box<dyn DomainEvent>] {
        self.events.events()
    }

    fn clear_events(&mut self) {
        self.events.clear();
    }
}

impl OrderAggregate {
    pub fn new(id: OrderId, tenant_id: TenantId, currency: &str) -> Result<Self, AppError> {
        let total = Money {
            amount_cents: 0,
            currency: currency.to_string(),
        };
        total.validate()?;

        let mut events = EventBuffer::new();
        events.record(GenericDomainEvent::new(
            "order.created",
            1700000000000,
            Some(tenant_id),
            id.0.as_bytes().to_vec(),
        ));

        Ok(Self {
            id,
            version: 1,
            tenant_id,
            items: Vec::new(),
            total,
            events,
        })
    }

    pub fn add_item(
        &mut self,
        expected_version: u64,
        sku: &str,
        qty: u32,
        price_cents: u64,
    ) -> Result<(), AppError> {
        // Optimistic concurrency control (OCC / CAS)
        if self.version != expected_version {
            return Err(AppError::conflict(format!(
                "Stale aggregate mutation: expected version {}, found {}",
                expected_version, self.version
            )));
        }

        self.items.push(OrderItem {
            id: format!("{}-item-{}", self.id.0, self.items.len() + 1),
            product_sku: sku.to_string(),
            quantity: qty,
        });
        self.total.amount_cents += price_cents * (qty as u64);
        self.version += 1;

        self.events.record(GenericDomainEvent::new(
            "order.item_added",
            1700000000100,
            Some(self.tenant_id),
            sku.as_bytes().to_vec(),
        ));

        Ok(())
    }
}

#[test]
fn test_entity_id_and_equality() {
    let item1 = OrderItem {
        id: "item-001".to_string(),
        product_sku: "SKU-A".to_string(),
        quantity: 2,
    };
    let item2 = OrderItem {
        id: "item-001".to_string(),
        product_sku: "SKU-A-MUTATED".to_string(),
        quantity: 5,
    };
    let item3 = OrderItem {
        id: "item-002".to_string(),
        product_sku: "SKU-A".to_string(),
        quantity: 2,
    };

    assert_eq!(
        item1.id(),
        item2.id(),
        "Entities with same ID match identity"
    );
    assert_ne!(item1.id(), item3.id(), "Entities with different ID differ");
}

#[test]
fn test_value_object_validation_and_equality() {
    let valid_money = Money {
        amount_cents: 1000,
        currency: "USD".to_string(),
    };
    assert!(valid_money.validate().is_ok());

    let invalid_money = Money {
        amount_cents: 1000,
        currency: "US_DOLLAR".to_string(),
    };
    let err = invalid_money.validate().unwrap_err();
    assert!(err.to_string().contains("3-letter ISO code"));

    let money_clone = valid_money.clone();
    assert_eq!(
        valid_money, money_clone,
        "Value objects compare by structural value"
    );
}

#[test]
fn test_aggregate_root_versioning_and_concurrency() {
    let tenant_id = TenantId::new();
    let mut order = OrderAggregate::new(OrderId("ord-101".into()), tenant_id, "USD").unwrap();
    assert_eq!(order.version(), 1);

    // Valid update with matching expected version
    let res = order.add_item(1, "SKU-1", 1, 500);
    assert!(res.is_ok());
    assert_eq!(order.version(), 2);

    // Stale write rejection (expected version 1, current is 2)
    let stale_err = order.add_item(1, "SKU-2", 1, 500).unwrap_err();
    assert!(stale_err.to_string().contains("Stale aggregate mutation"));
    assert_eq!(
        order.version(),
        2,
        "Failed concurrent write does not mutate version"
    );
}

#[test]
fn test_aggregate_domain_events_collection() {
    let tenant_id = TenantId::new();
    let mut order = OrderAggregate::new(OrderId("ord-202".into()), tenant_id, "EUR").unwrap();
    assert_eq!(order.pending_events().len(), 1);
    assert_eq!(order.pending_events()[0].event_type(), "order.created");
    assert_eq!(order.pending_events()[0].tenant_id(), Some(&tenant_id));

    order.add_item(1, "SKU-XYZ", 3, 200).unwrap();
    assert_eq!(order.pending_events().len(), 2);
    assert_eq!(order.pending_events()[1].event_type(), "order.item_added");

    // Clear events after dispatch
    order.clear_events();
    assert!(order.pending_events().is_empty());
}

#[test]
fn test_specification_composite_logic() {
    struct HighValueOrderSpec;
    impl Specification<OrderAggregate> for HighValueOrderSpec {
        fn is_satisfied_by(&self, candidate: &OrderAggregate) -> bool {
            candidate.total.amount_cents >= 10000
        }
    }

    struct HasItemsSpec;
    impl Specification<OrderAggregate> for HasItemsSpec {
        fn is_satisfied_by(&self, candidate: &OrderAggregate) -> bool {
            !candidate.items.is_empty()
        }
    }

    let tenant_id = TenantId::new();
    let mut empty_order = OrderAggregate::new(OrderId("ord-301".into()), tenant_id, "USD").unwrap();
    let mut rich_order = OrderAggregate::new(OrderId("ord-302".into()), tenant_id, "USD").unwrap();
    rich_order.add_item(1, "SKU-LUXURY", 1, 15000).unwrap();

    let high_val = HighValueOrderSpec;

    assert!(!high_val.is_satisfied_by(&empty_order));
    assert!(high_val.is_satisfied_by(&rich_order));

    // AND composite
    let high_val_and_has_items =
        AndSpecification::new(Box::new(HighValueOrderSpec), Box::new(HasItemsSpec));
    assert!(!high_val_and_has_items.is_satisfied_by(&empty_order));
    assert!(high_val_and_has_items.is_satisfied_by(&rich_order));

    // OR composite
    let high_val_or_has_items =
        OrSpecification::new(Box::new(HighValueOrderSpec), Box::new(HasItemsSpec));
    assert!(!high_val_or_has_items.is_satisfied_by(&empty_order));

    empty_order.add_item(1, "SKU-CHEAP", 1, 100).unwrap();
    assert!(high_val_or_has_items.is_satisfied_by(&empty_order));

    // NOT composite
    let not_high_val = NotSpecification::new(Box::new(HighValueOrderSpec));
    assert!(not_high_val.is_satisfied_by(&empty_order));
    assert!(!not_high_val.is_satisfied_by(&rich_order));
}

#[test]
fn test_event_buffer_staged_lifecycle_and_retention() {
    let mut buffer = EventBuffer::new();
    assert_eq!(buffer.state(), BufferState::Recorded);
    assert!(buffer.is_empty());

    let tenant = TenantId::new();
    let ev1 = GenericDomainEvent::new("order.created", 1000, Some(tenant), vec![1, 2, 3]);
    let ev1_id = ev1.event_id;
    let ev2 = GenericDomainEvent::new("order.item_added", 1001, Some(tenant), vec![4, 5, 6]);

    buffer.record(ev1);
    buffer.record(ev2);
    assert_eq!(buffer.len(), 2);
    assert_eq!(buffer.state(), BufferState::Recorded);

    // 1. Stage events for transaction persistence under batch_id_1
    let batch_1 = uuid::Uuid::now_v7();
    buffer.stage(batch_1).expect("Staging must succeed");
    assert_eq!(buffer.events().len(), 2);
    assert_eq!(buffer.state(), BufferState::PendingPersistence(batch_1));

    // 2. Simulate transaction rollback: retain events without silent loss
    buffer.retain(batch_1);
    assert_eq!(buffer.state(), BufferState::Retained);
    assert_eq!(buffer.len(), 2, "Events must not be dropped on rollback");
    assert_eq!(
        buffer.events()[0].event_id(),
        ev1_id,
        "Event identity must be stable"
    );

    // 3. Retry transaction: stage events under batch_id_2
    let batch_2 = uuid::Uuid::now_v7();
    buffer.stage(batch_2).expect("Re-staging must succeed");
    assert_eq!(buffer.events().len(), 2);
    assert_eq!(buffer.state(), BufferState::PendingPersistence(batch_2));

    // 4. Acknowledging with wrong batch_id fails closed
    let wrong_batch = uuid::Uuid::now_v7();
    let err = buffer.acknowledge(wrong_batch);
    assert!(err.is_err(), "Mismatch batch acknowledgement must fail");
    assert_eq!(
        buffer.len(),
        2,
        "Events must remain until correct batch ack"
    );

    // 5. Successful transaction commit: acknowledge with batch_id_2
    buffer
        .acknowledge(batch_2)
        .expect("Correct batch acknowledgement must succeed");
    assert_eq!(buffer.state(), BufferState::Acknowledged);
    assert!(buffer.is_empty(), "Events must be cleared only post-commit");
}
