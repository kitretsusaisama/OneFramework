//! Domain Event contracts and generic representations.

use crate::identity::TenantId;
use uuid::Uuid;

/// A Domain Event records something that occurred in the domain model.
pub trait DomainEvent: Send + Sync + 'static {
    /// The unique domain identifier for the event kind (e.g. "order.created").
    fn event_type(&self) -> &'static str;

    /// Schema revision version for event schema evolution.
    fn schema_version(&self) -> u32 {
        1
    }

    /// Unique event identifier (UUIDv7 by default).
    fn event_id(&self) -> Uuid {
        Uuid::now_v7()
    }

    /// Unix millisecond timestamp when the event occurred.
    fn occurred_at(&self) -> i64;

    /// The tenant scope under which the event occurred, if applicable.
    fn tenant_id(&self) -> Option<&TenantId> {
        None
    }

    /// Associated aggregate ID if part of an aggregate stream.
    fn aggregate_id(&self) -> Option<&str> {
        None
    }

    /// Associated aggregate type name if part of an aggregate stream.
    fn aggregate_type(&self) -> Option<&str> {
        None
    }

    /// Aggregate version at the time of event recording.
    fn aggregate_version(&self) -> Option<u64> {
        None
    }

    /// Monotonic event sequence within the aggregate stream.
    fn event_sequence(&self) -> Option<u64> {
        None
    }

    /// Serialized event body for the transactional outbox. The bridge reads this
    /// from `dyn DomainEvent` without downcasting. Signal-only events carry no
    /// body (the empty default); events with a payload override it.
    fn payload(&self) -> Vec<u8> {
        Vec::new()
    }
}

/// Generic domain event carrying typed metadata and byte/json payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenericDomainEvent {
    pub event_id: Uuid,
    pub event_type: &'static str,
    pub schema_version: u32,
    pub occurred_at: i64,
    pub tenant_id: Option<TenantId>,
    pub aggregate_id: Option<String>,
    pub aggregate_type: Option<String>,
    pub aggregate_version: Option<u64>,
    pub event_sequence: Option<u64>,
    pub payload: Vec<u8>,
}

impl GenericDomainEvent {
    pub fn new(
        event_type: &'static str,
        occurred_at: i64,
        tenant_id: Option<TenantId>,
        payload: Vec<u8>,
    ) -> Self {
        Self {
            event_id: Uuid::now_v7(),
            event_type,
            schema_version: 1,
            occurred_at,
            tenant_id,
            aggregate_id: None,
            aggregate_type: None,
            aggregate_version: None,
            event_sequence: None,
            payload,
        }
    }

    pub fn with_event_id(mut self, id: Uuid) -> Self {
        self.event_id = id;
        self
    }

    pub fn with_schema_version(mut self, version: u32) -> Self {
        self.schema_version = version;
        self
    }

    pub fn with_aggregate(
        mut self,
        agg_type: impl Into<String>,
        agg_id: impl Into<String>,
        version: u64,
        sequence: u64,
    ) -> Self {
        self.aggregate_type = Some(agg_type.into());
        self.aggregate_id = Some(agg_id.into());
        self.aggregate_version = Some(version);
        self.event_sequence = Some(sequence);
        self
    }
}

impl DomainEvent for GenericDomainEvent {
    fn event_type(&self) -> &'static str {
        self.event_type
    }

    fn schema_version(&self) -> u32 {
        self.schema_version
    }

    fn event_id(&self) -> Uuid {
        self.event_id
    }

    fn occurred_at(&self) -> i64 {
        self.occurred_at
    }

    fn tenant_id(&self) -> Option<&TenantId> {
        self.tenant_id.as_ref()
    }

    fn aggregate_id(&self) -> Option<&str> {
        self.aggregate_id.as_deref()
    }

    fn aggregate_type(&self) -> Option<&str> {
        self.aggregate_type.as_deref()
    }

    fn aggregate_version(&self) -> Option<u64> {
        self.aggregate_version
    }

    fn event_sequence(&self) -> Option<u64> {
        self.event_sequence
    }

    fn payload(&self) -> Vec<u8> {
        self.payload.clone()
    }
}
