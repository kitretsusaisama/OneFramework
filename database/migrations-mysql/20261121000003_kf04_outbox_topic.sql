-- KF-04 CONT-03B: preserve broker routing/topic during canonical execution cutover.
ALTER TABLE platform_outbox
    ADD COLUMN topic VARCHAR(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL DEFAULT '';
UPDATE platform_outbox SET topic = event_type WHERE topic = '';
