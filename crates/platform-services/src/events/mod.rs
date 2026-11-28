//! Asynchronous event envelopes, publisher, subscribers, and event bus.

pub mod broker_publisher;
pub mod contract_registry;
pub mod event_bus;
pub mod event_envelope;
pub mod fleet;
pub mod inbox;
pub mod outbox;
pub mod publisher;
pub mod retry;
pub mod subscriber;
pub mod worker;

pub use broker_publisher::{
    BrokerEventPublisher, BrokerPublishFuture, BrokerPublishRequest, BrokerReceipt,
    BrokerTransport, BrokerTransportError,
};
pub use contract_registry::{
    ContractRegistryError, EventCompatibilityPolicy, EventContractRegistry, EventSchema,
    EventSchemaVersion, FieldDefinition,
};
pub use event_bus::EventBus;
pub use event_envelope::{EventEnvelope, EventId};
pub use fleet::{FencedLease, FleetError, WorkerFleetCoordinator, WorkerStatus};
pub use inbox::{ConsumerInbox, ConsumerOutcome, DurableConsumerInbox, InboxError, InboxRecord};
pub use outbox::{
    AtomicDomainContext, DeliveryStatus, InMemoryOutboxStore, OutboxFuture, OutboxRecord,
    OutboxStorage, OutboxStorageError, LOCAL_JOB_ENQUEUE_TOPIC,
};
pub use publisher::{
    EventPublisher, PublishFailure, PublishFailureKind, PublishFuture, PublishOutcomeFuture,
};
pub use retry::{FailureClassifier, FailureKind, RetryPolicy};
pub use subscriber::{EventHandlerFn, EventHandlerFuture};
pub use worker::{RelayWorker, WorkerConfig};
