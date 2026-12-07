# Error codes

Errors are a protocol, not a string. Every failure carries a **stable machine
code**, a category, a severity and a retryability — and the code is what
callers and monitors branch on.

Source: [`platform/keel-core/src/error.rs`](../../platform/keel-core/src/error.rs)
(the code constants), `kernel::error` (the category enums).

## The shape

```rust
pub struct AppError {
    pub code: &'static str,        // stable, machine-oriented
    pub category: ErrorCategory,
    pub severity: Severity,
    pub retryable: Retryability,
    pub public_message: String,    // safe to show a caller
    pub internal: Option<String>,  // never shown
    // correlation id, meta
}
```

Two fields are load-bearing:

- **`code`** is public API: never renumber, only append.
- **`public_message`** is safe to return; `internal` is for logs only.

## Codes

The constants live in `keel_core::error::codes`. A representative set:

| Constant | Wire code | Category | Typical HTTP |
|---|---|---|---|
| `VALIDATION` | `KSN_VALIDATION` | Validation | 400 |
| `BAD_REQUEST` | `KSN_BAD_REQUEST` | Validation | 400 |
| `UNAUTHENTICATED` | `AUTH_UNAUTHENTICATED` | Authentication | 401 |
| `DENIED` | `AUTH_DENIED` | Authorization | 403 |
| `STALE_REVISION` | `AUTH_STALE_REVISION` | Authorization | 403/409 |
| `NOT_FOUND` | `KSN_NOT_FOUND` | NotFound | 404 |
| `CONFLICT` | `KSN_CONFLICT` | Conflict | 409 |
| `PRECONDITION_FAILED` | `KSN_PRECONDITION_FAILED` | Conflict | 412 |
| `PRECONDITION_REQUIRED` | `KSN_PRECONDITION_REQUIRED` | Validation | 428 |
| `STALE_RECORD` | `STALE_RECORD` | Conflict | 409 |
| `CAP_LIMIT` | `CAP_LIMIT_EXCEEDED` | ResourceExhausted | 429 |
| `ELEVATION` | `SEC_ELEVATION` | Authorization | 403 |
| `PERSISTENCE` | `DB_ERROR` | Persistence | 500 |
| `EXTERNAL` | `EXT_ERROR` | ExternalService | 502 |
| `INTERNAL` | `KSN_INTERNAL` | Internal | 500 |
| `DEADLINE` | `KSN_DEADLINE` | Deadline | 504 |
| `MAINTENANCE` | `KSN_MAINTENANCE` | Maintenance | 503 |
| `WASM_FUEL` | `KSN_WASM_FUEL` | ResourceExhausted | 503 |

The authoritative CSV is preserved in
[`_archive/architecture/foundation/v1/error-code-registry.csv`](../_archive/architecture/foundation/v1/error-code-registry.csv),
and the `CODE`-level list is the `codes` module above. If the two disagree, the
`codes` module wins — the CSV is a historical register.

## Constructing errors

Use the named constructors; do not build a struct literal, or you will forget
the category:

```rust
AppError::validation("title is required")   // 400
AppError::denied("module appointments is not enabled for this tenant")  // 403
AppError::not_found(format!("operation {id}"))
AppError::conflict("stale base version")
AppError::persistence("backend unavailable")
AppError::internal("invariant broken")
```

Each sets the code, category, severity and retryability consistently.

## The semantics that matter

| Category | Retryable? | Meaning |
|---|---|---|
| Validation | no | The caller's input is wrong |
| Authentication | no | No valid identity |
| Authorization | no | Identity is fine; authority is not |
| Conflict | maybe | State moved; re-read and retry |
| ResourceExhausted | yes | Back off and retry |
| Persistence / Internal | usually | The platform failed, not the caller |
| Deadline | yes | The operation ran out of time |

A `denied` is **never** retryable; a `cap_limit` is. Getting this wrong in a
client produces either a retry storm or a dropped request.

## Idempotency-specific codes

| Code | Meaning |
|---|---|
| `KSN_IDEMPOTENCY_CONFLICT` | The same key was used with a different payload |
| `KSN_IDEMPOTENCY_IN_PROGRESS` | A duplicate arrived while the first is still running |

Both are distinct from a replay: a replay returns the stored receipt, not an
error.

## Error → response

At the HTTP edge the category maps to a status and the body carries the code.
The mapping is centralised so a new route cannot invent its own. A handler
returns an `AppError`; it never writes a status code.
