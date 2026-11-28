//! Integration tests for TransactionalOutboxCoordinator and Unit-of-Work (P4.2).

use application::outbox::{OutboxSink, TransactionalOutboxCoordinator, UnitOfWorkContext};
use kernel::domain::{
    AggregateRoot, BufferState, DomainEvent, Entity, EventBuffer, GenericDomainEvent,
};
use kernel::error::AppError;
use kernel::identity::TenantId;
use uuid::Uuid;

#[derive(Default)]
struct MockUnitOfWork {
    pub outbox_records: Vec<(Uuid, String, Option<String>)>,
    pub fail_outbox: bool,
    pub fail_commit: bool,
    pub committed: bool,
    pub rolled_back: bool,
}

impl OutboxSink for MockUnitOfWork {
    fn append_outbox_event(
        &mut self,
        event_id: Uuid,
        event_type: &str,
        tenant_id: Option<String>,
        _aggregate_type: Option<&str>,
        _aggregate_id: Option<&str>,
        _aggregate_version: Option<u64>,
        _payload: Vec<u8>,
    ) -> Result<(), AppError> {
        if self.fail_outbox {
            return Err(AppError::persistence("Simulated outbox disk failure"));
        }
        self.outbox_records
            .push((event_id, event_type.to_string(), tenant_id));
        Ok(())
    }
}

impl UnitOfWorkContext for MockUnitOfWork {
    fn commit_transaction(&mut self) -> Result<(), AppError> {
        if self.fail_commit {
            return Err(AppError::persistence(
                "Simulated transaction commit deadlock",
            ));
        }
        self.committed = true;
        Ok(())
    }

    fn rollback_transaction(&mut self) -> Result<(), AppError> {
        self.rolled_back = true;
        Ok(())
    }
}

struct TestOrderAggregate {
    pub id: String,
    pub version: u64,
    pub events: EventBuffer,
}

impl Entity for TestOrderAggregate {
    type Id = String;
    fn id(&self) -> &Self::Id {
        &self.id
    }
}

impl AggregateRoot for TestOrderAggregate {
    fn version(&self) -> u64 {
        self.version
    }

    fn pending_events(&self) -> &[Box<dyn DomainEvent>] {
        self.events.events()
    }

    fn clear_events(&mut self) {
        self.events.clear();
    }

    fn stage_events(&mut self, batch_id: Uuid) -> Result<(), AppError> {
        self.events.stage(batch_id)
    }

    fn acknowledge_events(&mut self, batch_id: Uuid) {
        let _ = self.events.acknowledge(batch_id);
    }

    fn retain_events(&mut self, batch_id: Uuid) {
        self.events.retain(batch_id);
    }
}

#[test]
fn test_coordinator_successful_atomic_commit() {
    let tenant = TenantId::new();
    let mut order = TestOrderAggregate {
        id: "ord-100".into(),
        version: 1,
        events: EventBuffer::new(),
    };

    let ev1 = GenericDomainEvent::new("order.placed", 1000, Some(tenant), vec![1, 2]);
    let ev2 = GenericDomainEvent::new("order.item_added", 1001, Some(tenant), vec![3, 4]);
    order.events.record(ev1);
    order.events.record(ev2);
    assert_eq!(order.pending_events().len(), 2);

    let mut uow = MockUnitOfWork::default();

    let res =
        TransactionalOutboxCoordinator::persist_with_outbox(&mut order, &mut uow, |_agg, _uow| {
            Ok(())
        });

    assert!(res.is_ok(), "Persistence coordination must succeed");
    assert!(uow.committed, "Transaction must be committed");
    assert!(!uow.rolled_back, "Transaction must not be rolled back");
    assert_eq!(
        uow.outbox_records.len(),
        2,
        "Outbox records must be recorded"
    );
    assert!(
        order.pending_events().is_empty(),
        "Events must be cleared post-commit"
    );
    assert_eq!(order.events.state(), BufferState::Acknowledged);
}

#[test]
fn test_coordinator_repository_save_failure_rolls_back_and_retains_events() {
    let tenant = TenantId::new();
    let mut order = TestOrderAggregate {
        id: "ord-200".into(),
        version: 1,
        events: EventBuffer::new(),
    };

    let ev = GenericDomainEvent::new("order.placed", 1000, Some(tenant), vec![1, 2]);
    let original_id = ev.event_id;
    order.events.record(ev);

    let mut uow = MockUnitOfWork::default();

    // Repository save fails (e.g. optimistic concurrency CAS error)
    let res =
        TransactionalOutboxCoordinator::persist_with_outbox(&mut order, &mut uow, |_agg, _uow| {
            Err(AppError::conflict("Optimistic concurrency CAS conflict"))
        });

    assert!(res.is_err(), "Must report failure");
    assert!(!uow.committed, "Must not commit transaction");
    assert!(uow.rolled_back, "Must roll back transaction");
    assert!(
        uow.outbox_records.is_empty(),
        "Must not write outbox records"
    );

    // ZERO EVENT LOSS: events are preserved in memory with stable identity
    assert_eq!(order.pending_events().len(), 1);
    assert_eq!(order.events.state(), BufferState::Retained);
    assert_eq!(order.pending_events()[0].event_id(), original_id);
}

#[test]
fn test_coordinator_outbox_append_failure_rolls_back_and_retains() {
    let tenant = TenantId::new();
    let mut order = TestOrderAggregate {
        id: "ord-300".into(),
        version: 1,
        events: EventBuffer::new(),
    };

    let ev = GenericDomainEvent::new("order.placed", 1000, Some(tenant), vec![1]);
    order.events.record(ev);

    let mut uow = MockUnitOfWork {
        fail_outbox: true,
        ..Default::default()
    };

    let res =
        TransactionalOutboxCoordinator::persist_with_outbox(&mut order, &mut uow, |_agg, _uow| {
            Ok(())
        });

    assert!(res.is_err());
    assert!(!uow.committed);
    assert!(uow.rolled_back);
    assert_eq!(
        order.pending_events().len(),
        1,
        "Must retain events for retry"
    );
    assert_eq!(order.events.state(), BufferState::Retained);
}

#[test]
fn test_coordinator_transaction_commit_failure_rolls_back_and_retains() {
    let tenant = TenantId::new();
    let mut order = TestOrderAggregate {
        id: "ord-400".into(),
        version: 1,
        events: EventBuffer::new(),
    };

    let ev = GenericDomainEvent::new("order.placed", 1000, Some(tenant), vec![1]);
    order.events.record(ev);

    let mut uow = MockUnitOfWork {
        fail_commit: true,
        ..Default::default()
    };

    let res =
        TransactionalOutboxCoordinator::persist_with_outbox(&mut order, &mut uow, |_agg, _uow| {
            Ok(())
        });

    assert!(res.is_err());
    assert!(!uow.committed);
    assert!(uow.rolled_back);
    assert_eq!(
        order.pending_events().len(),
        1,
        "Must retain events for retry"
    );
    assert_eq!(order.events.state(), BufferState::Retained);
}

#[test]
fn test_coordinator_retry_after_rollback_succeeds_without_event_loss() {
    let tenant = TenantId::new();
    let mut order = TestOrderAggregate {
        id: "ord-500".into(),
        version: 1,
        events: EventBuffer::new(),
    };

    let ev = GenericDomainEvent::new("order.placed", 1000, Some(tenant), vec![1, 2]);
    let original_id = ev.event_id;
    order.events.record(ev);

    // Attempt 1: Transient commit error
    let mut uow1 = MockUnitOfWork {
        fail_commit: true,
        ..Default::default()
    };
    let err1 =
        TransactionalOutboxCoordinator::persist_with_outbox(&mut order, &mut uow1, |_, _| Ok(()));
    assert!(err1.is_err());
    assert_eq!(order.events.state(), BufferState::Retained);
    assert_eq!(order.pending_events().len(), 1);

    // Attempt 2: Retry succeeds
    let mut uow2 = MockUnitOfWork::default();
    let res2 =
        TransactionalOutboxCoordinator::persist_with_outbox(&mut order, &mut uow2, |_, _| Ok(()));
    assert!(res2.is_ok(), "Retry must succeed");
    assert!(uow2.committed);
    assert_eq!(uow2.outbox_records.len(), 1);
    assert_eq!(
        uow2.outbox_records[0].0, original_id,
        "Event identity must be preserved across retries"
    );
    assert!(order.pending_events().is_empty());
    assert_eq!(order.events.state(), BufferState::Acknowledged);
}
