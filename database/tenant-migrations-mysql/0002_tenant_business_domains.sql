-- KF10.08: tenant-owned business relations used by the existing
-- appointments, consent and orders bounded contexts.
--
-- This is a tenant-schema shipment, not a workspace migration. Platform
-- principals/memberships are NOT copied into this schema. principal_id is an
-- opaque identity reference validated by the authenticated application
-- context; cross-database referential integrity and erasure fan-out remain a
-- separately governed lifecycle operation.

CREATE TABLE appointments (
    id            BINARY(16) PRIMARY KEY,
    tenant_id     BINARY(16) NOT NULL,
    patient       VARCHAR(191) NOT NULL,
    slot          VARCHAR(64) NOT NULL,
    status        VARCHAR(16) NOT NULL DEFAULT 'booked',
    version       BIGINT NOT NULL DEFAULT 1,
    principal_id  BINARY(16) NULL,
    created_at    DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at    DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    deleted_at    DATETIME(6) NULL,
    tenant_id_active BINARY(16)
        GENERATED ALWAYS AS (IF(deleted_at IS NULL AND status = 'booked', tenant_id, NULL)) STORED,
    patient_active VARCHAR(191)
        GENERATED ALWAYS AS (IF(deleted_at IS NULL AND status = 'booked', patient, NULL)) STORED,
    slot_active VARCHAR(64)
        GENERATED ALWAYS AS (IF(deleted_at IS NULL AND status = 'booked', slot, NULL)) STORED,
    CONSTRAINT ck_tenant_appointments_status CHECK (status IN ('booked', 'cancelled')),
    CONSTRAINT ck_tenant_appointments_version CHECK (version >= 1),
    CONSTRAINT fk_tenant_appointments_anchor FOREIGN KEY (tenant_id) REFERENCES tenants(id),
    UNIQUE KEY uq_tenant_appointments_booked_slot (tenant_id_active, patient_active, slot_active),
    KEY ix_tenant_appointments_tenant (tenant_id),
    KEY ix_tenant_appointments_principal (tenant_id, principal_id),
    KEY ix_tenant_appointments_slot (tenant_id, slot)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE appointments_daily (
    id          BINARY(16) PRIMARY KEY,
    tenant_id   BINARY(16) NOT NULL,
    slot        VARCHAR(64) NOT NULL,
    status      VARCHAR(64) NOT NULL,
    created_at  DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    CONSTRAINT fk_tenant_appointments_daily_anchor FOREIGN KEY (tenant_id) REFERENCES tenants(id),
    KEY ix_tenant_appointments_daily (tenant_id, created_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE consents (
    id           BINARY(16) PRIMARY KEY,
    tenant_id    BINARY(16) NOT NULL,
    principal_id BINARY(16) NOT NULL,
    subject      VARCHAR(191) NOT NULL,
    kind         VARCHAR(16) NOT NULL,
    granted_at   DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    revoked_at   DATETIME(6) NULL,
    CONSTRAINT ck_tenant_consents_kind CHECK (kind IN ('email', 'sms', 'push')),
    CONSTRAINT fk_tenant_consents_anchor FOREIGN KEY (tenant_id) REFERENCES tenants(id),
    UNIQUE KEY uq_tenant_consents_subject (tenant_id, principal_id, subject, kind),
    KEY ix_tenant_consents_principal (tenant_id, principal_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE orders (
    id             BINARY(16) PRIMARY KEY,
    tenant_id      BINARY(16) NOT NULL,
    customer_email VARCHAR(254) NOT NULL,
    currency       VARCHAR(3) NOT NULL,
    status         VARCHAR(16) NOT NULL DEFAULT 'draft',
    invoice_id     VARCHAR(191) NULL,
    version        BIGINT NOT NULL DEFAULT 1,
    created_at     DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    updated_at     DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    deleted_at     DATETIME(6) NULL,
    CONSTRAINT ck_tenant_orders_status CHECK (status IN ('draft', 'placed', 'paid', 'invoiced')),
    CONSTRAINT ck_tenant_orders_version CHECK (version >= 1),
    CONSTRAINT fk_tenant_orders_anchor FOREIGN KEY (tenant_id) REFERENCES tenants(id),
    UNIQUE KEY uq_tenant_orders_id (tenant_id, id),
    KEY ix_tenant_orders_tenant (tenant_id, created_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE order_lines (
    id                  BINARY(16) PRIMARY KEY,
    order_id            BINARY(16) NOT NULL,
    tenant_id           BINARY(16) NOT NULL,
    line_no             INT NOT NULL,
    line_key            VARCHAR(191) NOT NULL,
    sku                 VARCHAR(191) NOT NULL,
    quantity            INT NOT NULL,
    unit_price_amount   BIGINT NOT NULL,
    unit_price_currency VARCHAR(3) NOT NULL,
    created_at          DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    deleted_at          DATETIME(6) NULL,
    CONSTRAINT ck_tenant_order_lines_quantity CHECK (quantity > 0),
    CONSTRAINT ck_tenant_order_lines_line_no CHECK (line_no >= 0),
    CONSTRAINT fk_tenant_order_lines_anchor FOREIGN KEY (tenant_id) REFERENCES tenants(id),
    CONSTRAINT fk_tenant_order_lines_order FOREIGN KEY (tenant_id, order_id)
        REFERENCES orders(tenant_id, id),
    UNIQUE KEY uq_tenant_order_lines_order_line (tenant_id, order_id, line_no),
    KEY ix_tenant_order_lines_order (tenant_id, order_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE invoices (
    id             BINARY(16) PRIMARY KEY,
    order_id       BINARY(16) NOT NULL,
    invoice_key    VARCHAR(191) NOT NULL,
    tenant_id      BINARY(16) NOT NULL,
    total_amount   BIGINT NOT NULL,
    total_currency VARCHAR(3) NOT NULL,
    issued_at      DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    created_at     DATETIME(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
    deleted_at     DATETIME(6) NULL,
    CONSTRAINT fk_tenant_invoices_anchor FOREIGN KEY (tenant_id) REFERENCES tenants(id),
    CONSTRAINT fk_tenant_invoices_order FOREIGN KEY (tenant_id, order_id)
        REFERENCES orders(tenant_id, id),
    UNIQUE KEY uq_tenant_invoices_order (order_id),
    KEY ix_tenant_invoices_tenant (tenant_id, issued_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
