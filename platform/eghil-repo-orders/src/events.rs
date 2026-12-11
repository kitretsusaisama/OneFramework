//! Orders domain events. Each implements `kernel::domain::DomainEvent` and is
//! raised into the aggregate's `EventBuffer`. The guest drains `pending_events`
//! and bridges each event's `event_type` + `payload` + tenant to the durable
//! transactional outbox (`eghil_execution::OutboxMessage`), so the kernel event
//! contract has a real production consumer rather than a test-only fixture.

use kernel::domain::DomainEvent;
use kernel::identity::TenantId;
use serde::Serialize;

use crate::order::OrderId;
use crate::value_objects::Money;

/// Raised when a draft order is placed (committed by the customer).
#[derive(Debug, Clone, Serialize)]
pub struct OrderPlaced {
    pub order_id: OrderId,
    pub tenant_id: TenantId,
    pub total: Money,
    pub occurred_at: i64,
}

impl DomainEvent for OrderPlaced {
    fn event_type(&self) -> &'static str {
        "order.placed"
    }
    fn occurred_at(&self) -> i64 {
        self.occurred_at
    }
    fn tenant_id(&self) -> Option<&TenantId> {
        Some(&self.tenant_id)
    }
    fn payload(&self) -> Vec<u8> {
        // Plain scalar struct (Uuid, String, i64, Money): serialization is infallible.
        serde_json::to_vec(self).expect("OrderPlaced is serializable")
    }
}

/// Raised when a placed order is paid.
#[derive(Debug, Clone, Serialize)]
pub struct OrderPaid {
    pub order_id: OrderId,
    pub tenant_id: TenantId,
    pub total: Money,
    pub occurred_at: i64,
}

impl DomainEvent for OrderPaid {
    fn event_type(&self) -> &'static str {
        "order.paid"
    }
    fn occurred_at(&self) -> i64 {
        self.occurred_at
    }
    fn tenant_id(&self) -> Option<&TenantId> {
        Some(&self.tenant_id)
    }
    fn payload(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("OrderPaid is serializable")
    }
}

/// Raised when a paid order is invoiced.
#[derive(Debug, Clone, Serialize)]
pub struct InvoiceIssued {
    pub order_id: OrderId,
    pub tenant_id: TenantId,
    pub invoice_id: String,
    pub total: Money,
    pub occurred_at: i64,
}

impl DomainEvent for InvoiceIssued {
    fn event_type(&self) -> &'static str {
        "invoice.issued"
    }
    fn occurred_at(&self) -> i64 {
        self.occurred_at
    }
    fn tenant_id(&self) -> Option<&TenantId> {
        Some(&self.tenant_id)
    }
    fn payload(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("InvoiceIssued is serializable")
    }
}
