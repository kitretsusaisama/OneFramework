//! Persistence adapter for the Order aggregate (ADR 0051 / ADR 0052).
//!
//! The pure domain in [`crate::order`] speaks `kernel` identity/errors; the
//! framework `ModelStore` port speaks `eghil_foundation`. This adapter is the one
//! place the two families meet: it bridges `TenantId` through the shared `Uuid`
//! and maps a domain `AppError` onto the foundation error protocol by code, so a
//! stale-version conflict still renders as HTTP 409 at the edge.
//!
//! ## Optimistic concurrency
//!
//! Every transition compare-and-swaps `orders.version` against the **caller's**
//! base version (`expected_version`), not the version this adapter happened to
//! fetch. The aggregate's `check_version` ties the caller's base to the loaded
//! state, and [`OrderStore::cas_order`] then writes `version = expected + 1`
//! only `WHERE version = expected`. Two writers racing on the same base therefore
//! serialize: exactly one CAS matches a row, the other gets zero rows and answers
//! `STALE_RECORD`. This is stronger than the runtime's auto-CAS (which guards only
//! the fetch→write window) and is what makes a double-pay / double-invoice safe.
//!
//! ## Atomicity boundary (honest)
//!
//! `InMemoryModelStore` proves the aggregate logic, the tenant veil and the CAS
//! arbitration. A transition writes the root row and (for `issue_invoice`) the
//! invoice row as separate store calls; durable all-or-nothing commit across
//! `orders`/`order_lines`/`invoices` + the outbox is the engine's transactional
//! unit (D-53) on the SQL backend, exercised through the live host seam. The
//! adapter does not pretend a process-local store gives cross-table durability.

use std::sync::Arc;

use eghil_foundation::{
    codes as fcodes, AppError as FoundationError, ErrorCategory as FoundationCategory,
    Retryability as FoundationRetryability, Severity as FoundationSeverity,
    TenantId as FoundationTenant,
};
use eghil_models::{now_rfc3339, FieldFilter, ListOpts, ModelRuntime, ModelStore, Record};
use kernel::domain::{AggregateRoot, Entity};
use kernel::error::{code as kcode, AppError as KernelError};
use kernel::identity::TenantId as KernelTenant;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::model::{invoice_model, order_line_model, order_model};
use crate::order::{Order, OrderId, OrderLine, OrderStatus};
use crate::value_objects::{Email, Money, Quantity};

/// Domain identity -> port identity (the shared `Uuid` is the bridge).
fn to_foundation(tenant: KernelTenant) -> FoundationTenant {
    FoundationTenant::from_uuid(*tenant.as_uuid())
}

/// Map a domain error onto the foundation protocol by its stable code, so the
/// transport's category->status mapping still applies after the boundary.
fn to_foundation_err(err: KernelError) -> FoundationError {
    let message = err.message.clone();
    match err.code.as_str() {
        kcode::VALIDATION => FoundationError::validation(message),
        kcode::STALE_REVISION => FoundationError::stale_record(message),
        kcode::CONFLICT => FoundationError::conflict(message),
        kcode::WORKFLOW => FoundationError::workflow(message),
        kcode::NOT_FOUND => FoundationError::new(
            fcodes::NOT_FOUND,
            FoundationCategory::NotFound,
            FoundationSeverity::Low,
            FoundationRetryability::NotRetryable,
            message,
        ),
        _ => FoundationError::new(
            err.code.clone(),
            FoundationCategory::Domain,
            FoundationSeverity::Medium,
            FoundationRetryability::NotRetryable,
            message,
        ),
    }
}

fn rec_uuid(record: &Record, name: &str) -> Result<Uuid, FoundationError> {
    let raw = rec_str(record, name)?;
    Uuid::parse_str(raw)
        .map_err(|_| FoundationError::validation(format!("order record {name} is not a uuid")))
}

fn rec_str<'a>(record: &'a Record, name: &str) -> Result<&'a str, FoundationError> {
    record
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| FoundationError::validation(format!("order record missing {name}")))
}

fn rec_i64(record: &Record, name: &str) -> Result<i64, FoundationError> {
    record
        .get(name)
        .and_then(Value::as_i64)
        .ok_or_else(|| FoundationError::validation(format!("order record missing {name}")))
}

fn rec_i32(record: &Record, name: &str) -> Result<i32, FoundationError> {
    record
        .get(name)
        .and_then(Value::as_i64)
        .map(|v| v as i32)
        .ok_or_else(|| FoundationError::validation(format!("order record missing {name}")))
}

fn rec_opt_str(record: &Record, name: &str) -> Option<String> {
    record.get(name).and_then(Value::as_str).map(str::to_owned)
}

/// Rebuild the aggregate from its root row + ordered child line rows. Raises no
/// events (a store load is not a business fact). Lines must already be sorted by
/// `line_no` so the aggregate's line order is preserved.
fn rehydrate_order(root: &Record, lines: &[Record]) -> Result<Order, FoundationError> {
    let id = OrderId::from_uuid(rec_uuid(root, "id")?);
    let tenant = KernelTenant::from_uuid(rec_uuid(root, "tenant_id")?);
    let status = OrderStatus::parse(rec_str(root, "status")?).map_err(to_foundation_err)?;
    let email = Email::new(rec_str(root, "customer_email")?).map_err(to_foundation_err)?;
    let currency = rec_str(root, "currency")?;
    let invoice_id = rec_opt_str(root, "invoice_id");
    let version = rec_i64(root, "version")? as u64;

    let mut order_lines = Vec::with_capacity(lines.len());
    for line in lines {
        let key = rec_str(line, "line_key")?.to_owned();
        let sku = rec_str(line, "sku")?.to_owned();
        let quantity =
            Quantity::new(rec_i32(line, "quantity")? as u32).map_err(to_foundation_err)?;
        let unit_price = Money::new(
            rec_i64(line, "unit_price_amount")?,
            rec_str(line, "unit_price_currency")?,
        )
        .map_err(to_foundation_err)?;
        order_lines.push(OrderLine::new(key, sku, quantity, unit_price));
    }

    Order::rehydrate(
        id,
        tenant,
        status,
        email,
        currency,
        order_lines,
        invoice_id,
        version,
    )
    .map_err(to_foundation_err)
}

/// The Orders persistence adapter: three `ModelRuntime`s (root, lines, invoices)
/// over one framework `ModelStore` backend.
pub struct OrderStore {
    backend: Arc<dyn ModelStore>,
    orders: ModelRuntime,
    lines: ModelRuntime,
    invoices: ModelRuntime,
}

impl OrderStore {
    pub fn new(backend: Arc<dyn ModelStore>) -> Self {
        Self {
            backend,
            orders: ModelRuntime::new(order_model()),
            lines: ModelRuntime::new(order_line_model()),
            invoices: ModelRuntime::new(invoice_model()),
        }
    }

    /// A process-local backend for tests and degraded boot. Lives here (not
    /// behind `cfg(test)`) so the guest crate can reach it from its own suite.
    pub fn in_memory() -> Self {
        Self::new(Arc::new(eghil_models::InMemoryModelStore::new()))
    }

    pub fn backend(&self) -> Arc<dyn ModelStore> {
        self.backend.clone()
    }

    /// Persist a draft order and its line rows. Returns the rehydrated aggregate
    /// (no pending events — a draft is not yet a business fact).
    pub fn insert(&self, order: &Order) -> Result<Order, FoundationError> {
        let tenant = to_foundation(order.tenant_id());
        let order_id = *order.id().as_uuid();

        let mut input = Record::new();
        input.insert("id".into(), json!(order_id.to_string()));
        input.insert(
            "customer_email".into(),
            json!(order.customer_email().as_str()),
        );
        input.insert("currency".into(), json!(order.currency_str()));
        input.insert("status".into(), json!(order.status().as_str()));
        input.insert("invoice_id".into(), opt_json(order.invoice_id()));
        input.insert("version".into(), json!(order.version() as i64));
        let stored = self.orders.insert(&*self.backend, &input, Some(tenant))?;

        for (no, line) in order.lines().iter().enumerate() {
            self.insert_line(tenant, order_id, no as i32, line)?;
        }

        let lines = self.load_lines(tenant, order_id)?;
        rehydrate_order(&stored, &lines)
    }

    /// Tenant-scoped read. `Ok(None)` = miss (wrong id or wrong tenant), which the
    /// edge maps to 404 — a neighbour's order is indistinguishable from a missing one.
    pub fn get(&self, tenant: KernelTenant, id: OrderId) -> Result<Option<Order>, FoundationError> {
        let tenant = to_foundation(tenant);
        let order_id = *id.as_uuid();
        let Some(root) = self.orders.find(&*self.backend, order_id, Some(tenant))? else {
            return Ok(None);
        };
        let lines = self.load_lines(tenant, order_id)?;
        Ok(Some(rehydrate_order(&root, &lines)?))
    }

    /// One page of the tenant's orders, each rehydrated with its lines.
    pub fn list(
        &self,
        tenant: KernelTenant,
        page: eghil_query::PageReq,
    ) -> Result<eghil_query::Page<Order>, FoundationError> {
        let tenant = to_foundation(tenant);
        let page = page.validate()?;
        let result = self
            .orders
            .list(&*self.backend, Some(tenant), vec![], &[], Some(page))?;
        let mut items = Vec::with_capacity(result.items.len());
        for root in &result.items {
            let order_id = rec_uuid(root, "id")?;
            let lines = self.load_lines(tenant, order_id)?;
            items.push(rehydrate_order(root, &lines)?);
        }
        Ok(eghil_query::Page::new(
            items,
            result.page,
            result.per_page,
            result.total,
        ))
    }

    /// Add a line to a draft order. CAS the root version and append the child row.
    pub fn add_line(
        &self,
        tenant: KernelTenant,
        id: OrderId,
        expected_version: u64,
        line: OrderLine,
    ) -> Result<Order, FoundationError> {
        let tenant = to_foundation(tenant);
        let mut order = self.load(tenant, id)?;
        order
            .add_line(expected_version, line.clone())
            .map_err(to_foundation_err)?;
        self.cas_order(tenant, &order, expected_version)?;
        let no = (order.lines().len() - 1) as i32;
        self.insert_line(tenant, *id.as_uuid(), no, &line)?;
        Ok(order)
    }

    /// Place a draft order. Raises `OrderPlaced` into the returned aggregate's
    /// pending events (the guest drains them to the outbox).
    pub fn place(
        &self,
        tenant: KernelTenant,
        id: OrderId,
        expected_version: u64,
        now_ms: i64,
    ) -> Result<Order, FoundationError> {
        let tenant = to_foundation(tenant);
        let mut order = self.load(tenant, id)?;
        order
            .place(expected_version, now_ms)
            .map_err(to_foundation_err)?;
        self.cas_order(tenant, &order, expected_version)?;
        Ok(order)
    }

    /// Pay a placed order. Raises `OrderPaid`.
    pub fn pay(
        &self,
        tenant: KernelTenant,
        id: OrderId,
        expected_version: u64,
        now_ms: i64,
    ) -> Result<Order, FoundationError> {
        let tenant = to_foundation(tenant);
        let mut order = self.load(tenant, id)?;
        order
            .pay(expected_version, now_ms)
            .map_err(to_foundation_err)?;
        self.cas_order(tenant, &order, expected_version)?;
        Ok(order)
    }

    /// Invoice a paid order. Raises `InvoiceIssued` and writes the invoice row.
    /// Only the CAS winner reaches the invoice insert, so the unique `order_id`
    /// guard is a backstop for races the version CAS already serialized.
    pub fn issue_invoice(
        &self,
        tenant: KernelTenant,
        id: OrderId,
        expected_version: u64,
        invoice_id: &str,
        now_ms: i64,
    ) -> Result<Order, FoundationError> {
        let tenant = to_foundation(tenant);
        let mut order = self.load(tenant, id)?;
        order
            .issue_invoice(expected_version, invoice_id, now_ms)
            .map_err(to_foundation_err)?;
        self.cas_order(tenant, &order, expected_version)?;

        let total = order.total().map_err(to_foundation_err)?;
        let mut invoice = Record::new();
        invoice.insert("id".into(), json!(Uuid::now_v7().to_string()));
        invoice.insert("order_id".into(), json!(id.as_uuid().to_string()));
        invoice.insert("invoice_key".into(), json!(invoice_id));
        invoice.insert("total_amount".into(), json!(total.amount()));
        invoice.insert("total_currency".into(), json!(total.currency_str()));
        invoice.insert("issued_at".into(), json!(now_rfc3339()));
        self.invoices
            .insert(&*self.backend, &invoice, Some(tenant))?;
        Ok(order)
    }

    /// The issued invoice row for an order (tenant-scoped), or `None`.
    pub fn invoice_for(
        &self,
        tenant: KernelTenant,
        order_id: OrderId,
    ) -> Result<Option<Record>, FoundationError> {
        let tenant = to_foundation(tenant);
        self.backend.find_by(
            self.invoices.model(),
            Some(tenant),
            &[FieldFilter::eq(
                "order_id",
                json!(order_id.as_uuid().to_string()),
            )],
            false,
        )
    }

    /// Wire-record find for the route-binding resolver (foundation identity).
    pub fn find_for_binding(
        &self,
        tenant: Option<FoundationTenant>,
        id: Uuid,
    ) -> Result<Option<Record>, FoundationError> {
        self.orders.find(&*self.backend, id, tenant)
    }

    /// Trashed-aware binding find (`with_trashed` route bindings).
    pub fn find_for_binding_trashed(
        &self,
        tenant: Option<FoundationTenant>,
        id: Uuid,
    ) -> Result<Option<Record>, FoundationError> {
        self.orders.find_trashed(&*self.backend, id, tenant)
    }

    /// Load the aggregate or answer NOT_FOUND (never confirms a neighbour's row).
    fn load(&self, tenant: FoundationTenant, id: OrderId) -> Result<Order, FoundationError> {
        let order_id = *id.as_uuid();
        let root = self
            .orders
            .find(&*self.backend, order_id, Some(tenant))?
            .ok_or_else(|| FoundationError::not_found(format!("order {order_id}")))?;
        let lines = self.load_lines(tenant, order_id)?;
        rehydrate_order(&root, &lines)
    }

    /// Eager, unbounded, ordered child load (`ListOpts.page = None`).
    fn load_lines(
        &self,
        tenant: FoundationTenant,
        order_id: Uuid,
    ) -> Result<Vec<Record>, FoundationError> {
        let opts = ListOpts {
            page: None,
            include_deleted: false,
            sort: Some(("line_no".into(), false)),
            ..Default::default()
        };
        let page = self.backend.list(
            self.lines.model(),
            Some(tenant),
            &[FieldFilter::eq("order_id", json!(order_id.to_string()))],
            &opts,
        )?;
        Ok(page.items)
    }

    fn insert_line(
        &self,
        tenant: FoundationTenant,
        order_id: Uuid,
        no: i32,
        line: &OrderLine,
    ) -> Result<(), FoundationError> {
        let mut record = Record::new();
        record.insert("id".into(), json!(Uuid::now_v7().to_string()));
        record.insert("order_id".into(), json!(order_id.to_string()));
        record.insert("line_no".into(), json!(no));
        record.insert("line_key".into(), json!(line.id));
        record.insert("sku".into(), json!(line.sku));
        record.insert("quantity".into(), json!(i64::from(line.quantity.get())));
        record.insert("unit_price_amount".into(), json!(line.unit_price.amount()));
        record.insert(
            "unit_price_currency".into(),
            json!(line.unit_price.currency_str()),
        );
        self.lines.insert(&*self.backend, &record, Some(tenant))?;
        Ok(())
    }

    /// Compare-and-swap the root row against the caller's base version. Zero
    /// matched rows means a concurrent writer won: answer STALE_RECORD (409).
    fn cas_order(
        &self,
        tenant: FoundationTenant,
        order: &Order,
        expected_version: u64,
    ) -> Result<(), FoundationError> {
        let order_id = *order.id().as_uuid();
        let mut changes = Record::new();
        changes.insert("status".into(), json!(order.status().as_str()));
        changes.insert("version".into(), json!(order.version() as i64));
        changes.insert("invoice_id".into(), opt_json(order.invoice_id()));
        changes.insert("updated_at".into(), json!(now_rfc3339()));
        let updated = self.backend.update_filtered(
            self.orders.model(),
            Some(tenant),
            &[
                FieldFilter::eq("id", json!(order_id.to_string())),
                FieldFilter::eq("version", json!(expected_version as i64)),
            ],
            &changes,
        )?;
        if updated.is_empty() {
            return Err(FoundationError::stale_record(format!(
                "order {order_id} was modified concurrently (expected version {expected_version})"
            )));
        }
        Ok(())
    }
}

fn opt_json(value: Option<&str>) -> Value {
    match value {
        Some(v) => json!(v),
        None => Value::Null,
    }
}
