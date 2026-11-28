//! AggregateRoot trait and event buffering mechanics.

use super::entity::Entity;
use super::event::DomainEvent;
use crate::error::AppError;
use uuid::Uuid;

/// Buffer state tracking the transactional lifecycle of domain events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BufferState {
    /// Normal recording state; new events can be added.
    Recorded,
    /// Events are staged for persistence under an atomic batch transaction.
    PendingPersistence(Uuid),
    /// Staged events were successfully committed and acknowledged.
    Acknowledged,
    /// Persistence failed or transaction rolled back; events retained for retry.
    Retained,
}

impl Default for BufferState {
    fn default() -> Self {
        BufferState::Recorded
    }
}

/// An Aggregate Root is the primary entry point to an aggregate consistency boundary.
pub trait AggregateRoot: Entity {
    /// Monotonically increasing version used for optimistic concurrency control (CAS).
    fn version(&self) -> u64;

    /// The list of pending domain events raised during aggregate operations.
    fn pending_events(&self) -> &[Box<dyn DomainEvent>];

    /// Clear all recorded pending events after successful persistence.
    fn clear_events(&mut self);

    /// Stage pending events for atomic persistence with a specific transaction batch ID.
    fn stage_events(&mut self, batch_id: Uuid) -> Result<(), AppError> {
        let _ = batch_id;
        Ok(())
    }

    /// Acknowledge events after verified database transaction commit.
    fn acknowledge_events(&mut self, batch_id: Uuid) {
        let _ = batch_id;
        self.clear_events();
    }

    /// Retain events after failed persistence or transaction rollback.
    fn retain_events(&mut self, batch_id: Uuid) {
        let _ = batch_id;
    }
}

/// Helper struct for aggregates to manage pending domain events cleanly
/// with a 3-state staged lifecycle (Recorded -> PendingPersistence -> Acknowledged/Retained).
#[derive(Default)]
pub struct EventBuffer {
    events: Vec<Box<dyn DomainEvent>>,
    state: BufferState,
    staged_batch_id: Option<Uuid>,
}

impl EventBuffer {
    pub fn new() -> Self {
        Self {
            events: Vec::new(),
            state: BufferState::Recorded,
            staged_batch_id: None,
        }
    }

    /// Record a new domain event. Transitions state to `BufferState::Recorded`.
    pub fn record(&mut self, event: impl DomainEvent) {
        self.events.push(Box::new(event));
        self.state = BufferState::Recorded;
    }

    /// Record a boxed domain event. Transitions state to `BufferState::Recorded`.
    pub fn record_boxed(&mut self, event: Box<dyn DomainEvent>) {
        self.events.push(event);
        self.state = BufferState::Recorded;
    }

    /// Access all pending domain events.
    pub fn events(&self) -> &[Box<dyn DomainEvent>] {
        &self.events
    }

    /// Current transactional buffer state.
    pub fn state(&self) -> BufferState {
        self.state
    }

    /// Stages pending events for atomic persistence under `batch_id`.
    /// Transitions state from `Recorded` or `Retained` to `PendingPersistence(batch_id)`.
    pub fn stage(&mut self, batch_id: Uuid) -> Result<(), AppError> {
        if self.events.is_empty() {
            return Ok(());
        }
        self.state = BufferState::PendingPersistence(batch_id);
        self.staged_batch_id = Some(batch_id);
        Ok(())
    }

    /// Confirms that the staged batch was persisted in the database transaction.
    /// Clears the events and transitions state to `Acknowledged`.
    pub fn acknowledge(&mut self, batch_id: Uuid) -> Result<(), AppError> {
        if let Some(staged) = self.staged_batch_id {
            if staged != batch_id {
                return Err(AppError::conflict(format!(
                    "Cannot acknowledge batch {batch_id}: expected staged batch {staged}"
                )));
            }
        }
        self.events.clear();
        self.state = BufferState::Acknowledged;
        self.staged_batch_id = None;
        Ok(())
    }

    /// Retains events after a failed database commit or transaction rollback.
    /// Resets state to `Retained` so events can be retried without silent loss.
    pub fn retain(&mut self, batch_id: Uuid) {
        if self.staged_batch_id == Some(batch_id) {
            self.state = BufferState::Retained;
            self.staged_batch_id = None;
        }
    }

    /// Clear all pending events.
    pub fn clear(&mut self) {
        self.events.clear();
        self.state = BufferState::Recorded;
        self.staged_batch_id = None;
    }

    /// Check if there are any pending events.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Count of pending events.
    pub fn len(&self) -> usize {
        self.events.len()
    }
}
