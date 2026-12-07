# KF04 CONT-04 — Publisher delivery certainty and lease lifecycle

**Status:** provider-neutral source implementation present; concrete broker and live transport qualification open.

## Implemented source contract

`BrokerTransport` accepts a `BrokerPublishRequest` containing:

- stable `event_id`;
- stable `idempotency_key` equal to the canonical event UUID string;
- `event_type` and persisted `topic`;
- tenant identity;
- serialized event envelope.

A concrete broker client must return a receipt on confirmed acceptance or a `BrokerTransportError` with an explicit `PublishFailureKind` classification. The adapter does not infer certainty from error text.

The relay worker claims no more events than `max_in_flight`, publishes concurrently within that cap, renews each active lease using the storage port, and enforces a publisher deadline. Heartbeat failure, deadline expiry, or `UnknownOutcome` becomes `Indeterminate`. Only a proved-not-accepted transient result is retryable. Permanent rejection is dead-lettered only when the provider has proved non-acceptance.

## Critical distinction

A stable client idempotency key is not proof that a broker deduplicates messages. The provider adapter must document and test the actual provider semantics, including scope, retention, partitioning/session behavior and response receipt durability. If the broker cannot deduplicate, consumers must still enforce inbox idempotency.

## Concrete provider work still required

Choose the production broker and implement its `BrokerTransport` with transport-specific evidence for:

1. failure before dispatch;
2. broker acceptance with acknowledgement received;
3. broker acceptance followed by acknowledgement loss;
4. rejection/throttle before acceptance;
5. socket timeout after dispatch may have started;
6. producer reconnect and retry with same event ID;
7. broker restart/leader change and durable receipt behavior.

The inspected repository contains the provider-neutral trait and test capture transport, but no production Kafka, NATS or RabbitMQ transport implementation. CONT-04 is therefore not complete as a production integration.

## Indeterminate policy

Indeterminate events are not normal-delivery claimable. An authorized reconciler must obtain evidence from the broker (or a receiver-side idempotency ledger) and resolve the event under a separate reconciliation fence. Never convert all expired leases to retry, and never blindly republish an event simply because the previous worker disappeared.

## Exit criteria

- provider transport tests validate every certainty state;
- live lost-ack-after-acceptance test shows no duplicate business effect;
- lease heartbeat and timeout tests pass under database outage and process termination;
- reconciliation is auditable and requires an authorized decision/evidence source.
