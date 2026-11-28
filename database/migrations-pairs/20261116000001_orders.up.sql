-- Orders & Invoicing bounded context (Domain layer): the Order aggregate root
-- (orders), its normalized line items (order_lines), and one invoice per invoiced
-- order (invoices). Persisted through the framework ModelStore port (PgModelStore
-- over kelson-models); the guest drains the aggregate's domain events to the outbox.
-- orders.version is the optimistic-lock column the store compare-and-swaps on every
-- transition; invoices.order_id UNIQUE is the database's double-invoice guard.
-- RLS is enabled at creation: every policy is unset-deny by construction (MNC-P6-1).

CREATE TABLE IF NOT EXISTS orders (
    id             uuid PRIMARY KEY,
    tenant_id      uuid NOT NULL REFERENCES tenants(id),
    customer_email text NOT NULL,
    currency       text NOT NULL,
    status         text NOT NULL DEFAULT 'draft',
    invoice_id     text,
    version        bigint NOT NULL DEFAULT 1,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    deleted_at     timestamptz
);
CREATE INDEX IF NOT EXISTS ix_orders_tenant ON orders (tenant_id);

CREATE TABLE IF NOT EXISTS order_lines (
    id                  uuid PRIMARY KEY,
    order_id            uuid NOT NULL REFERENCES orders(id),
    tenant_id           uuid NOT NULL REFERENCES tenants(id),
    line_no             integer NOT NULL,
    line_key            text NOT NULL,
    sku                 text NOT NULL,
    quantity            integer NOT NULL,
    unit_price_amount   bigint NOT NULL,
    unit_price_currency text NOT NULL,
    created_at          timestamptz NOT NULL DEFAULT now(),
    deleted_at          timestamptz
);
CREATE INDEX IF NOT EXISTS ix_order_lines_tenant ON order_lines (tenant_id);
CREATE INDEX IF NOT EXISTS ix_order_lines_order ON order_lines (order_id);

CREATE TABLE IF NOT EXISTS invoices (
    id             uuid PRIMARY KEY,
    order_id       uuid NOT NULL REFERENCES orders(id),
    invoice_key    text NOT NULL,
    tenant_id      uuid NOT NULL REFERENCES tenants(id),
    total_amount   bigint NOT NULL,
    total_currency text NOT NULL,
    issued_at      timestamptz NOT NULL DEFAULT now(),
    created_at     timestamptz NOT NULL DEFAULT now(),
    deleted_at     timestamptz
);
CREATE UNIQUE INDEX IF NOT EXISTS ux_invoices_order ON invoices (order_id);
CREATE INDEX IF NOT EXISTS ix_invoices_tenant ON invoices (tenant_id);

-- Row-Level Security: tenant isolation enforced at the database boundary, not
-- only in the port layer. Binds kelson_tenant; kelson_platform bypasses.
ALTER TABLE orders ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation_orders ON orders;
CREATE POLICY tenant_isolation_orders ON orders
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');

ALTER TABLE order_lines ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation_order_lines ON order_lines;
CREATE POLICY tenant_isolation_order_lines ON order_lines
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');

ALTER TABLE invoices ENABLE ROW LEVEL SECURITY;
DROP POLICY IF EXISTS tenant_isolation_invoices ON invoices;
CREATE POLICY tenant_isolation_invoices ON invoices
    USING (tenant_id = kelson_current_tenant() OR current_user = 'kelson_platform');