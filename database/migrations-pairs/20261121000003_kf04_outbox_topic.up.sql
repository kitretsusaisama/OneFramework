-- KF-04 CONT-03B: preserve broker routing/topic during canonical execution cutover.
ALTER TABLE platform_outbox ADD COLUMN topic VARCHAR(255) NOT NULL DEFAULT '';
UPDATE platform_outbox SET topic = event_type WHERE topic = '';
