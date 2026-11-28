//! Legacy error payload for compatibility with older platform consumers.
//! Error classification enums and shared identifiers are re-exported from `kernel`.
//! The payload remains a migration bridge until WASM/worker consumers move to `PublicError`.

use crate::id::CorrelationId;

pub use kernel::error::{ErrorCategory, Retryability, Severity};

/// Stable machine-oriented codes. Public API â€” never renumber, only append.
pub mod codes {
    pub const VALIDATION: &str = "KSN_VALIDATION";
    pub const UNAUTHENTICATED: &str = "AUTH_UNAUTHENTICATED";
    pub const DENIED: &str = "AUTH_DENIED";
    pub const STALE_REVISION: &str = "AUTH_STALE_REVISION";
    pub const NOT_FOUND: &str = "KSN_NOT_FOUND";
    pub const NOT_ACCEPTABLE: &str = "KSN_NOT_ACCEPTABLE";
    pub const CONFLICT: &str = "KSN_CONFLICT";
    pub const WORKFLOW: &str = "KSN_WORKFLOW";
    pub const MISSING_DELTA: &str = "KSN_MISSING_DELTA";
    pub const READ_MUTATED: &str = "KSN_READ_MUTATED";
    pub const NO_EFFECT: &str = "KSN_NO_EFFECT";
    pub const CAP_LIMIT: &str = "CAP_LIMIT_EXCEEDED";
    pub const ELEVATION: &str = "SEC_ELEVATION";
    pub const PERSISTENCE: &str = "DB_ERROR";
    pub const EXTERNAL: &str = "EXT_ERROR";
    pub const INTERNAL: &str = "KSN_INTERNAL";
    pub const NOT_IMPLEMENTED: &str = "KSN_NOT_IMPLEMENTED";
    pub const IDEMPOTENCY_CONFLICT: &str = "KSN_IDEMPOTENCY_CONFLICT";
    pub const IDEMPOTENCY_IN_PROGRESS: &str = "KSN_IDEMPOTENCY_IN_PROGRESS";
    /// HTTP conditional request failed because the current resource revision no longer matches If-Match.
    pub const PRECONDITION_FAILED: &str = "KSN_PRECONDITION_FAILED";
    /// A route requires If-Match but the request did not supply it.
    pub const PRECONDITION_REQUIRED: &str = "KSN_PRECONDITION_REQUIRED";
    /// Malformed or repeated conditional-request header at the HTTP boundary.
    pub const BAD_REQUEST: &str = "KSN_BAD_REQUEST";
    pub const DEADLINE: &str = "KSN_DEADLINE";
    pub const BOOT: &str = "KSN_BOOT";
    pub const MAINTENANCE: &str = "KSN_MAINTENANCE";
    /// Wave 3 Phase 5 strict mode: `prevent_lazy_loading` tripped on
    /// `load_relation`/`load_missing` (the `with()` eager path stays legal).
    pub const LAZY_LOAD_PREVENTED: &str = "LAZY_LOAD_PREVENTED";
    /// Wave 3 Phase 6 optimistic locking: a `version_column` compare-and-swap
    /// matched zero rows â€” another writer modified the record between the
    /// read and the write. Conflict category (HTTP 409 via
    /// `status_for_error`).
    pub const STALE_RECORD: &str = "STALE_RECORD";
    /// Wave 4 Phase 7 password-confirm: a `confirmed`-chained route was hit
    /// without a fresh `POST /auth/confirm` stamp, or the stamp is older
    /// than `auth.confirm_timeout_secs`. Authorization category (HTTP 403
    /// via `status_for_error`).
    pub const CONFIRMATION_REQUIRED: &str = "CONFIRMATION_REQUIRED";
    /// Wave 9 B-30 (docs/19): a WASM plugin burned its per-call instruction
    /// budget (fuel metering). ResourceExhausted/Retryable; the runtime pins
    /// it to HTTP 503 at boot (`ErrorRenderRegistry::set_status`) because it
    /// behaves like a timeout, not a client-side rate limit.
    pub const WASM_FUEL: &str = "KSN_WASM_FUEL";
    /// Wave M2: a WASM plugin's declared `budget.max_concurrency` is
    /// already saturated â€” every in-flight slot is occupied, so this call
    /// is refused BEFORE a guest is instantiated rather than queueing
    /// behind the others. ResourceExhausted/Retryable; the runtime pins it
    /// to HTTP 503 at boot alongside `WASM_FUEL`, for the same reason: it
    /// behaves like a timeout, not like a client-side rate limit. The
    /// append-only rule applies â€” this code is never reused for anything
    /// else.
    pub const WASM_SATURATED: &str = "KSN_WASM_SATURATED";
    /// Wave M2: a WASM plugin's declared `budget.execution_timeout_ms`
    /// expired â€” the guest was still executing when its wall-clock slice ran
    /// out, and wasmtime interrupted it at a loop back-edge. Distinct from
    /// [`DEADLINE`], which is an *execution context's* deadline (the engine's
    /// `ctx.deadline`, a worker job's) and renders from its site's category:
    /// this one is a sandbox budget like [`WASM_FUEL`], so it is pinned to
    /// HTTP 503 at boot beside it rather than sharing a code that two other
    /// subsystems already serve at 500 and 409. ResourceExhausted/Retryable.
    /// Append-only: never reused for anything else.
    pub const WASM_DEADLINE: &str = "KSN_WASM_DEADLINE";

    /// Wave 20 (ADR 0033): a WASM plugin asked its store for more linear
    /// memory than its `[budget] max_memory_mb` allows. The limiter refuses
    /// the growth exactly as the WebAssembly specification describes (the
    /// guest's `memory.grow` answers `-1`), and the runtime records the
    /// attempt and answers every dispatch that made one with this code. It is
    /// the SPACE leg of the sandbox family — ResourceExhausted/Retryable,
    /// pinned to HTTP 503 at boot beside `WASM_FUEL`/`WASM_DEADLINE`, because
    /// a plugin out of room behaves like a timeout, not a client rate limit.
    /// Append-only: never reused for anything else.
    pub const WASM_MEMORY: &str = "KSN_WASM_MEMORY";

    /// Wave M2: a WASM plugin refused a call because its generation is
    /// draining or drained (the `prepare -> commit -> drain` lifecycle).
    /// This is a *service availability* signal, not a sandbox budget — but
    /// it shares the same operational posture as `WASM_FUEL`/`WASM_DEADLINE`:
    /// the plugin exists but cannot serve right now. Pinned to HTTP 503 at
    /// boot alongside them. ResourceExhausted/Retryable.
    /// Append-only: never reused for anything else.
    pub const WASM_LIFECYCLE: &str = "KSN_WASM_LIFECYCLE";

    /// A manifest module's tracked provider is not in a serving state: the
    /// lifecycle holds it `Disabled` (an operator action through the module
    /// control surface, or a boot refusal) or it has not reached `Ready`
    /// yet. Graph dispatch refuses the module's own routes with this code
    /// before doing any work — the same *service availability* posture the
    /// WASM lifecycle codes take: the module exists but cannot serve right
    /// now. `Degraded` keeps serving, so this code is never emitted for a
    /// degraded module. ResourceExhausted/Retryable; the graph router pins
    /// it to HTTP 503 when it registers routes (the category default would
    /// be 429, attributing our own module's offline state to the caller —
    /// the same reasoning that pins the WASM availability codes at boot).
    /// Append-only: never reused for anything else.
    pub const MODULE_NOT_SERVING: &str = "KSN_MODULE_NOT_SERVING";

    /// MNC-022: a routing-channel notification (mail, SMS, push) was refused
    /// because the recipient holds no live consent grant for that
    /// notification type on that channel. Authorization/Medium/NotRetryable
    /// — the caller may go ask the recipient for consent, but retrying the
    /// same call unchanged will be refused again. The refusal's meta names
    /// the missing subject and kind (never the delivery address).
    /// Append-only: never reused for anything else.
    pub const CONSENT_REFUSED: &str = "KSN_CONSENT_REFUSED";
}

/// Compatibility error payload used by older platform consumers.
///
/// The five public contract fields may cross a Serde boundary. `internal`,
/// `meta` and `correlation` are process-local only: custom serialization omits
/// them, and deserialization discards any attacker-supplied values for them.
/// Callers that need diagnostics must use an explicitly privileged logging
/// path with a separate redaction policy.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct LegacyAppError {
    pub code: String,
    pub category: ErrorCategory,
    pub severity: Severity,
    pub retryable: Retryability,
    pub public_message: String,
    /// Process-local diagnostics. Never serialized or accepted from a wire.
    #[serde(default, skip_deserializing)]
    pub internal: Option<String>,
    /// Process-local structured context. Never serialized or accepted from a wire.
    #[serde(default, skip_deserializing)]
    pub meta: serde_json::Map<String, serde_json::Value>,
    /// Host-side tracing metadata; never imported from a wire or emitted by generic Serde.
    #[serde(default, skip_deserializing)]
    pub correlation: Option<CorrelationId>,
}

/// Generic Serde output is a public wire projection, not a diagnostic dump.
/// Internal details, arbitrary metadata and host correlation are intentionally
/// excluded. Callers that need diagnostics must use an explicitly privileged,
/// redacted logging path rather than serializing this compatibility type.
impl serde::Serialize for LegacyAppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("LegacyAppError", 5)?;
        state.serialize_field("code", &self.code)?;
        state.serialize_field("category", &self.category)?;
        state.serialize_field("severity", &self.severity)?;
        state.serialize_field("retryable", &self.retryable)?;
        state.serialize_field("public_message", &self.public_message)?;
        state.end()
    }
}

impl LegacyAppError {
    pub fn new(
        code: impl Into<String>,
        category: ErrorCategory,
        severity: Severity,
        retryable: Retryability,
        public_message: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            category,
            severity,
            retryable,
            public_message: public_message.into(),
            internal: None,
            meta: Default::default(),
            correlation: None,
        }
    }

    pub fn validation(public_message: impl Into<String>) -> Self {
        Self::new(
            codes::VALIDATION,
            ErrorCategory::Validation,
            Severity::Low,
            Retryability::NotRetryable,
            public_message,
        )
    }

    pub fn unauthenticated() -> Self {
        Self::new(
            codes::UNAUTHENTICATED,
            ErrorCategory::Authentication,
            Severity::Medium,
            Retryability::NotRetryable,
            "authentication required",
        )
    }

    pub fn denied(reason: impl Into<String>) -> Self {
        Self::new(
            codes::DENIED,
            ErrorCategory::Authorization,
            Severity::Medium,
            Retryability::NotRetryable,
            reason,
        )
    }

    pub fn not_found(resource: impl std::fmt::Display) -> Self {
        Self::new(
            codes::NOT_FOUND,
            ErrorCategory::NotFound,
            Severity::Low,
            Retryability::NotRetryable,
            format!("{resource} not found"),
        )
    }

    /// Content negotiation refused the request's media-type parameters
    /// (JSON:API `Accept` parameters, ADR 0007). Validation category keeps
    /// this a non-reportable client mistake; the error-render registry pins
    /// the wire status to HTTP 406 at every boot (the category default is
    /// 422).
    pub fn not_acceptable() -> Self {
        Self::new(
            codes::NOT_ACCEPTABLE,
            ErrorCategory::Validation,
            Severity::Low,
            Retryability::NotRetryable,
            "unsupported media type parameters",
        )
    }

    pub fn conflict(public_message: impl Into<String>) -> Self {
        Self::new(
            codes::CONFLICT,
            ErrorCategory::Conflict,
            Severity::Low,
            Retryability::NotRetryable,
            public_message,
        )
    }

    /// Wave 3 Phase 6 optimistic locking: the `version_column` compare-and-swap
    /// matched zero rows (a concurrent writer won). Conflict category, so the
    /// shared `status_for_error` mapping renders it as HTTP 409 without a
    /// per-code error-registry entry.
    pub fn stale_record(public_message: impl Into<String>) -> Self {
        Self::new(
            codes::STALE_RECORD,
            ErrorCategory::Conflict,
            Severity::Low,
            Retryability::NotRetryable,
            public_message,
        )
    }

    pub fn workflow(public_message: impl Into<String>) -> Self {
        Self::new(
            codes::WORKFLOW,
            ErrorCategory::Workflow,
            Severity::Low,
            Retryability::NotRetryable,
            public_message,
        )
    }

    pub fn persistence(internal: impl Into<String>) -> Self {
        Self::new(
            codes::PERSISTENCE,
            ErrorCategory::Persistence,
            Severity::High,
            Retryability::Retryable,
            "a database error occurred",
        )
        .with_internal(internal)
    }

    pub fn external(service: &'static str, internal: impl Into<String>) -> Self {
        Self::new(
            codes::EXTERNAL,
            ErrorCategory::External,
            Severity::Medium,
            Retryability::Retryable,
            format!("external service {service} failed"),
        )
        .with_internal(internal)
    }

    pub fn internal(internal: impl Into<String>) -> Self {
        Self::new(
            codes::INTERNAL,
            ErrorCategory::Internal,
            Severity::High,
            Retryability::Retryable,
            "internal error",
        )
        .with_internal(internal)
    }

    /// A deadline elapsed — the request (or job) exceeded the server's
    /// configured budget. ResourceExhausted/Retryable, matching the
    /// `WASM_DEADLINE` posture: it behaves like a timeout, not a client-side
    /// rate limit, and the edge pins it to HTTP 504 (gateway timeout). The
    /// transport sets the status; this error carries the machine-readable
    /// `KSN_DEADLINE` code and a redacted public message.
    pub fn timeout() -> Self {
        Self::new(
            codes::DEADLINE,
            ErrorCategory::ResourceExhausted,
            Severity::Medium,
            Retryability::Retryable,
            "the request exceeded the server deadline",
        )
    }

    pub fn not_implemented(what: impl Into<String>) -> Self {
        Self::new(
            codes::NOT_IMPLEMENTED,
            ErrorCategory::Internal,
            Severity::Low,
            Retryability::NotRetryable,
            format!("{} not implemented yet", what.into()),
        )
    }

    pub fn cap_limit(public_message: impl Into<String>) -> Self {
        Self::new(
            codes::CAP_LIMIT,
            ErrorCategory::ResourceExhausted,
            Severity::Medium,
            Retryability::NotRetryable,
            public_message,
        )
    }

    pub fn with_internal(mut self, internal: impl Into<String>) -> Self {
        self.internal = Some(internal.into());
        self
    }

    pub fn with_meta(mut self, key: impl Into<String>, value: impl serde::Serialize) -> Self {
        if let Ok(v) = serde_json::to_value(value) {
            self.meta.insert(key.into(), v);
        }
        self
    }

    pub fn with_correlation(mut self, correlation: CorrelationId) -> Self {
        self.correlation = Some(correlation);
        self
    }
}

impl std::fmt::Display for LegacyAppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.public_message)
    }
}

impl std::error::Error for LegacyAppError {}

/// Temporary source-compatibility alias. Callers should migrate to `kernel::AppError`;
/// this legacy wire/storage shape remains distinct until the API migration is complete.
pub type AppError = LegacyAppError;

impl From<kernel::AppError> for LegacyAppError {
    fn from(error: kernel::AppError) -> Self {
        let public = error.to_public();
        Self {
            code: public.code,
            category: public.category,
            severity: public.severity,
            retryable: public.retryability,
            public_message: public.message,
            // Never copy kernel diagnostics into the legacy payload. The
            // compatibility struct retains these process-local fields, but its
            // custom Serde projection omits them from generic wire output.
            internal: None,
            meta: Default::default(),
            correlation: public.correlation_id,
        }
    }
}

impl From<LegacyAppError> for kernel::AppError {
    fn from(error: LegacyAppError) -> Self {
        let mut converted = kernel::AppError::new(
            error.code,
            error.public_message.clone(),
            error.category,
        )
        .with_public_message(error.public_message);
        converted.severity = error.severity;
        converted.retryability = error.retryable;
        converted.correlation_id = error.correlation;
        if let Some(internal) = error.internal {
            converted.details = Some(serde_json::json!({ "legacy_internal": internal }));
        }
        converted
    }
}
