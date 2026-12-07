//! Transactional Outbox Coordinator and Unit-of-Work Bridge (P4.2).
//!
//! Provides atomic persistence guarantees across aggregate state and outbox events:
//! - Events are staged under a unique batch ID before database writes.
//! - Aggregate state and outbox records persist within the same database transaction.
//! - If persistence, outbox append, or transaction commit fails, transaction rolls back
//!   and events are retained in the aggregate's buffer for retry (zero event loss).
//! - Events are acknowledged and cleared only after verified transaction commit.
//!
//! # Scope: in-process reference implementation only
//!
//! This is **not** the production atomic path. A `UnitOfWorkContext` implementation
//! decides what "the same transaction" means, and every implementation in this tree is
//! in-memory. The real one is the engine's `ExecutionBackend`: `PostgresBackend::run`
//! writes domain rows, audit rows and `platform_outbox` rows on one SQL transaction
//! (`crates/adapters/src/database/postgres/tx.rs`, "Canonical cutover" — do not
//! dual-write the legacy `outbox` table), and `MySqlBackend` mirrors it.
//!
//! It survives as the reference example's coordinator
//! (`examples/multi-tenant-saas`). Production code should reach the engine path
//! instead. `ponytail:` two atomicity mechanisms exist; delete this one when the
//! example is ported to `ExecutionUnit::queue_outbox`, not before.

use kernel::domain::AggregateRoot;
use kernel::error::AppError;
use uuid::Uuid;

/// Transactional outbox sink trait implemented by database unit-of-work abstractions.
pub trait OutboxSink {
    fn append_outbox_event(
        &mut self,
        event_id: Uuid,
        event_type: &str,
        tenant_id: Option<String>,
        aggregate_type: Option<&str>,
        aggregate_id: Option<&str>,
        aggregate_version: Option<u64>,
        payload: Vec<u8>,
    ) -> Result<(), AppError>;
}

/// Unit-of-work transactional boundary for atomic domain aggregate & outbox persistence.
pub trait UnitOfWorkContext: OutboxSink {
    fn commit_transaction(&mut self) -> Result<(), AppError>;
    fn rollback_transaction(&mut self) -> Result<(), AppError>;
}

pub struct TransactionalOutboxCoordinator;

impl TransactionalOutboxCoordinator {
    /// Coordinates atomic persistence: stages events, invokes repository persistence,
    /// appends to outbox sink, commits transaction, and acknowledges buffer.
    /// If any step fails, transaction is rolled back and events are retained for retry.
    pub fn persist_with_outbox<A, U, F>(
        aggregate: &mut A,
        uow: &mut U,
        save_fn: F,
    ) -> Result<(), AppError>
    where
        A: AggregateRoot,
        U: UnitOfWorkContext + ?Sized,
        F: FnOnce(&A, &mut U) -> Result<(), AppError>,
    {
        let batch_id = Uuid::now_v7();
        aggregate.stage_events(batch_id)?;

        // 1. Invoke aggregate repository save closure (optimistic concurrency / state persistence)
        if let Err(e) = save_fn(aggregate, uow) {
            aggregate.retain_events(batch_id);
            let _ = uow.rollback_transaction();
            return Err(e);
        }

        // 2. Append all staged events into the same transaction outbox sink
        for event in aggregate.pending_events() {
            let tenant_str = event.tenant_id().map(|t| t.to_string());
            if let Err(e) = uow.append_outbox_event(
                event.event_id(),
                event.event_type(),
                tenant_str,
                event.aggregate_type(),
                event.aggregate_id(),
                event.aggregate_version(),
                event.payload(),
            ) {
                aggregate.retain_events(batch_id);
                let _ = uow.rollback_transaction();
                return Err(e);
            }
        }

        // 3. Commit the unit-of-work transaction atomically
        if let Err(e) = uow.commit_transaction() {
            aggregate.retain_events(batch_id);
            let _ = uow.rollback_transaction();
            return Err(e);
        }

        // 4. Acknowledge events post-commit (clearing them from memory safely)
        aggregate.acknowledge_events(batch_id);
        Ok(())
    }

    /// Executes an arbitrary closure within a unit-of-work transaction,
    /// committing on Ok and rolling back on Err (P6.2 Anti-Duplication Transaction Helper).
    pub fn execute_transaction<U, T, F>(uow: &mut U, operation: F) -> Result<T, AppError>
    where
        U: UnitOfWorkContext + ?Sized,
        F: FnOnce(&mut U) -> Result<T, AppError>,
    {
        match operation(uow) {
            Ok(val) => {
                uow.commit_transaction()?;
                Ok(val)
            }
            Err(e) => {
                let _ = uow.rollback_transaction();
                Err(e)
            }
        }
    }
}
