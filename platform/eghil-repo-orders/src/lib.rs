//! Orders & Invoicing bounded context — host-side contract.
//!
//! This crate owns the domain shapes (aggregate, value objects, domain events,
//! specifications) and, from Phase 3, the persistence model/store/provider. The
//! HTTP behaviour that exercises them ships as the `app-orders` guest artifact.
//!
//! The aggregate implements the kernel DDD contracts (`Entity`, `AggregateRoot`,
//! `ValueObject`, `DomainEvent`, `Specification`), giving those ports their named
//! production consumer (ADR 0052 §2). The pure domain is anchored on `kernel`
//! alone; the store bridges to the `eghil_foundation` identity/money family at the
//! persistence boundary.

// `result_large_err`: `AppError` is the framework's rich by-value error context
// (see crates/kernel/src/lib.rs). Boxing it would churn every caller signature.
#![allow(clippy::result_large_err)]

pub mod binding;
pub mod events;
pub mod model;
pub mod notifications;
pub mod order;
pub mod provider;
pub mod specifications;
pub mod store;
pub mod value_objects;

pub use binding::OrderBindingResolver;
pub use events::{InvoiceIssued, OrderPaid, OrderPlaced};
pub use model::{invoice_model, order_line_model, order_model};
pub use notifications::{
    InvoiceIssuedNotification, OrderPaidNotification, OrderPlacedNotification,
};
pub use order::{Order, OrderId, OrderLine, OrderStatus};
pub use provider::ModuleProvider;
pub use specifications::{HasLines, HighValueOrder, IsInvoiced, IsPaid};
pub use store::OrderStore;
pub use value_objects::{Email, Money, Quantity};

/// The kernel DDD contracts the aggregate implements, re-exported so the guest
/// can drive the aggregate (`version`/`pending_events`/`id`) and bridge its
/// errors without depending on `kernel` directly — the contract is the guest's
/// only domain dependency (ADR 0020: the kernel never links the behaviour).
pub use kernel::domain::{AggregateRoot, DomainEvent, Entity};
pub use kernel::error::{code as kernel_codes, AppError as KernelError};
pub use kernel::identity::TenantId as KernelTenantId;

/// Qualified operation ids (`module.capability`) the guest handlers declare and
/// the graph compiles. The `module.toml` capability keys are the short names;
/// these are the ids the engine authorizes against.
pub const OP_PLACE: &str = "orders.place";
pub const OP_PAY: &str = "orders.pay";
pub const OP_ISSUE_INVOICE: &str = "orders.issue_invoice";
pub const OP_GET: &str = "orders.get";
pub const OP_LIST: &str = "orders.list";

/// Domain event names this module declares. The sidecar `[[events]]` list, the
/// aggregate's `DomainEvent::event_type` and the notification def `type_key`
/// must all agree with these.
pub const EVENT_ORDER_PLACED: &str = "order.placed";
pub const EVENT_ORDER_PAID: &str = "order.paid";
pub const EVENT_INVOICE_ISSUED: &str = "invoice.issued";

/// Model names this module registers binding resolvers for in `route.bindings`
/// (static knowledge for the GRAPH-BINDING-RESOLVER gate; production
/// registration happens in `Provider::init`).
pub const REGISTERED_BINDING_MODELS: &[&str] = &["Order"];
