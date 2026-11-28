-- Remove the routing topic introduced for the durable outbox.
ALTER TABLE platform_outbox DROP COLUMN topic;
