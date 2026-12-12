//! The Order aggregate root: the consistency boundary of the Orders & Invoicing
//! bounded context. Implements the kernel DDD contracts (`Entity`, `AggregateRoot`)
//! and raises domain events into an `EventBuffer`. Pure domain — no infrastructure
//! dependencies (ADR 0051 / ADR 0052). The persistence adapter rehydrates and
//! stores it; the guest drains its pending events to the transactional outbox.

use kernel::domain::{AggregateRoot, DomainEvent, Entity, EventBuffer};
use kernel::error::AppError;
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::events::{InvoiceIssued, OrderPaid, OrderPlaced};
use crate::value_objects::{Email, Money, Quantity};

/// Strongly typed order identity (UUID v7, time-ordered).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct OrderId(pub Uuid);

impl OrderId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
    pub fn from_uuid(u: Uuid) -> Self {
        Self(u)
    }
    pub fn as_uuid(&self) -> &Uuid {
        &self.0
    }
    pub fn parse(s: &str) -> Result<Self, AppError> {
        Uuid::parse_str(s)
            .map(Self)
            .map_err(|e| AppError::validation(format!("invalid order id '{s}': {e}")))
    }
}

impl Default for OrderId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for OrderId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Order lifecycle. Linear: Draft -> Placed -> Paid -> Invoiced. Each forward
/// transition is guarded and raises exactly one domain event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderStatus {
    Draft,
    Placed,
    Paid,
    Invoiced,
}

impl OrderStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Placed => "placed",
            Self::Paid => "paid",
            Self::Invoiced => "invoiced",
        }
    }

    pub fn parse(s: &str) -> Result<Self, AppError> {
        match s {
            "draft" => Ok(Self::Draft),
            "placed" => Ok(Self::Placed),
            "paid" => Ok(Self::Paid),
            "invoiced" => Ok(Self::Invoiced),
            other => Err(AppError::validation(format!(
                "unknown order status '{other}'"
            ))),
        }
    }
}

/// A line item within an order. An entity local to the Order aggregate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderLine {
    pub id: String,
    pub sku: String,
    pub quantity: Quantity,
    pub unit_price: Money,
}

impl Entity for OrderLine {
    type Id = String;
    fn id(&self) -> &Self::Id {
        &self.id
    }
}

impl OrderLine {
    pub fn new(
        id: impl Into<String>,
        sku: impl Into<String>,
        quantity: Quantity,
        unit_price: Money,
    ) -> Self {
        Self {
            id: id.into(),
            sku: sku.into(),
            quantity,
            unit_price,
        }
    }

    pub fn line_total(&self) -> Result<Money, AppError> {
        self.unit_price.mul_quantity(self.quantity)
    }
}

/// The Order aggregate root.
pub struct Order {
    id: OrderId,
    tenant_id: TenantId,
    status: OrderStatus,
    customer_email: Email,
    currency: [u8; 3],
    lines: Vec<OrderLine>,
    invoice_id: Option<String>,
    version: u64,
    events: EventBuffer,
}

impl std::fmt::Debug for Order {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Order")
            .field("id", &self.id)
            .field("tenant_id", &self.tenant_id)
            .field("status", &self.status)
            .field("version", &self.version)
            .field("lines", &self.lines.len())
            .field("pending_events", &self.events.len())
            .finish()
    }
}

/// Persisted/wire shape: the aggregate state only. Pending domain events are
/// transient (drained to the outbox after commit) and never serialized here.
impl Serialize for Order {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("Order", 8)?;
        state.serialize_field("id", &self.id)?;
        state.serialize_field("tenant_id", &self.tenant_id)?;
        state.serialize_field("status", &self.status)?;
        state.serialize_field("customer_email", &self.customer_email)?;
        state.serialize_field("currency", self.currency_str())?;
        state.serialize_field("lines", &self.lines)?;
        state.serialize_field("invoice_id", &self.invoice_id)?;
        state.serialize_field("version", &self.version)?;
        state.end()
    }
}

impl Entity for Order {
    type Id = OrderId;
    fn id(&self) -> &Self::Id {
        &self.id
    }
}

impl AggregateRoot for Order {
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

impl Order {
    /// Start a draft order. A draft is not yet a business fact, so it raises no
    /// domain event. `currency` is validated as an ISO-4217 code.
    pub fn draft(
        id: OrderId,
        tenant_id: TenantId,
        customer_email: Email,
        currency: &str,
    ) -> Result<Self, AppError> {
        let zero = Money::zero(currency)?;
        Ok(Self {
            id,
            tenant_id,
            status: OrderStatus::Draft,
            customer_email,
            currency: zero.currency(),
            lines: Vec::new(),
            invoice_id: None,
            version: 1,
            events: EventBuffer::new(),
        })
    }

    /// Reconstruct a persisted order (store load). Raises no events and takes
    /// the stored version/status as given; the persistence adapter is the only
    /// caller. `currency` is re-validated as an ISO-4217 code.
    ///
    /// Eight parameters because a stored order has eight columns; a builder
    /// here would only restate them, and rehydration runs once per load.
    #[allow(clippy::too_many_arguments)]
    pub fn rehydrate(
        id: OrderId,
        tenant_id: TenantId,
        status: OrderStatus,
        customer_email: Email,
        currency: &str,
        lines: Vec<OrderLine>,
        invoice_id: Option<String>,
        version: u64,
    ) -> Result<Self, AppError> {
        let zero = Money::zero(currency)?;
        Ok(Self {
            id,
            tenant_id,
            status,
            customer_email,
            currency: zero.currency(),
            lines,
            invoice_id,
            version,
            events: EventBuffer::new(),
        })
    }

    /// Optimistic concurrency gate: a stale expected version is rejected before
    /// any business rule is evaluated, and never mutates the aggregate.
    fn check_version(&self, expected: u64) -> Result<(), AppError> {
        if self.version != expected {
            return Err(AppError::stale_record(format!(
                "stale order mutation: expected version {expected}, found {}",
                self.version
            )));
        }
        Ok(())
    }

    fn require_status(&self, want: OrderStatus, action: &str) -> Result<(), AppError> {
        if self.status != want {
            return Err(AppError::workflow(format!(
                "cannot {action} an order in status '{}': requires '{}'",
                self.status.as_str(),
                want.as_str()
            )));
        }
        Ok(())
    }

    /// Add a line to a draft order. The line currency must match the order's.
    pub fn add_line(&mut self, expected_version: u64, line: OrderLine) -> Result<(), AppError> {
        self.check_version(expected_version)?;
        self.require_status(OrderStatus::Draft, "add a line to")?;
        if line.unit_price.currency() != self.currency {
            return Err(AppError::validation(format!(
                "line currency '{}' differs from order currency '{}'",
                line.unit_price.currency_str(),
                self.currency_str()
            )));
        }
        self.lines.push(line);
        self.version += 1;
        Ok(())
    }

    /// Place a draft order. Requires at least one line. Raises `OrderPlaced`.
    pub fn place(&mut self, expected_version: u64, now_ms: i64) -> Result<(), AppError> {
        self.check_version(expected_version)?;
        self.require_status(OrderStatus::Draft, "place")?;
        if self.lines.is_empty() {
            return Err(AppError::workflow("cannot place an order with no lines"));
        }
        let total = self.total()?;
        self.status = OrderStatus::Placed;
        self.version += 1;
        self.events.record(OrderPlaced {
            order_id: self.id,
            tenant_id: self.tenant_id,
            total,
            occurred_at: now_ms,
        });
        Ok(())
    }

    /// Pay a placed order. Raises `OrderPaid`.
    pub fn pay(&mut self, expected_version: u64, now_ms: i64) -> Result<(), AppError> {
        self.check_version(expected_version)?;
        self.require_status(OrderStatus::Placed, "pay")?;
        let total = self.total()?;
        self.status = OrderStatus::Paid;
        self.version += 1;
        self.events.record(OrderPaid {
            order_id: self.id,
            tenant_id: self.tenant_id,
            total,
            occurred_at: now_ms,
        });
        Ok(())
    }

    /// Invoice a paid order. Raises `InvoiceIssued`.
    pub fn issue_invoice(
        &mut self,
        expected_version: u64,
        invoice_id: impl Into<String>,
        now_ms: i64,
    ) -> Result<(), AppError> {
        self.check_version(expected_version)?;
        self.require_status(OrderStatus::Paid, "invoice")?;
        let invoice_id = invoice_id.into();
        if invoice_id.is_empty() {
            return Err(AppError::validation("invoice id must not be empty"));
        }
        let total = self.total()?;
        self.status = OrderStatus::Invoiced;
        self.invoice_id = Some(invoice_id.clone());
        self.version += 1;
        self.events.record(InvoiceIssued {
            order_id: self.id,
            tenant_id: self.tenant_id,
            invoice_id,
            total,
            occurred_at: now_ms,
        });
        Ok(())
    }

    /// Sum of line totals in the order currency. An empty order totals zero.
    pub fn total(&self) -> Result<Money, AppError> {
        let mut sum = Money::zero(self.currency_str())?;
        for line in &self.lines {
            sum = sum.checked_add(&line.line_total()?)?;
        }
        Ok(sum)
    }

    pub fn status(&self) -> OrderStatus {
        self.status
    }
    pub fn tenant_id(&self) -> TenantId {
        self.tenant_id
    }
    pub fn customer_email(&self) -> &Email {
        &self.customer_email
    }
    pub fn lines(&self) -> &[OrderLine] {
        &self.lines
    }
    pub fn invoice_id(&self) -> Option<&str> {
        self.invoice_id.as_deref()
    }
    pub fn currency_str(&self) -> &str {
        // Guaranteed uppercase ASCII by `Money::zero` at draft construction.
        std::str::from_utf8(&self.currency).unwrap_or("???")
    }
}
