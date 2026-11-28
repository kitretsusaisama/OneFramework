//! Domain-Driven Design (DDD) contracts, primitives, and building blocks.
//!
//! This module contains pure contracts for domain entities, aggregate roots,
//! domain events, value objects, and specifications. It contains zero database
//! or infrastructure dependencies (ADR 0051 / ADR 0052).

pub mod aggregate;
pub mod entity;
pub mod event;
pub mod specification;
pub mod value_object;

pub use aggregate::{AggregateRoot, BufferState, EventBuffer};
pub use entity::{Entity, Identifiable};
pub use event::{DomainEvent, GenericDomainEvent};
pub use specification::{AndSpecification, NotSpecification, OrSpecification, Specification};
pub use value_object::ValueObject;
