//! Persisted models for the Orders & Invoicing bounded context. Each mirrors
//! its SQL migration exactly (database/migrations/*orders*.sql). State sits
//! behind the framework `ModelStore` port: `InMemoryModelStore` in tests and
//! degraded boot, `PgModelStore`/`MySqlModelStore` in production.
//!
//! The Order aggregate is persisted as a root row (`orders`) plus normalized
//! child rows (`order_lines`); `invoices` carries one row per invoiced order
//! (unique `order_id` = the database's double-invoice guard). `orders.version`
//! is the optimistic-lock column the store compare-and-swaps on every
//! transition.

use eghil_models::{FieldDef, FieldType, ModelDef};

/// The order aggregate root row.
pub fn order_model() -> ModelDef {
    ModelDef::new("Order", "orders")
        .tenant_scoped()
        .version_column("version")
        .field(FieldDef::new("id", FieldType::Uuid).required())
        .field(FieldDef::new("tenant_id", FieldType::Uuid).required())
        // Customer contact is PII: redacted in logs/projections unless an
        // elevated plane allows it. Not sealed at rest (no PHI lane here).
        .field(
            FieldDef::new("customer_email", FieldType::Text)
                .required()
                .sensitive(),
        )
        .field(FieldDef::new("currency", FieldType::Text).required())
        .field(
            FieldDef::new(
                "status",
                FieldType::Enum {
                    variants: vec![
                        "draft".into(),
                        "placed".into(),
                        "paid".into(),
                        "invoiced".into(),
                    ],
                },
            )
            .required()
            .with_default("'draft'"),
        )
        .field(FieldDef::new("invoice_id", FieldType::Text))
        .field(
            FieldDef::new("version", FieldType::Int64)
                .required()
                .with_default("1"),
        )
        .field(
            FieldDef::new("created_at", FieldType::Timestamp)
                .required()
                .with_default("now()"),
        )
        .field(
            FieldDef::new("updated_at", FieldType::Timestamp)
                .required()
                .with_default("now()"),
        )
        .field(FieldDef::new("deleted_at", FieldType::Timestamp))
}

/// A normalized line-item child row. `line_key` carries the domain line id;
/// `line_no` preserves the aggregate's line order on rehydration.
pub fn order_line_model() -> ModelDef {
    ModelDef::new("OrderLine", "order_lines")
        .tenant_scoped()
        .field(FieldDef::new("id", FieldType::Uuid).required())
        .field(
            FieldDef::new("order_id", FieldType::Uuid)
                .required()
                .indexed(),
        )
        .field(FieldDef::new("tenant_id", FieldType::Uuid).required())
        .field(FieldDef::new("line_no", FieldType::Int32).required())
        .field(FieldDef::new("line_key", FieldType::Text).required())
        .field(FieldDef::new("sku", FieldType::Text).required())
        .field(FieldDef::new("quantity", FieldType::Int32).required())
        .field(FieldDef::new("unit_price_amount", FieldType::Int64).required())
        .field(FieldDef::new("unit_price_currency", FieldType::Text).required())
        .field(
            FieldDef::new("created_at", FieldType::Timestamp)
                .required()
                .with_default("now()"),
        )
        .field(FieldDef::new("deleted_at", FieldType::Timestamp))
}

/// One invoice per invoiced order. `order_id` is UNIQUE: the database refuses a
/// second invoice for the same order (the contention arbiter, mirroring the
/// appointments partial-unique-index posture).
pub fn invoice_model() -> ModelDef {
    ModelDef::new("Invoice", "invoices")
        .tenant_scoped()
        .field(FieldDef::new("id", FieldType::Uuid).required())
        .field(
            FieldDef::new("order_id", FieldType::Uuid)
                .required()
                .unique(),
        )
        // The domain invoice identifier (e.g. "INV-2027-0001"); the row `id`
        // is a surrogate UUID, so the business key lives in its own column.
        .field(FieldDef::new("invoice_key", FieldType::Text).required())
        .field(FieldDef::new("tenant_id", FieldType::Uuid).required())
        .field(FieldDef::new("total_amount", FieldType::Int64).required())
        .field(FieldDef::new("total_currency", FieldType::Text).required())
        .field(
            FieldDef::new("issued_at", FieldType::Timestamp)
                .required()
                .with_default("now()"),
        )
        .field(
            FieldDef::new("created_at", FieldType::Timestamp)
                .required()
                .with_default("now()"),
        )
        .field(FieldDef::new("deleted_at", FieldType::Timestamp))
}
