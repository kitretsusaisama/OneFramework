-- P6.1.1c MySQL mirror: MySQL 8 has no native Row-Level Security.
-- Tenancy on MySQL is enforced at the query/port layer (tenant_id predicate
-- on every ModelStore, JobStore, and repository query), declared honestly in
-- adapters/eghil-persistence-mysql/adapter.toml (`row_level_security = false`).
SELECT 1;

