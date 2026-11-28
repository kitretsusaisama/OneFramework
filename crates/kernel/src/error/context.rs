//! Unified error context and canonical AppError struct.

use super::classification::{ErrorCategory, Retryability, Severity};
use super::code;
use crate::identity::CorrelationId;
use serde::{Deserialize, Serialize};

/// Stable, deliberately non-diagnostic error shape intended for untrusted boundaries.
/// It never contains the internal message or details bag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicError {
    pub code: String,
    pub category: ErrorCategory,
    pub severity: Severity,
    pub retryability: Retryability,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correlation_id: Option<CorrelationId>,
}

/// Canonical internal error across the kernel.
///
/// `message` and `details` are diagnostic-only. Serializing this type emits
/// only [`PublicError`], so adding a logging field cannot accidentally widen
/// the network contract. Trusted, reviewed user-facing wording must be set
/// explicitly with [`AppError::with_public_message`].
#[derive(Debug, Clone, thiserror::Error)]
#[error("{code}: {message}")]
pub struct AppError {
    pub code: String,
    pub message: String,
    pub category: ErrorCategory,
    pub severity: Severity,
    pub retryability: Retryability,
    pub correlation_id: Option<CorrelationId>,
    pub details: Option<serde_json::Value>,
    public_message: Option<String>,
}

impl AppError {
    pub fn new(
        code: impl Into<String>,
        message: impl Into<String>,
        category: ErrorCategory,
    ) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            category,
            severity: Severity::Medium,
            retryability: Retryability::NotRetryable,
            correlation_id: None,
            details: None,
            public_message: None,
        }
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(code::VALIDATION, message, ErrorCategory::Validation)
    }

    pub fn not_found(resource: impl Into<String>) -> Self {
        Self::new(
            code::NOT_FOUND,
            format!("Resource not found: {}", resource.into()),
            ErrorCategory::NotFound,
        )
    }

    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(
            code::UNAUTHENTICATED,
            message,
            ErrorCategory::Authentication,
        )
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(code::DENIED, message, ErrorCategory::Authorization)
    }

    pub fn denied(reason: impl Into<String>) -> Self {
        Self::forbidden(reason)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(code::CONFLICT, message, ErrorCategory::Conflict)
    }

    pub fn stale_record(message: impl Into<String>) -> Self {
        let mut err = Self::new(code::STALE_REVISION, message, ErrorCategory::Conflict);
        err.severity = Severity::Low;
        err
    }

    pub fn workflow(message: impl Into<String>) -> Self {
        Self::new(code::WORKFLOW, message, ErrorCategory::Workflow)
    }

    pub fn persistence(message: impl Into<String>) -> Self {
        let mut err = Self::new(
            code::PERSISTENCE_FAILURE,
            message,
            ErrorCategory::Persistence,
        );
        err.severity = Severity::High;
        err.retryability = Retryability::Retryable;
        err
    }

    pub fn external(service: &str, message: impl Into<String>) -> Self {
        let mut err = Self::new(
            code::EXTERNAL_SERVICE,
            format!("External service '{service}' error: {}", message.into()),
            ErrorCategory::External,
        );
        err.severity = Severity::Medium;
        err.retryability = Retryability::Retryable;
        err
    }

    pub fn internal(message: impl Into<String>) -> Self {
        let mut err = Self::new(code::INTERNAL, message, ErrorCategory::Internal);
        err.severity = Severity::Critical;
        err
    }

    pub fn timeout() -> Self {
        let mut err = Self::new(
            code::DEADLINE_EXCEEDED,
            "The request exceeded the server deadline",
            ErrorCategory::ResourceExhausted,
        );
        err.severity = Severity::Medium;
        err.retryability = Retryability::Retryable;
        err
    }

    pub fn not_implemented(what: impl Into<String>) -> Self {
        Self::new(
            code::NOT_IMPLEMENTED,
            format!("{} not implemented", what.into()),
            ErrorCategory::Internal,
        )
    }

    pub fn cap_limit(message: impl Into<String>) -> Self {
        let mut err = Self::new(
            code::CAP_LIMIT_EXCEEDED,
            message,
            ErrorCategory::ResourceExhausted,
        );
        err.severity = Severity::Medium;
        err
    }

    pub fn with_correlation(mut self, cid: CorrelationId) -> Self {
        self.correlation_id = Some(cid);
        self
    }

    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }

    /// Sets deliberately approved client wording. Do not pass exception text,
    /// SQL diagnostics, tokens, identifiers or data copied from untrusted input.
    pub fn with_public_message(mut self, message: impl Into<String>) -> Self {
        self.public_message = Some(message.into());
        self
    }

    /// Projects this error to the version-stable, non-diagnostic public contract.
    pub fn to_public(&self) -> PublicError {
        PublicError {
            code: self.code.clone(),
            category: self.category,
            severity: self.severity,
            retryability: self.retryability,
            message: self
                .public_message
                .clone()
                .unwrap_or_else(|| safe_message(self.category).to_string()),
            correlation_id: self.correlation_id,
        }
    }

    /// Returns a sanitized internal error instance with diagnostic fields removed.
    pub fn sanitized(&self) -> Self {
        let public = self.to_public();
        Self {
            code: public.code,
            message: public.message.clone(),
            category: public.category,
            severity: public.severity,
            retryability: public.retryability,
            correlation_id: public.correlation_id,
            details: None,
            public_message: Some(public.message),
        }
    }
}

fn safe_message(category: ErrorCategory) -> &'static str {
    match category {
        ErrorCategory::Validation => "The request is invalid.",
        ErrorCategory::Authentication => "Authentication is required.",
        ErrorCategory::Authorization => "The operation is not permitted.",
        ErrorCategory::NotFound => "The requested resource was not found.",
        ErrorCategory::Conflict => "The request conflicts with the current state.",
        ErrorCategory::Domain => "The operation could not be completed.",
        ErrorCategory::Workflow => "The workflow could not be completed.",
        ErrorCategory::Persistence => "A database error occurred.",
        ErrorCategory::External => "An external dependency failed.",
        ErrorCategory::ResourceExhausted => "The request exceeded an available resource limit.",
        ErrorCategory::Internal => "An internal error occurred.",
    }
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.to_public().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for AppError {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let public = PublicError::deserialize(deserializer)?;
        // A wire-provided message is data from an untrusted boundary, not
        // evidence that the wording was approved by this process. Preserve the
        // stable machine fields but deliberately discard that wording.
        let safe = safe_message(public.category).to_string();
        Ok(Self {
            code: public.code,
            message: safe,
            category: public.category,
            severity: public.severity,
            retryability: public.retryability,
            correlation_id: public.correlation_id,
            details: None,
            public_message: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialization_never_emits_diagnostic_message_or_details() {
        let canary = "KF02-SECRET-CANARY-DO-NOT-LEAK";
        let error = AppError::validation(format!("invalid field {canary}"))
            .with_details(serde_json::json!({ "sql": canary, "nested": { "token": canary } }));
        let encoded = serde_json::to_string(&error).expect("public error serializes");
        assert!(!encoded.contains(canary));
        assert!(encoded.contains("The request is invalid."));
        assert!(!encoded.contains("details"));
    }

    #[test]
    fn explicitly_approved_public_wording_is_preserved() {
        let error = AppError::validation("internal validation trace")
            .with_public_message("The email address is invalid.");
        let public = error.to_public();
        assert_eq!(public.message, "The email address is invalid.");
        assert_ne!(public.message, error.message);
    }

    #[test]
    fn public_round_trip_cannot_restore_internal_diagnostics() {
        let original = AppError::internal("password=top-secret")
            .with_details(serde_json::json!({ "credential": "top-secret" }));
        let encoded = serde_json::to_vec(&original).unwrap();
        let restored: AppError = serde_json::from_slice(&encoded).unwrap();
        assert!(restored.details.is_none());
        assert_eq!(restored.message, "An internal error occurred.");
        assert_eq!(restored.to_public().message, "An internal error occurred.");
    }

    #[test]
    fn deserialization_does_not_approve_untrusted_wire_message() {
        let wire = serde_json::json!({
            "code": "ERR_INTERNAL",
            "category": "Internal",
            "severity": "Critical",
            "retryability": "NotRetryable",
            "message": "untrusted caller-controlled wording"
        });
        let restored: AppError = serde_json::from_value(wire).unwrap();
        assert_eq!(restored.message, "An internal error occurred.");
        assert_eq!(restored.to_public().message, "An internal error occurred.");
    }
}
