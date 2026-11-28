-- MySQL 8 dialect twin of database/migrations/20261116000001_orders.sql.
-- uuid: BINARY(16) (sqlx MySQL Uuid codec is binary). MySQL 8 has no native
-- Row-Level Security; tenancy is enforced at the query/port layer (a tenant_id
-- predicate on every ModelStore query), declared honestly in the MySQL adapter
-- (row_level_security = false). invoices.order_id UNIQUE is the double-invoice
-- guard on both fabrics; orders.version is the optimistic-lock column.
CREATE TABLE IF NOT EXISTS orders (
    id             BINARY(16) PRIMARY KEY,
    tenant_id      BINARY(16) NOT NULL,
    customer_email VARCHAR(254) NOT NULL,
    currency       VARCHAR(3) NOT NULL,
    status         VARCHAR(16) NOT NULL DEFAULT 'draft',
    invoice_id     VARCHAR(191),
    version        bigint NOT NULL DEFAULT 1,
    created_at     DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at     DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    deleted_at     DATETIME(6),
    FOREIGN KEY (tenant_id) REFERENCES tenants(id)
) DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE INDEX ix_orders_tenant ON orders (tenant_id);

CREATE TABLE IF NOT EXISTS order_lines (
    id                  BINARY(16) PRIMARY KEY,
    order_id            BINARY(16) NOT NULL,
    tenant_id           BINARY(16) NOT NULL,
    line_no             int NOT NULL,
    line_key            VARCHAR(191) NOT NULL,
    sku                 VARCHAR(191) NOT NULL,
    quantity            int NOT NULL,
    unit_price_amount   bigint NOT NULL,
    unit_price_currency VARCHAR(3) NOT NULL,
    created_at          DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    deleted_at          DATETIME(6),
    FOREIGN KEY (order_id) REFERENCES orders(id),
    FOREIGN KEY (tenant_id) REFERENCES tenants(id)
) DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE INDEX ix_order_lines_tenant ON order_lines (tenant_id);
CREATE INDEX ix_order_lines_order ON order_lines (order_id);

CREATE TABLE IF NOT EXISTS invoices (
    id             BINARY(16) PRIMARY KEY,
    order_id       BINARY(16) NOT NULL,
    invoice_key    VARCHAR(191) NOT NULL,
    tenant_id      BINARY(16) NOT NULL,
    total_amount   bigint NOT NULL,
    total_currency VARCHAR(3) NOT NULL,
    issued_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    created_at     DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    deleted_at     DATETIME(6),
    FOREIGN KEY (order_id) REFERENCES orders(id),
    FOREIGN KEY (tenant_id) REFERENCES tenants(id)
) DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
CREATE UNIQUE INDEX ux_invoices_order ON invoices (order_id);
CREATE INDEX ix_invoices_tenant ON invoices (tenant_id);