//! Module: orders -- the guest half of the Orders & Invoicing bounded context.
//!
//! Everything this module *is* lives in `eghil-orders-contract`, the host-side
//! contract the kernel links: the `Order` aggregate, its value objects and
//! domain events, the persistence model/store, the route-binding resolver, the
//! notification definitions and the `ModuleProvider`. What lives here is what
//! the module *does* -- the five operation handlers -- and it ships as a
//! `cdylib` the runtime loads from `packages.toml` instead of a library the
//! kernel links (ADR 0020).
//!
//! The artifact build is the only reason this crate exists as a library target:
//!
//!   cargo build --release --target wasm32-wasip1 -p app-orders
//!
//! Each command handler drives the aggregate through the store, drains the
//! aggregate's pending `DomainEvent`s into the durable transactional outbox
//! (`ExecutionUnit::queue_outbox`), records the mutation trail, and DECLARES the
//! producer notification through the seam (`host.notify_enqueue`). The host
//! resolves the registered def, the catalog, the locale and the channels --
//! every one of which lives host-side. The guest's manifest is declared by
//! `guest_entry!` below and must normalize to the reviewed sidecar
//! (`module.toml` beside this crate) or `WasmHost::prepare` refuses the load
//! with `WasmError::Drift`.
use std::sync::Arc;

use eghil_context::ExecutionContext;
use eghil_execution::{
    BoxFuture, ExecutionPlan, ExecutionUnit, MutationRecord, OperationHandler, OutboxMessage,
};
use eghil_foundation::{
    codes, AppError, ErrorCategory, ExecutionProfileKind, OperationId, Retryability, Severity,
    TenantId,
};
#[cfg(test)]
use eghil_lifecycle::{BootError, Phase, Provider, ServiceRegistry};
use eghil_orders_contract::*;
use serde_json::{json, Value};
use time::OffsetDateTime;
use uuid::Uuid;

/// All operation handlers of this module (the host builds a CommandBus from
/// these). No hub, no store of notifications: a transition DECLARES the event
/// it produced through `host.notify_enqueue` (ADR 0020 §5).
pub fn handlers(store: Arc<OrderStore>) -> Vec<Arc<dyn OperationHandler>> {
    vec![
        Arc::new(PlaceHandler::new(store.clone())),
        Arc::new(PayHandler::new(store.clone())),
        Arc::new(InvoiceHandler::new(store.clone())),
        Arc::new(GetHandler::new(store.clone())),
        Arc::new(ListHandler::new(store)),
    ]
}

fn text_field(input: &Value, field: &str) -> String {
    input
        .get(field)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn require_tenant(ctx: &ExecutionContext) -> Result<TenantId, AppError> {
    ctx.tenant
        .as_ref()
        .map(|t| t.id)
        .ok_or_else(|| AppError::validation("tenant context is required"))
}

/// The port identity the store speaks (kernel) from the context identity
/// (foundation). The shared `Uuid` is the bridge — never a re-derived tenant.
fn kernel_tenant(tenant: TenantId) -> KernelTenantId {
    KernelTenantId::from_uuid(*tenant.as_uuid())
}

/// The framework clock, in milliseconds — the instant a domain event occurred.
fn now_ms() -> i64 {
    OffsetDateTime::now_utc().unix_timestamp() * 1000
}

/// Bridge a domain (kernel) error onto the foundation protocol by its stable
/// code, so the transport's category->status mapping still applies. The store
/// bridges its own errors; this covers the aggregate calls the guest makes
/// directly (draft/add_line/total).
fn map_domain_err(err: KernelError) -> AppError {
    let message = err.message.clone();
    match err.code.as_str() {
        kernel_codes::VALIDATION => AppError::validation(message),
        kernel_codes::STALE_REVISION => AppError::stale_record(message),
        kernel_codes::CONFLICT => AppError::conflict(message),
        kernel_codes::WORKFLOW => AppError::workflow(message),
        kernel_codes::NOT_FOUND => AppError::not_found(message),
        _ => AppError::new(
            err.code.clone(),
            ErrorCategory::Domain,
            Severity::Medium,
            Retryability::NotRetryable,
            message,
        ),
    }
}

fn parse_id(input: &Value) -> Result<OrderId, AppError> {
    let raw = text_field(input, "id");
    Uuid::parse_str(&raw)
        .map(OrderId::from_uuid)
        .map_err(|_| AppError::validation("order id must be a uuid"))
}

fn parse_version(input: &Value) -> Result<u64, AppError> {
    input
        .get("expected_version")
        .and_then(Value::as_u64)
        .ok_or_else(|| {
            AppError::validation("expected_version is required (the caller's base version)")
        })
}

/// The wire projection of an order: the aggregate state plus its computed
/// total. Used for the API response and the mutation trail's before/after.
fn order_json(order: &Order) -> Result<Value, AppError> {
    let total = order.total().map_err(map_domain_err)?;
    Ok(json!({
        "id": order.id().to_string(),
        "status": order.status().as_str(),
        "version": order.version(),
        "customer_email": order.customer_email().as_str(),
        "currency": order.currency_str(),
        "invoice_id": order.invoice_id(),
        "total": { "amount": total.amount(), "currency": total.currency_str() },
        "lines": order.lines(),
    }))
}

/// The flat scalars the host's notification def reads (order_id/total_amount/
/// currency/invoice_id). The locale is injected host-side from the envelope.
fn notify_payload(order: &Order) -> Result<Value, AppError> {
    let total = order.total().map_err(map_domain_err)?;
    Ok(json!({
        "order_id": order.id().to_string(),
        "total_amount": total.amount(),
        "currency": total.currency_str(),
        "invoice_id": order.invoice_id(),
    }))
}

/// The kernel `DomainEvent` -> durable outbox bridge. Each pending event the
/// aggregate raised becomes one `OutboxMessage` keyed by its `event_type`, with
/// the event's own serialized payload. This is the production consumer of the
/// kernel event contract (ADR 0052 §2): the event is not a test fixture, it is
/// what the host commits to the transactional outbox alongside the mutation.
fn queue_domain_events(order: &Order, unit: &mut dyn ExecutionUnit) -> Result<(), AppError> {
    for event in order.pending_events() {
        let payload: Value = serde_json::from_slice(&event.payload()).map_err(|e| {
            AppError::internal(format!("domain event payload is not decodable json: {e}"))
        })?;
        unit.queue_outbox(OutboxMessage {
            event: event.event_type().to_string(),
            topic: "orders".into(),
            payload,
        });
    }
    Ok(())
}

/// Parse one submitted line item. `unit_price_currency` defaults to the order
/// currency when omitted; the aggregate still refuses a mismatch fail-closed.
fn parse_line(item: &Value, order_currency: &str, index: usize) -> Result<OrderLine, AppError> {
    let sku = item
        .get("sku")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if sku.is_empty() {
        return Err(AppError::validation(format!(
            "lines[{index}].sku is required"
        )));
    }
    let quantity = item
        .get("quantity")
        .and_then(Value::as_u64)
        .ok_or_else(|| AppError::validation(format!("lines[{index}].quantity is required")))?;
    let amount = item
        .get("unit_price_amount")
        .and_then(Value::as_i64)
        .ok_or_else(|| {
            AppError::validation(format!("lines[{index}].unit_price_amount is required"))
        })?;
    let currency = item
        .get("unit_price_currency")
        .and_then(Value::as_str)
        .unwrap_or(order_currency);
    let id = item
        .get("id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("l{}", index + 1));
    let quantity = Quantity::new(quantity as u32).map_err(map_domain_err)?;
    let unit_price = Money::new(amount, currency).map_err(map_domain_err)?;
    Ok(OrderLine::new(id, sku, quantity, unit_price))
}

/// `orders.place` (COMMAND): create a draft with its lines and commit it. The
/// aggregate raises `OrderPlaced`; the guest drains it to the outbox.
pub struct PlaceHandler {
    plan: ExecutionPlan,
    store: Arc<OrderStore>,
}

impl PlaceHandler {
    pub fn new(store: Arc<OrderStore>) -> Self {
        Self {
            plan: ExecutionPlan::new(
                OperationId::from_static(OP_PLACE),
                ExecutionProfileKind::Command,
            )
            .with_capability(OP_PLACE),
            store,
        }
    }
}

impl OperationHandler for PlaceHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        let outcome = (|| -> Result<(Value, String, Value), AppError> {
            let kt = kernel_tenant(require_tenant(&ctx)?);
            let customer_email = text_field(&input, "customer_email");
            let currency = text_field(&input, "currency");
            let lines = input
                .get("lines")
                .and_then(Value::as_array)
                .ok_or_else(|| AppError::validation("lines must be a non-empty array"))?;
            if customer_email.is_empty() || currency.is_empty() || lines.is_empty() {
                return Err(AppError::validation(
                    "customer_email, currency and at least one line are required",
                ));
            }
            let email = Email::new(&customer_email).map_err(map_domain_err)?;
            let mut order =
                Order::draft(OrderId::new(), kt, email, &currency).map_err(map_domain_err)?;
            for (index, item) in lines.iter().enumerate() {
                let line = parse_line(item, &currency, index)?;
                let base = order.version();
                order.add_line(base, line).map_err(map_domain_err)?;
            }
            // Persist the draft + lines, then commit it. Two store writes; the
            // engine's transactional unit (D-53) is the durable all-or-nothing
            // boundary on the SQL backend through the live host seam.
            let stored = self.store.insert(&order)?;
            let placed = self
                .store
                .place(kt, *stored.id(), stored.version(), now_ms())?;
            queue_domain_events(&placed, unit)?;
            unit.record_mutation(MutationRecord {
                resource_type: "order".into(),
                resource_id: Some(*placed.id().as_uuid()),
                resource_version: placed.version() as i64,
                before: Some(order_json(&stored)?),
                after: order_json(&placed)?,
                stream: None,
            });
            Ok((
                order_json(&placed)?,
                EVENT_ORDER_PLACED.to_string(),
                notify_payload(&placed)?,
            ))
        })();
        Box::pin(async move {
            let (value, event, payload) = outcome?;
            if !eghil_module_sdk::record_notification(&json!({ "event": event, "payload": payload }))
            {
                return Err(AppError::internal(
                    "the host refused the order.placed notification this placement produced",
                ));
            }
            Ok(value)
        })
    }
}

/// `orders.pay` (COMMAND): pay a placed order against the caller's base version.
/// A stale base (a concurrent pay won) is a 409; the aggregate raises one
/// `OrderPaid` only for the CAS winner.
pub struct PayHandler {
    plan: ExecutionPlan,
    store: Arc<OrderStore>,
}

impl PayHandler {
    pub fn new(store: Arc<OrderStore>) -> Self {
        Self {
            plan: ExecutionPlan::new(
                OperationId::from_static(OP_PAY),
                ExecutionProfileKind::Command,
            )
            .with_capability(OP_PAY),
            store,
        }
    }
}

impl OperationHandler for PayHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        let outcome = (|| -> Result<(Value, String, Value), AppError> {
            let kt = kernel_tenant(require_tenant(&ctx)?);
            let id = parse_id(&input)?;
            let expected_version = parse_version(&input)?;
            let before = self
                .store
                .get(kt, id)?
                .ok_or_else(|| AppError::not_found(format!("order {id}")))?;
            let after = self.store.pay(kt, id, expected_version, now_ms())?;
            queue_domain_events(&after, unit)?;
            unit.record_mutation(MutationRecord {
                resource_type: "order".into(),
                resource_id: Some(*after.id().as_uuid()),
                resource_version: after.version() as i64,
                before: Some(order_json(&before)?),
                after: order_json(&after)?,
                stream: None,
            });
            Ok((
                order_json(&after)?,
                EVENT_ORDER_PAID.to_string(),
                notify_payload(&after)?,
            ))
        })();
        Box::pin(async move {
            let (value, event, payload) = outcome?;
            if !eghil_module_sdk::record_notification(&json!({ "event": event, "payload": payload }))
            {
                return Err(AppError::internal(
                    "the host refused the order.paid notification this payment produced",
                ));
            }
            Ok(value)
        })
    }
}

/// `orders.issue_invoice` (COMMAND): invoice a paid order. Writes the invoice
/// row (unique per order) and raises `InvoiceIssued`.
pub struct InvoiceHandler {
    plan: ExecutionPlan,
    store: Arc<OrderStore>,
}

impl InvoiceHandler {
    pub fn new(store: Arc<OrderStore>) -> Self {
        Self {
            plan: ExecutionPlan::new(
                OperationId::from_static(OP_ISSUE_INVOICE),
                ExecutionProfileKind::Command,
            )
            .with_capability(OP_ISSUE_INVOICE),
            store,
        }
    }
}

impl OperationHandler for InvoiceHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        let outcome = (|| -> Result<(Value, String, Value), AppError> {
            let kt = kernel_tenant(require_tenant(&ctx)?);
            let id = parse_id(&input)?;
            let expected_version = parse_version(&input)?;
            let invoice_id = text_field(&input, "invoice_id");
            if invoice_id.is_empty() {
                return Err(AppError::validation("invoice_id is required"));
            }
            let before = self
                .store
                .get(kt, id)?
                .ok_or_else(|| AppError::not_found(format!("order {id}")))?;
            let after =
                self.store
                    .issue_invoice(kt, id, expected_version, &invoice_id, now_ms())?;
            queue_domain_events(&after, unit)?;
            unit.record_mutation(MutationRecord {
                resource_type: "order".into(),
                resource_id: Some(*after.id().as_uuid()),
                resource_version: after.version() as i64,
                before: Some(order_json(&before)?),
                after: order_json(&after)?,
                stream: None,
            });
            Ok((
                order_json(&after)?,
                EVENT_INVOICE_ISSUED.to_string(),
                notify_payload(&after)?,
            ))
        })();
        Box::pin(async move {
            let (value, event, payload) = outcome?;
            if !eghil_module_sdk::record_notification(&json!({ "event": event, "payload": payload }))
            {
                return Err(AppError::internal(
                    "the host refused the invoice.issued notification this invoicing produced",
                ));
            }
            Ok(value)
        })
    }
}

/// `orders.get` (READ): one tenant-scoped order. The read guard (READ_MUTATED)
/// proves this operation can never transition state.
pub struct GetHandler {
    plan: ExecutionPlan,
    store: Arc<OrderStore>,
}

impl GetHandler {
    pub fn new(store: Arc<OrderStore>) -> Self {
        Self {
            plan: ExecutionPlan::new(OperationId::from_static(OP_GET), ExecutionProfileKind::Read)
                .with_capability(OP_GET),
            store,
        }
    }
}

impl OperationHandler for GetHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: Value,
        _unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        let outcome = (|| -> Result<Value, AppError> {
            let kt = kernel_tenant(require_tenant(&ctx)?);
            let id = parse_id(&input)?;
            let order = self
                .store
                .get(kt, id)?
                .ok_or_else(|| AppError::not_found(format!("order {id}")))?;
            order_json(&order)
        })();
        Box::pin(async move { outcome })
    }
}

/// `orders.list` (READ): one page of the tenant's orders, each with its lines.
pub struct ListHandler {
    plan: ExecutionPlan,
    store: Arc<OrderStore>,
}

impl ListHandler {
    pub fn new(store: Arc<OrderStore>) -> Self {
        Self {
            plan: ExecutionPlan::new(
                OperationId::from_static(OP_LIST),
                ExecutionProfileKind::Read,
            )
            .with_capability(OP_LIST),
            store,
        }
    }
}

impl OperationHandler for ListHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: Value,
        _unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        let outcome = (|| -> Result<Value, AppError> {
            let kt = kernel_tenant(require_tenant(&ctx)?);
            // GET routes inject `_page` (page/per_page, clamped at the edge).
            let page_req = input
                .get("_page")
                .and_then(|v| {
                    let page = v.get("page")?.as_u64()? as u32;
                    let per_page = v.get("per_page")?.as_u64()? as u32;
                    Some(eghil_query::PageReq { page, per_page })
                })
                .unwrap_or_default();
            let page = self.store.list(kt, page_req)?;
            let items = page
                .items
                .iter()
                .map(order_json)
                .collect::<Result<Vec<_>, _>>()?;
            let has_more = page
                .total
                .map_or(items.len() as u64 >= u64::from(page.per_page), |total| {
                    u64::from(page.page) * u64::from(page.per_page) < total
                });
            Ok(json!({
                "orders": items,
                "page": {
                    "page": page.page,
                    "per_page": page.per_page,
                    "total": page.total,
                    "has_more": has_more,
                }
            }))
        })();
        Box::pin(async move { outcome })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_context::{PrincipalContext, ScopeSnapshot, TenantContext};
    use eghil_execution::{
        AuditRecord, Engine, IdempotencyKey, InMemoryBackend, InMemoryIdempotency, OperationOutcome,
    };
    use eghil_foundation::{AuthorizationRevision, FeatureRevision, ModuleRevision, PrincipalId};
    use eghil_identity::store::MembershipStore;
    use eghil_identity::{Membership, MembershipStatus};
    use eghil_models::ModelStoreRef;
    use eghil_policy::{AccessSnapshot, PolicyAuthz, PolicyEngine};

    /// These tests are the host for what a native build has nowhere to put: a
    /// transition DECLAREs its event (ADR 0020 §5) and a native SDK has no
    /// import to ask, so without a sink the handler fails. A host compiled into
    /// the same binary is still a host; it says so once, process-globally.
    fn install_accept_sink() {
        static ACCEPT: std::sync::Once = std::sync::Once::new();
        ACCEPT.call_once(|| {
            eghil_module_sdk::install_native_record_sink(|_, _, _| true);
        });
    }

    fn fixture(
        capabilities: &[&str],
    ) -> (
        Arc<Engine>,
        Arc<InMemoryBackend>,
        Arc<OrderStore>,
        PrincipalId,
        TenantId,
    ) {
        install_accept_sink();
        let principal = PrincipalId::new();
        let tenant = TenantId::new();
        // The fixture GRANTS the edge and reads the membership bit back out of
        // the store — the snapshot is never fabricated.
        let memberships = eghil_identity::InMemoryMembershipStore::new();
        memberships
            .grant(Membership {
                id: eghil_foundation::MembershipId::new(),
                principal_id: principal,
                tenant_id: tenant,
                status: MembershipStatus::Active,
                joined_at: OffsetDateTime::now_utc(),
            })
            .expect("the fixture edge grants");
        let membership_active = memberships
            .active_for(principal, tenant)
            .expect("the store answers")
            .is_some();
        let policies = Arc::new(PolicyEngine::new());
        policies.install_snapshot(AccessSnapshot {
            principal_id: principal,
            tenant_id: tenant,
            membership_active,
            capabilities: capabilities.iter().map(|c| c.to_string()).collect(),
            capability_condition_sets: std::collections::BTreeMap::new(),
            valid_until: None,
            scope_paths: ["/".to_string()].into_iter().collect(),
            authorization_revision: policies.revision(),
            feature_revision: FeatureRevision(1),
            module_revision: ModuleRevision(1),
            computed_at: OffsetDateTime::now_utc(),
        });
        let backend = Arc::new(InMemoryBackend::new());
        let engine = Arc::new(Engine::new(
            Arc::new(PolicyAuthz { engine: policies }),
            backend.clone(),
            Arc::new(InMemoryIdempotency::new()),
        ));
        (
            engine,
            backend,
            Arc::new(OrderStore::in_memory()),
            principal,
            tenant,
        )
    }

    fn ctx(principal: PrincipalId, tenant: TenantId) -> Arc<ExecutionContext> {
        ExecutionContext::builder(ExecutionProfileKind::Command, OffsetDateTime::now_utc())
            .principal(PrincipalContext {
                id: principal,
                display: Some("orders-test".into()),
            })
            .tenant(TenantContext {
                id: tenant,
                slug: "shop".into(),
                plan: "standard".into(),
            })
            .scope(ScopeSnapshot {
                nodes: vec![],
                tenant_id: None,
                revision: AuthorizationRevision(1),
                computed_at: OffsetDateTime::now_utc(),
            })
            .build()
            .unwrap()
    }

    fn place_input() -> Value {
        json!({
            "customer_email": "buyer@acme.corp",
            "currency": "USD",
            "lines": [
                { "id": "l1", "sku": "SKU-A", "quantity": 2, "unit_price_amount": 500, "unit_price_currency": "USD" },
                { "id": "l2", "sku": "SKU-B", "quantity": 1, "unit_price_amount": 250, "unit_price_currency": "USD" }
            ]
        })
    }

    async fn place(
        engine: &Engine,
        context: &Arc<ExecutionContext>,
        store: &Arc<OrderStore>,
        key: &str,
    ) -> Result<OperationOutcome, AppError> {
        engine
            .execute(
                context.clone(),
                &PlaceHandler::new(store.clone()),
                place_input(),
                Some(IdempotencyKey(key.into())),
            )
            .await
    }

    /// Place an order directly through the store in an arbitrary tenant (no
    /// engine): the cross-tenant fixtures need a neighbour's row that differs
    /// only in whose it is.
    fn placed_in(store: &OrderStore, tenant: TenantId, email: &str) -> Order {
        let kt = kernel_tenant(tenant);
        let mut order =
            Order::draft(OrderId::new(), kt, Email::new(email).unwrap(), "USD").unwrap();
        order
            .add_line(
                1,
                OrderLine::new(
                    "l1",
                    "SKU-A",
                    Quantity::new(2).unwrap(),
                    Money::new(500, "USD").unwrap(),
                ),
            )
            .unwrap();
        let stored = store.insert(&order).unwrap();
        store
            .place(kt, *stored.id(), stored.version(), 1_000)
            .unwrap()
    }

    #[tokio::test]
    async fn place_writes_one_order_and_one_outbox_event() {
        let (engine, _backend, store, principal, tenant) = fixture(&[OP_PLACE, OP_GET]);
        let context = ctx(principal, tenant);
        let outcome = place(&engine, &context, &store, "place-1").await.unwrap();
        assert_eq!(outcome.result["status"], "placed");
        assert_eq!(outcome.result["total"]["amount"], 1250);
        assert_eq!(outcome.receipt.deltas_written, 1, "one mutation trail");
        assert_eq!(
            outcome.receipt.outbox_queued, 1,
            "OrderPlaced bridged to the outbox"
        );

        let id = OrderId::parse(outcome.result["id"].as_str().unwrap()).unwrap();
        let loaded = store.get(kernel_tenant(tenant), id).unwrap().unwrap();
        assert_eq!(loaded.status(), OrderStatus::Placed);
        assert_eq!(loaded.lines().len(), 2);
    }

    #[tokio::test]
    async fn full_lifecycle_place_pay_invoice_emits_three_events() {
        let (engine, _backend, store, principal, tenant) =
            fixture(&[OP_PLACE, OP_PAY, OP_ISSUE_INVOICE, OP_GET]);
        let context = ctx(principal, tenant);
        let placed = place(&engine, &context, &store, "lc-place").await.unwrap();
        let id = placed.result["id"].as_str().unwrap().to_string();
        let v1 = placed.result["version"].as_u64().unwrap();
        assert_eq!(placed.receipt.outbox_queued, 1);

        let paid = engine
            .execute(
                context.clone(),
                &PayHandler::new(store.clone()),
                json!({ "id": id, "expected_version": v1 }),
                Some(IdempotencyKey("lc-pay".into())),
            )
            .await
            .unwrap();
        assert_eq!(paid.result["status"], "paid");
        assert_eq!(paid.receipt.outbox_queued, 1);
        let v2 = paid.result["version"].as_u64().unwrap();

        let invoiced = engine
            .execute(
                context.clone(),
                &InvoiceHandler::new(store.clone()),
                json!({ "id": id, "expected_version": v2, "invoice_id": "inv-001" }),
                Some(IdempotencyKey("lc-invoice".into())),
            )
            .await
            .unwrap();
        assert_eq!(invoiced.result["status"], "invoiced");
        assert_eq!(invoiced.result["invoice_id"], "inv-001");
        assert_eq!(invoiced.receipt.outbox_queued, 1);

        // The invoice row exists and is keyed by the domain invoice id.
        let oid = OrderId::parse(&id).unwrap();
        let invoice = store
            .invoice_for(kernel_tenant(tenant), oid)
            .unwrap()
            .unwrap();
        assert_eq!(invoice["invoice_key"], "inv-001");
        assert_eq!(invoice["total_amount"], 1250);
    }

    #[tokio::test]
    async fn double_pay_is_a_conflict_and_emits_one_paid_event() {
        let (engine, backend, store, principal, tenant) = fixture(&[OP_PLACE, OP_PAY]);
        let context = ctx(principal, tenant);
        let placed = place(&engine, &context, &store, "dp-place").await.unwrap();
        let id = placed.result["id"].as_str().unwrap().to_string();
        let v1 = placed.result["version"].as_u64().unwrap();

        engine
            .execute(
                context.clone(),
                &PayHandler::new(store.clone()),
                json!({ "id": id, "expected_version": v1 }),
                Some(IdempotencyKey("dp-pay-1".into())),
            )
            .await
            .unwrap();
        // Replaying pay on the now-stale base v1 is refused: exactly one winner.
        let again = engine
            .execute(
                context,
                &PayHandler::new(store.clone()),
                json!({ "id": id, "expected_version": v1 }),
                Some(IdempotencyKey("dp-pay-2".into())),
            )
            .await
            .unwrap_err();
        assert_eq!(again.code, codes::STALE_RECORD);
        assert_eq!(again.category, ErrorCategory::Conflict);

        // Two stones (place + the one winning pay), never a third for the replay.
        assert_eq!(backend.stones().len(), 2);
        let loaded = store
            .get(kernel_tenant(tenant), OrderId::parse(&id).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(loaded.status(), OrderStatus::Paid);
    }

    #[tokio::test]
    async fn stale_base_version_pay_is_a_conflict_without_mutation() {
        let (engine, backend, store, principal, tenant) = fixture(&[OP_PLACE, OP_PAY]);
        let context = ctx(principal, tenant);
        let placed = place(&engine, &context, &store, "stale-place")
            .await
            .unwrap();
        let id = placed.result["id"].as_str().unwrap().to_string();
        let stones_before = backend.stones().len();
        let wrong_base = placed.result["version"].as_u64().unwrap() + 7;
        let err = engine
            .execute(
                context,
                &PayHandler::new(store.clone()),
                json!({ "id": id, "expected_version": wrong_base }),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, codes::STALE_RECORD);
        assert_eq!(
            backend.stones().len(),
            stones_before,
            "a stale pay writes nothing"
        );
    }

    #[tokio::test]
    async fn cross_tenant_get_and_pay_are_not_found() {
        let (engine, _backend, store, principal, tenant) = fixture(&[OP_PLACE, OP_GET, OP_PAY]);
        let context = ctx(principal, tenant);
        // A neighbour's placed order, in another tenant.
        let neighbour = TenantId::new();
        let theirs = placed_in(&store, neighbour, "other@acme.corp");
        let their_id = theirs.id().to_string();

        let get_err = engine
            .execute(
                context.clone(),
                &GetHandler::new(store.clone()),
                json!({ "id": their_id }),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(
            get_err.code,
            codes::NOT_FOUND,
            "a neighbour's order is invisible"
        );

        let pay_err = engine
            .execute(
                context,
                &PayHandler::new(store.clone()),
                json!({ "id": their_id, "expected_version": theirs.version() }),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(pay_err.code, codes::NOT_FOUND, "no cross-tenant write");
        // The neighbour's order is untouched.
        let still = store
            .get(kernel_tenant(neighbour), *theirs.id())
            .unwrap()
            .unwrap();
        assert_eq!(still.status(), OrderStatus::Placed);
    }

    #[tokio::test]
    async fn idempotent_replay_returns_the_same_receipt() {
        let (engine, _backend, store, principal, tenant) = fixture(&[OP_PLACE]);
        let context = ctx(principal, tenant);
        let first = place(&engine, &context, &store, "replay-key")
            .await
            .unwrap();
        let replay = place(&engine, &context, &store, "replay-key")
            .await
            .unwrap();
        assert!(replay.receipt.replayed);
        assert_eq!(replay.result, first.result);
        // One order, not two: the replay did not re-place.
        let page = store
            .list(kernel_tenant(tenant), eghil_query::PageReq::default())
            .unwrap();
        assert_eq!(page.items.len(), 1);
    }

    #[tokio::test]
    async fn place_requires_lines_and_a_valid_email() {
        let (engine, _backend, store, principal, tenant) = fixture(&[OP_PLACE]);
        let context = ctx(principal, tenant);
        let no_lines = engine
            .execute(
                context.clone(),
                &PlaceHandler::new(store.clone()),
                json!({ "customer_email": "buyer@acme.corp", "currency": "USD", "lines": [] }),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(no_lines.code, codes::VALIDATION);

        let bad_email = engine
            .execute(
                context,
                &PlaceHandler::new(store.clone()),
                json!({
                    "customer_email": "not-an-email",
                    "currency": "USD",
                    "lines": [ { "sku": "SKU-A", "quantity": 1, "unit_price_amount": 100 } ]
                }),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(bad_email.code, codes::VALIDATION);
        let page = store
            .list(kernel_tenant(tenant), eghil_query::PageReq::default())
            .unwrap();
        assert!(page.items.is_empty(), "failed validation writes nothing");
    }

    #[tokio::test]
    async fn invoice_requires_paid_status() {
        let (engine, _backend, store, principal, tenant) = fixture(&[OP_PLACE, OP_ISSUE_INVOICE]);
        let context = ctx(principal, tenant);
        let placed = place(&engine, &context, &store, "wf-place").await.unwrap();
        let id = placed.result["id"].as_str().unwrap().to_string();
        let v1 = placed.result["version"].as_u64().unwrap();
        // Skipping pay: a placed (not paid) order cannot be invoiced.
        let err = engine
            .execute(
                context,
                &InvoiceHandler::new(store.clone()),
                json!({ "id": id, "expected_version": v1, "invoice_id": "inv-x" }),
                None,
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, codes::WORKFLOW);
    }

    #[tokio::test]
    async fn list_is_readonly_and_tenant_scoped() {
        let (engine, _backend, store, principal, tenant) = fixture(&[OP_PLACE, OP_LIST]);
        let context = ctx(principal, tenant);
        place(&engine, &context, &store, "list-1").await.unwrap();
        // A neighbour's order must never leak into this tenant's list.
        placed_in(&store, TenantId::new(), "other@acme.corp");

        let outcome = engine
            .execute(context, &ListHandler::new(store.clone()), json!({}), None)
            .await
            .unwrap();
        let rows = outcome.result["orders"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "tenant isolation holds");
        assert_eq!(rows[0]["customer_email"], "buyer@acme.corp");
        assert_eq!(
            outcome.receipt.deltas_written, 0,
            "a read writes no mutation"
        );
        assert_eq!(outcome.receipt.outbox_queued, 0, "a read raises no event");
    }

    /// The kernel `DomainEvent` -> `OutboxMessage` bridge, asserted on content
    /// (not just the engine's count): the event type and payload travel verbatim.
    #[test]
    fn domain_events_bridge_to_outbox_messages() {
        let store = OrderStore::in_memory();
        let tenant = TenantId::new();
        let placed = placed_in(&store, tenant, "buyer@acme.corp");
        let mut unit = CapturingUnit::default();
        queue_domain_events(&placed, &mut unit).unwrap();
        assert_eq!(unit.outbox.len(), 1);
        assert_eq!(unit.outbox[0].event, "order.placed");
        assert_eq!(unit.outbox[0].topic, "orders");
        assert_eq!(unit.outbox[0].payload["total"]["amount"], 1000);
        assert_eq!(unit.outbox[0].payload["tenant_id"], tenant.to_string());
    }

    #[derive(Default)]
    struct CapturingUnit {
        outbox: Vec<OutboxMessage>,
        mutations: usize,
    }
    impl ExecutionUnit for CapturingUnit {
        fn tenant_id(&self) -> Option<TenantId> {
            None
        }
        fn record_mutation(&mut self, _mutation: MutationRecord) {
            self.mutations += 1;
        }
        fn record_audit(&mut self, _audit: AuditRecord) {}
        fn queue_outbox(&mut self, message: OutboxMessage) {
            self.outbox.push(message);
        }
        fn mutation_count(&self) -> usize {
            self.mutations
        }
    }

    #[test]
    fn manifest_compiles_into_the_platform_graph() {
        let manifest = eghil_registry::ModuleManifest::from_toml(include_str!("../module.toml"))
            .expect("manifest parses");
        let graph = eghil_registry::PlatformGraph::compile(vec![manifest]).expect("graph compiles");
        assert_eq!(
            graph.operations.len(),
            5,
            "place + pay + issue_invoice + get + list"
        );
        assert!(graph.operations.contains_key("orders.place"));
        assert!(graph.operations.contains_key("orders.pay"));
        assert!(graph.operations.contains_key("orders.issue_invoice"));
        assert_eq!(graph.events.len(), 3, "placed + paid + invoice.issued");
        assert_eq!(graph.modules[0].routes.len(), 5);
    }

    /// The guest's declared manifest must normalize to the reviewed sidecar —
    /// the same equality `WasmHost::prepare` enforces before a load.
    #[test]
    fn declared_manifest_matches_the_sidecar() {
        let sidecar = eghil_registry::ModuleManifest::from_toml(include_str!("../module.toml"))
            .expect("sidecar parses");
        let declared =
            eghil_registry::ModuleManifest::from_json(MANIFEST_JSON).expect("manifest parses");
        assert_eq!(
            serde_json::to_value(&sidecar).unwrap(),
            serde_json::to_value(&declared).unwrap(),
            "guest manifest drifted from the reviewed sidecar"
        );
    }

    /// Test provider for the Platform phase: registers the in-memory ModelStore
    /// carrier the module provider consumes at boot. Orders carries no PHI, so
    /// no sealer is required (unlike appointments).
    struct TestModelStoreProvider;
    impl Provider for TestModelStoreProvider {
        fn name(&self) -> &str {
            "test.model-store"
        }
        fn phase(&self) -> Phase {
            Phase::Platform
        }
        fn init(&self, r: &mut ServiceRegistry) -> Result<(), BootError> {
            r.insert(
                "model.store",
                Arc::new(ModelStoreRef(Arc::new(
                    eghil_models::InMemoryModelStore::new(),
                ))),
            )?;
            Ok(())
        }
    }

    /// ADR 0020: booting the host half must leave no handler bundle in the kernel
    /// registry — the handlers live in the `eghil_mod_orders` artifact.
    #[tokio::test]
    async fn provider_boots_and_keeps_the_handler_bundle_out_of_the_kernel() {
        let mut host = eghil_lifecycle::LifecycleBoot::new();
        host.add_provider(Box::new(TestModelStoreProvider));
        host.add_provider(Box::new(ModuleProvider::new()));
        host.boot().await.expect("module boots");
        let store = host
            .registry()
            .get::<OrderStore>()
            .expect("store registered");
        assert!(store
            .list(KernelTenantId::new(), eghil_query::PageReq::default())
            .unwrap()
            .items
            .is_empty());
        assert!(
            host.registry()
                .get::<Vec<Arc<dyn OperationHandler>>>()
                .is_err(),
            "the kernel must not hold operation handlers: they live in the artifact"
        );
        assert_eq!(handlers(store.clone()).len(), 5);
    }

    #[tokio::test]
    async fn provider_fails_boot_without_a_model_store() {
        let mut host = eghil_lifecycle::LifecycleBoot::new();
        host.add_provider(Box::new(ModuleProvider::new()));
        assert!(
            host.boot().await.is_err(),
            "module must refuse to boot without the ModelStore port"
        );
    }
}

// ------------------------------------------------------------- module entry

/// What this guest declares to `WasmHost::prepare`: the reviewed sidecar
/// (`module.toml`) parsed into `ModuleManifest` and re-encoded — exactly the
/// normalization the drift comparison applies to both sides.
const MANIFEST_JSON: &str = r#"{"module":{"name":"orders","version":"0.1.0","maturity":"L0","plane":"tenant","description":"Orders & Invoicing: place, pay, invoice, list, get","api":1},"capabilities":{"get":{"profile":"READ","delta":"required","audit":"required","idempotency":"required","inputs":["id"]},"issue_invoice":{"profile":"COMMAND","delta":"required","audit":"required","idempotency":"required","inputs":["id","expected_version","invoice_id"]},"list":{"profile":"READ","delta":"required","audit":"required","idempotency":"required","inputs":["page"]},"pay":{"profile":"COMMAND","delta":"required","audit":"required","idempotency":"required","inputs":["id","expected_version"]},"place":{"profile":"COMMAND","delta":"required","audit":"required","idempotency":"required","inputs":["customer_email","currency","lines"]}},"dependencies":{"contracts":[]},"routes":[{"method":"POST","path":"/api/v1/orders","operation":"place","capability":"place","version":"v1","name":"place","resource":null,"only":[],"except":[],"middleware":[],"public":false,"deprecated":false,"response":"json","bindings":[],"plane":null,"group":null,"constraints":[],"singleton":false,"fallback":false,"excluded_middleware":[],"view":null,"view_model":null,"domain":null,"subdomain":null},{"method":"POST","path":"/api/v1/orders/{id}/pay","operation":"pay","capability":"pay","version":"v1","name":"pay","resource":null,"only":[],"except":[],"middleware":[],"public":false,"deprecated":false,"response":"json","bindings":[{"param":"id","model":"Order","with_trashed":false}],"plane":null,"group":null,"constraints":[],"singleton":false,"fallback":false,"excluded_middleware":[],"view":null,"view_model":null,"domain":null,"subdomain":null},{"method":"POST","path":"/api/v1/orders/{id}/invoice","operation":"issue_invoice","capability":"issue_invoice","version":"v1","name":"invoice","resource":null,"only":[],"except":[],"middleware":[],"public":false,"deprecated":false,"response":"json","bindings":[{"param":"id","model":"Order","with_trashed":false}],"plane":null,"group":null,"constraints":[],"singleton":false,"fallback":false,"excluded_middleware":[],"view":null,"view_model":null,"domain":null,"subdomain":null},{"method":"GET","path":"/api/v1/orders/{id}","operation":"get","capability":"get","version":"v1","name":"get","resource":null,"only":[],"except":[],"middleware":[],"public":false,"deprecated":false,"response":"json","bindings":[{"param":"id","model":"Order","with_trashed":false}],"plane":null,"group":null,"constraints":[],"singleton":false,"fallback":false,"excluded_middleware":[],"view":null,"view_model":null,"domain":null,"subdomain":null},{"method":"GET","path":"/api/v1/orders","operation":"list","capability":"list","version":"v1","name":"list","resource":null,"only":[],"except":[],"middleware":[],"public":false,"deprecated":false,"response":"json","bindings":[],"plane":null,"group":null,"constraints":[],"singleton":false,"fallback":false,"excluded_middleware":[],"view":null,"view_model":null,"domain":null,"subdomain":null}],"events":[{"name":"order.placed","stream":"data"},{"name":"order.paid","stream":"data"},{"name":"invoice.issued","stream":"data"}],"workflows":[],"validation":[{"operation":"place","field":"customer_email","rules":["required","email","max:254"],"custom":null,"attribute":null,"messages":{}},{"operation":"place","field":"currency","rules":["required","string","max:3"],"custom":null,"attribute":null,"messages":{}},{"operation":"place","field":"lines","rules":["required","array"],"custom":null,"attribute":null,"messages":{}},{"operation":"pay","field":"expected_version","rules":["required","integer","min:1"],"custom":null,"attribute":null,"messages":{}},{"operation":"issue_invoice","field":"expected_version","rules":["required","integer","min:1"],"custom":null,"attribute":null,"messages":{}},{"operation":"issue_invoice","field":"invoice_id","rules":["required","string","max:191"],"custom":null,"attribute":null,"messages":{}}],"route_groups":[],"console_commands":[],"channels":[],"url":{"defaults":{}},"config":null,"budget":{"max_memory_mb":null,"max_fuel":null,"max_concurrency":null,"execution_timeout_ms":null},"envelope_context":true}"#;

/// Build the handlers a dispatch session sees, behind the seam's host-backed
/// store: every row this guest reads or writes travels through a `host.model_*`
/// import to the store the runtime installed at boot. Orders carries no PHI, so
/// there is no sealer — the store is the plain host-backed `OrderStore`.
fn build_handlers() -> Vec<Arc<dyn OperationHandler>> {
    handlers(Arc::new(OrderStore::new(Arc::new(
        eghil_module_sdk::HostModelStore::new(),
    ))))
}

eghil_module_sdk::guest_entry! {
    manifest: MANIFEST_JSON,
    handlers: build_handlers
}
