//! Counter module: increment, decrement, get with storage and notifications.
//!
//! Phase 5 complex module: exercises the ADR 0020 seam more thoroughly than
//! the echo module. Uses HostModelStore for persistence, record_notification
//! for change notifications, and record_write for mutation records.

use std::sync::Arc;

use eghil_context::ExecutionContext;
use eghil_execution::{BoxFuture, ExecutionPlan, ExecutionUnit, MutationRecord, OperationHandler};
use eghil_foundation::{AppError, ExecutionProfileKind, OperationId, TenantId};
use eghil_models::{FieldDef, FieldType, ModelDef, ModelStore, Record};
use eghil_module_sdk::{self, HostModelStore};
use serde_json::{json, Value};
use uuid::Uuid;

pub const OP_GET: &str = "counter.get";
pub const OP_INCREMENT: &str = "counter.increment";
pub const OP_DECREMENT: &str = "counter.decrement";
pub const OP_RESET: &str = "counter.reset";

pub const EVENT_CHANGED: &str = "counter.changed";

/// Model name for the counter store.
pub const COUNTER_MODEL: &str = "Counter";

/// Build the counter model definition.
pub fn counter_model() -> ModelDef {
    ModelDef::new(COUNTER_MODEL, "counters")
        .tenant_scoped()
        .field(FieldDef::new("id", FieldType::Uuid).required())
        .field(FieldDef::new("tenant_id", FieldType::Uuid).required())
        .field(FieldDef::new("key", FieldType::Text).required())
        .field(FieldDef::new("value", FieldType::Int64).required())
}

/// Helper: extract a text field from input.
fn text_field(input: &Value, key: &str) -> String {
    input
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

/// Helper: extract an i64 field from input.
fn int_field(input: &Value, key: &str) -> i64 {
    input.get(key).and_then(|v| v.as_i64()).unwrap_or(1)
}

/// Helper: require tenant from context.
fn require_tenant(ctx: &ExecutionContext) -> Result<TenantId, AppError> {
    ctx.tenant
        .as_ref()
        .map(|t| t.id)
        .ok_or_else(|| AppError::denied("tenant required"))
}

/// Get handler: read the current counter value.
pub struct GetHandler {
    plan: ExecutionPlan,
    store: Arc<HostModelStore>,
}

impl GetHandler {
    pub fn new(store: Arc<HostModelStore>) -> Self {
        let mut plan =
            ExecutionPlan::new(OperationId::from_static(OP_GET), ExecutionProfileKind::Read);
        plan.authorization.required = false;
        Self { plan, store }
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
            let tenant = require_tenant(&ctx)?;
            let key = text_field(&input, "key");
            if key.is_empty() {
                return Err(AppError::validation("key is required"));
            }
            let filters = vec![eghil_models::FieldFilter::Cmp {
                field: "key".into(),
                op: eghil_models::FilterOp::Eq,
                value: serde_json::json!(key),
            }];
            let page = self.store.list(
                &counter_model(),
                Some(tenant),
                &filters,
                &eghil_models::ListOpts::default(),
            )?;
            let value = page
                .items
                .first()
                .and_then(|r| r.get("value"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            Ok(json!({ "key": key, "value": value }))
        })();
        Box::pin(async move { outcome })
    }
}

/// Increment handler: add to the counter value.
pub struct IncrementHandler {
    plan: ExecutionPlan,
    store: Arc<HostModelStore>,
}

impl IncrementHandler {
    pub fn new(store: Arc<HostModelStore>) -> Self {
        let mut plan = ExecutionPlan::new(
            OperationId::from_static(OP_INCREMENT),
            ExecutionProfileKind::Command,
        );
        plan.authorization.required = false;
        Self { plan, store }
    }
}

impl OperationHandler for IncrementHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        let outcome = (|| -> Result<Value, AppError> {
            let tenant = require_tenant(&ctx)?;
            let key = text_field(&input, "key");
            if key.is_empty() {
                return Err(AppError::validation("key is required"));
            }
            let amount = int_field(&input, "amount");

            let filters = vec![eghil_models::FieldFilter::Cmp {
                field: "key".into(),
                op: eghil_models::FilterOp::Eq,
                value: serde_json::json!(key),
            }];
            let page = self.store.list(
                &counter_model(),
                Some(tenant),
                &filters,
                &eghil_models::ListOpts::default(),
            )?;

            let (current, id) = if let Some(row) = page.items.first() {
                let current = row.get("value").and_then(|v| v.as_i64()).unwrap_or(0);
                let id = row
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                (current, id)
            } else {
                (0, Uuid::now_v7().to_string())
            };

            let new_value = current + amount;

            // Delete old row if exists
            if !id.is_empty() {
                if let Ok(uuid) = Uuid::parse_str(&id) {
                    let _ = self.store.delete(&counter_model(), uuid, Some(tenant));
                }
            }

            // Insert new row
            let mut record = Record::new();
            record.insert("id".into(), serde_json::json!(id));
            record.insert(
                "tenant_id".into(),
                serde_json::json!(tenant.as_uuid().to_string()),
            );
            record.insert("key".into(), serde_json::json!(key));
            record.insert("value".into(), serde_json::json!(new_value));
            self.store.insert(&counter_model(), &record)?;

            unit.record_mutation(MutationRecord {
                resource_type: "counter".into(),
                resource_id: Some(Uuid::parse_str(&id).unwrap_or(Uuid::nil())),
                resource_version: 1,
                before: Some(serde_json::json!({"value": current})),
                after: serde_json::json!({"value": new_value}),
                stream: None,
            });

            eghil_module_sdk::record_notification(&json!({
                "event": "counter.changed",
                "key": key,
                "old_value": current,
                "new_value": new_value,
            }));

            Ok(json!({ "key": key, "value": new_value }))
        })();
        Box::pin(async move { outcome })
    }
}

/// Decrement handler.
pub struct DecrementHandler {
    plan: ExecutionPlan,
    store: Arc<HostModelStore>,
}

impl DecrementHandler {
    pub fn new(store: Arc<HostModelStore>) -> Self {
        let mut plan = ExecutionPlan::new(
            OperationId::from_static(OP_DECREMENT),
            ExecutionProfileKind::Command,
        );
        plan.authorization.required = false;
        Self { plan, store }
    }
}

impl OperationHandler for DecrementHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        let outcome = (|| -> Result<Value, AppError> {
            let tenant = require_tenant(&ctx)?;
            let key = text_field(&input, "key");
            if key.is_empty() {
                return Err(AppError::validation("key is required"));
            }
            let amount = int_field(&input, "amount");

            let filters = vec![eghil_models::FieldFilter::Cmp {
                field: "key".into(),
                op: eghil_models::FilterOp::Eq,
                value: serde_json::json!(key),
            }];
            let page = self.store.list(
                &counter_model(),
                Some(tenant),
                &filters,
                &eghil_models::ListOpts::default(),
            )?;

            if let Some(row) = page.items.first() {
                let current = row.get("value").and_then(|v| v.as_i64()).unwrap_or(0);
                let id = row
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let new_value = current - amount;

                if !id.is_empty() {
                    if let Ok(uuid) = Uuid::parse_str(&id) {
                        let _ = self.store.delete(&counter_model(), uuid, Some(tenant));
                    }
                }

                let mut record = Record::new();
                record.insert("id".into(), serde_json::json!(id));
                record.insert(
                    "tenant_id".into(),
                    serde_json::json!(tenant.as_uuid().to_string()),
                );
                record.insert("key".into(), serde_json::json!(key));
                record.insert("value".into(), serde_json::json!(new_value));
                self.store.insert(&counter_model(), &record)?;

                unit.record_mutation(MutationRecord {
                    resource_type: "counter".into(),
                    resource_id: Some(Uuid::parse_str(&id).unwrap_or(Uuid::nil())),
                    resource_version: 1,
                    before: Some(serde_json::json!({"value": current})),
                    after: serde_json::json!({"value": new_value}),
                    stream: None,
                });

                eghil_module_sdk::record_notification(&json!({
                    "event": "counter.changed",
                    "key": key,
                    "old_value": current,
                    "new_value": new_value,
                }));

                Ok(json!({ "key": key, "value": new_value }))
            } else {
                Err(AppError::not_found("counter not found"))
            }
        })();
        Box::pin(async move { outcome })
    }
}

/// Reset handler: reset counter to 0.
pub struct ResetHandler {
    plan: ExecutionPlan,
    store: Arc<HostModelStore>,
}

impl ResetHandler {
    pub fn new(store: Arc<HostModelStore>) -> Self {
        let mut plan = ExecutionPlan::new(
            OperationId::from_static(OP_RESET),
            ExecutionProfileKind::Command,
        );
        plan.authorization.required = false;
        Self { plan, store }
    }
}

impl OperationHandler for ResetHandler {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        input: Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        let outcome = (|| -> Result<Value, AppError> {
            let tenant = require_tenant(&ctx)?;
            let key = text_field(&input, "key");
            if key.is_empty() {
                return Err(AppError::validation("key is required"));
            }

            let filters = vec![eghil_models::FieldFilter::Cmp {
                field: "key".into(),
                op: eghil_models::FilterOp::Eq,
                value: serde_json::json!(key),
            }];
            let page = self.store.list(
                &counter_model(),
                Some(tenant),
                &filters,
                &eghil_models::ListOpts::default(),
            )?;

            if let Some(row) = page.items.first() {
                let id = row
                    .get("id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let _ = self.store.delete(
                    &counter_model(),
                    Uuid::parse_str(&id).unwrap_or(Uuid::nil()),
                    Some(tenant),
                );

                let mut record = Record::new();
                record.insert("id".into(), serde_json::json!(id));
                record.insert(
                    "tenant_id".into(),
                    serde_json::json!(tenant.as_uuid().to_string()),
                );
                record.insert("key".into(), serde_json::json!(key));
                record.insert("value".into(), serde_json::json!(0));
                self.store.insert(&counter_model(), &record)?;

                unit.record_mutation(MutationRecord {
                    resource_type: "counter".into(),
                    resource_id: Some(Uuid::parse_str(&id).unwrap_or(Uuid::nil())),
                    resource_version: 1,
                    before: Some(serde_json::json!({"value": row.get("value")})),
                    after: serde_json::json!({"value": 0}),
                    stream: None,
                });

                eghil_module_sdk::record_notification(&json!({
                    "event": "counter.changed",
                    "key": key,
                    "old_value": row.get("value"),
                    "new_value": 0,
                }));
            } else {
                let id = Uuid::now_v7();
                let mut record = Record::new();
                record.insert("id".into(), serde_json::json!(id.to_string()));
                record.insert(
                    "tenant_id".into(),
                    serde_json::json!(tenant.as_uuid().to_string()),
                );
                record.insert("key".into(), serde_json::json!(key));
                record.insert("value".into(), serde_json::json!(0));
                self.store.insert(&counter_model(), &record)?;
            }

            Ok(json!({ "key": key, "value": 0 }))
        })();
        Box::pin(async move { outcome })
    }
}

/// All operation handlers of this module.
fn build_handlers() -> Vec<Arc<dyn OperationHandler>> {
    let store = Arc::new(HostModelStore::new());
    vec![
        Arc::new(GetHandler::new(store.clone())),
        Arc::new(IncrementHandler::new(store.clone())),
        Arc::new(DecrementHandler::new(store.clone())),
        Arc::new(ResetHandler::new(store)),
    ]
}

/// The manifest this guest declares.
const MANIFEST_JSON: &str = r#"{"module":{"name":"counter","version":"0.1.0","maturity":"L0","plane":"tenant","description":"Counter module: increment, decrement, get with storage and notifications","api":1,"envelope_context":true},"capabilities":{"decrement":{"profile":"COMMAND","delta":"required","audit":"required","idempotency":"required","inputs":["key","amount"]},"get":{"profile":"READ","delta":"required","audit":"required","idempotency":"required","inputs":["key"]},"increment":{"profile":"COMMAND","delta":"required","audit":"required","idempotency":"required","inputs":["key","amount"]},"reset":{"profile":"COMMAND","delta":"required","audit":"required","idempotency":"required","inputs":["key"]}},"dependencies":{"contracts":[]},"routes":[{"method":"GET","path":"/api/v1/counter","operation":"get","capability":"get","name":"get","public":true},{"method":"POST","path":"/api/v1/counter/increment","operation":"increment","capability":"increment","name":"increment"},{"method":"POST","path":"/api/v1/counter/decrement","operation":"decrement","capability":"decrement","name":"decrement"},{"method":"POST","path":"/api/v1/counter/reset","operation":"reset","capability":"reset","name":"reset"}],"events":[{"name":"counter.changed","stream":"data"}],"workflows":[],"validation":[],"route_groups":[],"console_commands":[],"channels":[],"url":{"defaults":{}},"config":null,"budget":{"max_memory_mb":null,"max_fuel":null,"max_concurrency":null,"execution_timeout_ms":null}}"#;

eghil_module_sdk::guest_entry! {
    manifest: MANIFEST_JSON,
    handlers: build_handlers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_handler_plan() {
        let h = GetHandler::new(Arc::new(HostModelStore::new()));
        assert_eq!(h.plan.operation.as_str(), "counter.get");
    }

    #[test]
    fn increment_handler_plan() {
        let h = IncrementHandler::new(Arc::new(HostModelStore::new()));
        assert_eq!(h.plan.operation.as_str(), "counter.increment");
    }

    #[test]
    fn decrement_handler_plan() {
        let h = DecrementHandler::new(Arc::new(HostModelStore::new()));
        assert_eq!(h.plan.operation.as_str(), "counter.decrement");
    }

    #[test]
    fn reset_handler_plan() {
        let h = ResetHandler::new(Arc::new(HostModelStore::new()));
        assert_eq!(h.plan.operation.as_str(), "counter.reset");
    }

    #[test]
    fn build_handlers_returns_four() {
        let handlers = build_handlers();
        assert_eq!(handlers.len(), 4);
    }

    #[test]
    fn manifest_json_parses() {
        let v: serde_json::Value = serde_json::from_str(MANIFEST_JSON).unwrap();
        assert_eq!(v["module"]["name"], "counter");
        assert_eq!(v["module"]["version"], "0.1.0");
        assert_eq!(v["capabilities"].as_object().unwrap().len(), 4);
    }

    #[test]
    fn counter_model_has_fields() {
        let m = counter_model();
        assert_eq!(m.name, "Counter");
        assert_eq!(m.table, "counters");
    }
}
