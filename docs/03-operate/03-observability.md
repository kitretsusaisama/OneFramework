# Observability

The platform emits three signals, and they answer different questions.

| Signal | Answers | Crates |
|---|---|---|
| **Traces** | Where did this request spend its time? | `keel-tracing` |
| **Metrics** | Is the system healthy over time? | `keel-metrics` |
| **Audit** | Who did what, and can I prove it? | `keel-audit`, `keel-integrity` |

The telemetry runtime that ties them together is the **Sentinel** crate family
(`keel-telemetry`, `keel-pipeline`, `keel-buffer`, `keel-export`,
`keel-logging`).

## Traces

Spans follow the W3C `traceparent` convention, so a request is traceable across
the edge, the engine, the handler and the database.

```
Request → Identity → Tenant → Authorization → Handler
        → Transaction → Outbox → Event → Consumer
```

That is the platform's promised chain ([chapter 1](../01-learn/01-the-kelson-model.md)).
Sampling is adaptive.

## Metrics

Exposed in Prometheus text format. Cardinality is protected — a metric will not
silently explode because someone put a tenant id in a label.

Watch these first:

| Metric area | Alert when |
|---|---|
| Auth denials | Spiking above baseline |
| `DB_ERROR` / `KSN_INTERNAL` | Any sustained rate |
| Outbox lag | Growing without bound |
| Generation pin | Changes unexpectedly |
| Rate-limit / budget | Consistently saturated |

## Audit

Audit is **declared per operation**, not global: the plan says
`audit.required`. An operation that requires it emits a record even when it
fails, because a failed attempt to mutate is itself auditable.

Audit records are hash-chained (`keel-integrity`), so tampering is detectable:
the chain can be verified, and verification produces a report rather than a
boolean.

## Logging

- Structured, not free text.
- Redaction is applied on the way out (`keel-configuration/src/redaction.rs`),
  so a secret cannot appear in a log line.
- Log level is per-environment; Prod does not emit debug by default.

## Exporting

`keel-export` supports console, file, OTLP/HTTP-JSON, HTTP and syslog, with
circuit breakers and retry budgets. A telemetry sink being down does not take
the application down — the buffer's durability class decides what is retained
(`keel-buffer`).

## The operational dashboard

The demo host serves an ops dashboard (`/healthz`, `/readyz`, `/meta/*`,
`/metrics`). It is capability-gated: the ops surface requires a revocable
`platform.ops.read` grant, because queue depths, schedule state and traces are
operator data — identity alone is not enough.

## What to instrument in your own code

- The operation id (it is already a span attribute).
- The tenant, as a **label on a bounded-cardinality metric**, never on a raw
  counter.
- Business outcomes (booked, cancelled), not just HTTP status.

Do **not** add an ad-hoc log that duplicates what the engine already emits. The
engine already records the plan, the authorization decision, the transaction
and the delta — a handler adding its own copies produces noise that disagrees
with the system of record.
