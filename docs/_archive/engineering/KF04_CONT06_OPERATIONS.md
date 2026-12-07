# KF04 CONT-06 — Concurrency, performance and operational qualification

**Status:** qualification plan documented; no live performance, chaos or telemetry acceptance claimed.

## Load and contention matrix

Run on pinned PostgreSQL and MySQL versions with independent worker processes and realistic tenant/aggregate distributions. Measure:

- publish throughput and accepted events/second;
- p50/p95/p99 claim and completion latency;
- lock wait and transaction duration;
- queue age by delivery state;
- retry amplification and Indeterminate age;
- dead-letter rate and backlog growth;
- duplicate inbox conflicts and handler executions;
- worker in-flight count, heartbeat error rate and backpressure.

Test low/medium/high cardinality, hot aggregate streams, uneven tenant load, large payload metadata and broker slowdowns. Retain `EXPLAIN (ANALYZE, BUFFERS)` / MySQL `EXPLAIN ANALYZE` for claim, stream predecessor and tenant-scoped inbox lookups.

## Failure injection matrix

| Fault | Required behavior |
|---|---|
| Worker killed before publish | Lease expiry moves record to Indeterminate; reconcile before redelivery |
| Broker accepts, ack lost | Indeterminate; provider/receiver evidence prevents blind duplicate effect |
| Heartbeat DB error | Worker must not acknowledge; record is parked or later recovered as Indeterminate |
| Database failover | Transaction errors surfaced; uncommitted domain/outbox/inbox work rolls back |
| Duplicate broker event | Inbox skips completed event without rerunning handler |
| Payload changed under same event ID | Conflict and quarantine; no handler execution |
| Tenant GUC/scope mismatch | Fail closed |
| Poison payload/schema | Explicit rejection/quarantine; no infinite retry storm |

## Observability contract

The implementation must emit low-cardinality counters/gauges/histograms for pending, leased, published, retrying, indeterminate and dead-letter counts; claim/publish/finalize durations; lease renewal success/failure; stale-fence rejection; idempotency duplicates/conflicts; reconciliation age; inbox duplicate/conflict; and in-flight/backpressure. Avoid labels containing tenant IDs, event IDs, raw payloads or credentials.

Logs may carry event ID only where operational policy permits; payloads, secrets and raw broker tokens must be redacted. Trace links should correlate execution ID, outbox event ID and broker message ID without exposing business payloads.

## SLOs

Do not set arbitrary throughput or latency targets. First collect a production-like baseline, state workload shape, define availability/error budgets and age objectives with service owners, then set numeric thresholds. Alerts must cover queue age, Indeterminate age, dead-letter growth, heartbeat failure, stale fences, broker rejection and consumer conflict spikes.

## Exit criteria

No CONT-06 acceptance until the race/chaos matrix, database plans, benchmark reports, telemetry dashboards, alert routes, runbooks, named owners and SLO approval are retained as evidence.
