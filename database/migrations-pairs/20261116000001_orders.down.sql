-- Reverse the Orders & Invoicing schema (reversible pair). Dropping a table
-- removes its RLS policies and row-security setting implicitly in PostgreSQL,
-- so no separate DROP POLICY is needed; DROP TABLE is dialect-neutral, and the
-- order respects the foreign keys (invoices and order_lines reference orders).
DROP TABLE IF EXISTS invoices;
DROP TABLE IF EXISTS order_lines;
DROP TABLE IF EXISTS orders;