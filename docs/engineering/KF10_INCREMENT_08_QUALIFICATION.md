# KF10 Increment 08 — MySQL tenant business-domain shipment

**Disposition: CANDIDATE / NOT ACCEPTED**

## Scope delivered

The dedicated MySQL tenant-only schema shipment has advanced from the five-relation execution core to `kelson-tenant-data-plane-v2`.

Version 2 adds six application relations:

- `appointments` and `appointments_daily`;
- `consents`;
- `orders`, `order_lines` and `invoices`.

All six have a foreign key to the local tenant anchor. Appointment booking uniqueness remains enforced with generated active columns so cancelled or soft-deleted rows do not occupy the booked-slot key. Order children use composite `(tenant_id, order_id)` foreign keys to `(tenant_id, id)` on `orders`; this prevents a child row from referring to an order under a different tenant key. Invoice `order_id` remains unique to preserve the one-invoice-per-order invariant.

Platform identity tables are not replicated into tenant schemas. `principal_id` in appointment/consent data is an opaque reference to the central identity plane. The database cannot enforce a cross-schema principal FK; authenticated membership validation and cross-database principal-erasure fan-out remain outstanding lifecycle controls.

## Static relation inventory

A stricter migration-derived scan found **64 unique relation names** in the MySQL workspace migration sources. The earlier count of 65 included the SQL token `IF` captured by a loose regular expression; that count was incorrect and is superseded here.

| Disposition | Relations |
|---|---:|
| In tenant-only v2 shipment | 11 |
| Outside shipment; ownership/dependency review required | 53 |
| Total migration-derived relation names | 64 |

The machine-readable register is `KF10_MYSQL_RELATION_INVENTORY.json`. It records source migration paths, whether the DDL shows a `tenant_id` signal, whether the relation references the tenant anchor, and current shipment disposition. `tenant_id` is a signal, not a safety certification. This is not a live `information_schema`, effective-grant, repository-call-site or runtime-routing audit.

## Verification performed

| Check | Result |
|---|---:|
| KF10 static source guard | 65/65 passed |
| Python repository regression suite | 84/84 passed |
| Tenant shipment manifest entries | 2 ordered versions |
| Tenant shipment SQL checksum checks | 2/2 passed |
| Tenant shipment SQL byte size | 12,330 bytes |
| Migration-derived relation inventory | 64 relations; 11 shipped; 53 review-required |
| KF-00 repository integrity | Blocked: 4 blockers |
| KF-01 architecture governance | Blocked: 2 blockers; 181 warnings |

## Not run

- Cargo metadata, formatting, compilation, Rust unit/integration tests, Clippy and doc tests: not run (`cargo`/`rustc` unavailable; `crates/build` is missing from the archive).
- MySQL migration execution, restricted-principal checks, CHECK/FK enforcement, DDL interruption recovery, tenant-pool checkout, and concurrent tenant isolation tests: not run (`mysql` client/server unavailable).
- PostgreSQL live RLS and role privilege adversarial tests: not run (`psql`/server unavailable).

## Remaining critical acceptance blockers

1. Route every tenant-scoped `ModelStore` and read-model operation through authenticated tenant-pool checkout; the existing registry does not prove all generic stores/queries/workers use it.
2. Complete MySQL schemas and routing for the remaining tenant services, including jobs/workflows, notification, cache, events, object storage, search and replicas.
3. Validate opaque principal references against central membership/identity and implement transactional or saga-governed cross-database erasure fan-out.
4. Wire authenticated Platform-plane HTTP/worker ingress and first-operator bootstrap.
5. Complete lifecycle export, region migration, deletion, restore, crash reconciliation and provider side-effect idempotency.
6. Connect support elevation to the approval engine and KF05 effect fencing; revalidate the lease inside every protected effect transaction.
7. Restore `crates/build`, clear repository/architecture preflight blockers, compile and test Rust, and execute live PostgreSQL/MySQL adversarial qualification.

**Acceptance decision:** KF10 remains **NOT_ACCEPTED**. The shipment is a source candidate and must not be treated as a production-ready tenant data plane.
