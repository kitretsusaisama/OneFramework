//! # kelson-testkit — testkit v1 (item 28, L58)
//!
//! The shared testing surface for Kelson modules: an HTTP harness (TestApp),
//! port fakes (queue/mail/storage), deterministic time, factory primitives,
//! and assert helpers for the observable side effects of an execution:
//! deltas, audit records, outbox events and query budgets (assert_queries!).
//!
//! Layer rule (STAGE-0-SPEC §3): the Testing class may depend on platform
//! layers but never on runtime binaries — TestApp takes a router built from
//! primitives; nothing here imports kelson-demo or kelson-worker.

mod app;
mod factories;
mod fakes;
pub mod live;
mod queries;
mod time;

pub use app::{TestApp, TestRequest, TestResponse, ViewRecorder, ACTOR_HEADER, TENANT_HEADER};
pub use factories::{
    sample_event, sample_job, EventFactory, Factory, JobFactory, ModelFactory, Sequence,
};
pub use fakes::{
    assert_delta, assert_event, AuditRecorder, CacheFake, EventFake, FakeMail, FakeQueue,
    FakeSearch, FakeStorage, MailFake, MailMessage, NotificationFake, QueueFake, StorageFake,
};
pub use eghil_models::{ModelDef, ModelStore, Record};
pub use eghil_search::{
    HybridQuery, Index, SearchDocument, SearchEngine, SearchQuery, SearchResult, VectorQuery,
};
pub use time::{advance, freeze_time, travel, travel_to};

// Convenience re-exports so tests get one import root.
pub use eghil_caching::CachePort;
pub use eghil_event::{InMemoryOutbox, OutboxEvent};
pub use eghil_execution::{AuditRecord, InMemoryBackend, QueryTap};
pub use eghil_http_client::{HttpClientPort, HttpFake, HttpRequest, HttpResponse};
pub use eghil_jobs::{DurableJob, InMemoryJobStore, JobStatus, JobStore};
pub use eghil_notifications::{
    Channel, DispatchRecord, MailPort, Mailable, NotificationContext, NotificationDef, NotifyHub,
    NotifyMessage,
};
pub use eghil_storage::{ObjectRef, StoragePort};
