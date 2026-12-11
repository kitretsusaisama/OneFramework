# MySQL tenant-only migration shipment

This directory is a separate, closed-world DDL shipment for one tenant database.
It is **not** the workspace migration root and must never be passed to the
workspace/control-plane migration runner.

The current `eghil-tenant-data-plane-v2` profile contains twelve relations:

- `tenants` — one local anchor row, copied and compared with authoritative
  control-plane tenant metadata after DDL;
- `delta_streams`, `delta_stones`, `audit_records`, `platform_outbox` — the
  tenant execution, audit and outbox slice;
- `appointments`, `appointments_daily`, `consents` — tenant-owned appointment,
  projection and consent relations;
- `orders`, `order_lines`, `invoices` — the tenant orders/invoicing slice;
- `idempotency_keys` — transaction-bound, tenant-local request reservations and replay receipts (KF11).

`principal_id` columns in the appointment and consent tables are opaque
references to platform identity. The tenant schema does not duplicate
`principals`, credentials, memberships or platform authorization tables.
This avoids split identity authority, but it also means cross-database
referential validation and principal-erasure fan-out must be implemented in a
governed lifecycle workflow before claiming end-to-end erasure semantics.

The shipment still does **not** provision job/workflow control, notification
queues, cache, general event, object-storage, search, replica or every other
tenant-facing service relation. The migration-derived inventory currently
records 64 unique relations in workspace MySQL migration sources: 12 are
shipped, and 52 remain explicitly `not_shipped_requires_review`. A
`tenant_id` column alone is not evidence that copying a relation into every
tenant schema is safe. A tenant must not be considered fully enrolled for
general application traffic until all required service surfaces are classified,
implemented and routed through the authenticated tenant-pool boundary.

## Safety contract

`manifest.toml` is the exact ordered allowlist. Every SQL file is checksum
verified and root-confined before DDL. Unlisted SQL files, symlinks, unknown
files, legacy workspace migration ledgers, mismatched attempts, and failed or
ambiguous attempts are rejected. After every migration and on every verification, the runner checks
that the schema contains only the profile's explicit table allowlist and no
views, triggers, routines or scheduled events. The runner uses a tenant-schema
MySQL advisory lock and records a durable attempt before applying each migration. MySQL DDL
may auto-commit; a failed or interrupted attempt requires explicit operator
reconciliation and is never blindly replayed.

The runner uses a dedicated tenant-scoped migrator principal. Runtime
application credentials are separate and do not receive DDL privileges.
Never add platform/control-plane migrations to this shipment. New tenant data
relations require a separately reviewed migration, manifest digest update,
repository routing, compatibility tests and live MySQL qualification.

Existing schemas that were previously exposed to the old workspace migration
runner may contain `eghil_migrations` or `eghil_migration_checksums`. They are
intentionally refused by this runner pending an operator-led inventory and
reconciliation; this shipment does not attempt automatic cleanup or rollback.

## KF11 transactional idempotency

Version 3 adds `idempotency_keys` to the isolated tenant schema. A reservation is
created and completed through the same tenant-authenticated schema used by the
execution transaction. The execution backend locks the exact claim token with
`SELECT ... FOR UPDATE`, performs domain/audit/outbox writes, stores the result
receipt, and commits all of them together. A crashed pre-transaction reservation
can be reclaimed only after its lease expires; an in-flight transaction holds
the row lock and fences reclamation.

## KF10.08 domain expansion

Version 2 adds the six application relations `appointments`,
`appointments_daily`, `consents`, `orders`, `order_lines` and `invoices`. The
orders graph uses composite `(tenant_id, id)` parent keys so an order line or
invoice cannot reference an order belonging to another tenant identifier,
even if a malformed row is introduced into a tenant schema. Appointments keep
the generated-column unique booking arbiter for active booked slots.

This change is source-reviewed only. Rust qualification and execution on a
restricted MySQL 8 server have not been performed in this environment.
