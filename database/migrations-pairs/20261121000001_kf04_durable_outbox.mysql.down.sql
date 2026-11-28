-- Reverse the durable outbox after dependent workers have been stopped.
DROP TABLE IF EXISTS platform_outbox;
