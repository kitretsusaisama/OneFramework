# Error contract v1 — KF-02

## Internal vs public value

`kernel::AppError` is an internal diagnostic value. Its `message` and `details` are not safe to send to an untrusted caller. Serializing it invokes a custom serializer that projects only `kernel::PublicError`.

`PublicError` currently exposes: stable `code`, `category`, `severity`, `retryability`, safe `message`, and optional `correlation_id`. It has no details map, source exception, SQL text, headers, credentials, or arbitrary metadata.

A reviewed, constant user-facing message may be supplied with `with_public_message`. Passing raw error text or user input to this method defeats the redaction guarantee and is prohibited by review policy. The default is a category-level safe message. Deserializing a `PublicError` into `AppError` deliberately discards the wire-provided message; a remote payload cannot mint locally approved wording.

## Transport rules

- HTTP: map status using the internal category/code; serialize `to_public()` only. Review `ErrorBody` and custom renderer metadata separately: in-process metadata is intentionally not governed by the generic legacy Serde projection.
- Worker: pending migration/audit.
- CLI: pending migration/audit; interactive diagnostics may be verbose only behind an explicit local operator boundary.
- Telemetry: pending migration/audit; event attributes must use allowlisted code/category/correlation fields.
- WASM: the older `eghil-core::LegacyAppError` remains a compatibility bridge. Its generic Serde representation now contains only `code`, `category`, `severity`, `retryable` and `public_message`; `internal`, `meta` and `correlation` are omitted on output and discarded on input. This prevents those process-local diagnostics from crossing generic Serde boundaries, but it does not make arbitrary `public_message` values safe or validate the HTTP metadata projection.

## Versioning

Error codes are append-only identifiers. Renaming or reusing a code requires an explicit compatibility decision. Category-to-transport mapping must be exhaustive per boundary and separately test HTTP code overrides (deadline, cancellation, module availability and resource saturation).


## Source code registry

`error-code-registry.csv` is mechanically reconciled to the constants in `crates/kernel/src/error/code.rs`. The current registry confirms the append-only source values and uniqueness; category, retryability and per-transport override assignments are deliberately marked `PENDING_REVIEW`. The existence of a code constant is not evidence that every boundary has a correct mapping.
