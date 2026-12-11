//! # kelson-foundation
//! The trusted computing base. Dependency rule (11-FOUNDATION-MASTER-SPEC §9):
//! core depends on core + a pinned minimal external set only. Nothing above.
//!
//! Contents: typed ids · AppError protocol · security planes · execution profiles ·
//! revision domains · DeltaStone · money · clock · locale/deadline · secrets.

pub mod clock;
pub mod datetime;
pub mod delta;
pub mod error;
pub mod failure;
pub mod futures;
pub mod head;
pub mod id;
pub mod idempotency;
pub mod inflect;
pub mod locale;
pub mod money;
pub mod numbers;
pub mod plane;
pub mod profile;
pub mod revision;
pub mod secret;
pub mod strings;
pub mod telemetry;
pub mod translate;
pub mod tz;
pub mod viewcontext;

pub use clock::{Clock, FixedClock, SystemClock};
pub use datetime::{
    check_date_format_spec, format_date_with, in_tz, local_wall, now_in, parse_date_with,
    DateParts, DATE_FORMAT_TOKENS,
};
pub use delta::{DeltaKind, DeltaStone, StreamRef};
pub use error::{codes, AppError, ErrorCategory, Retryability, Severity};
pub use failure::{Boundary, Template};
pub use futures::BoxFuture;
pub use head::{HeadBuilder, HeadStore};
pub use id::{
    ulid, uuid, ActorId, AuditId, CorrelationId, CorrelationId as CausationIdAlias, DeltaId,
    EventId, ExecutionId, IncidentId, LeaseId, MembershipId, OperationId, OutboxId, PrincipalId,
    RequestId, ScopeNodeId, SpanId, StreamId, TenantId, TraceId,
};
pub use idempotency::IdempotencyKey;
pub use inflect::{plural, singular};
pub use locale::{Deadline, Locale, TimeZone};
pub use money::MoneyCents;
pub use numbers::{clamp, format_cents, format_currency, format_percent, format_precision};
pub use plane::SecurityPlane;
pub use profile::{ConcurrencyStrategy, ExecutionProfile, ExecutionProfileKind, RetryPolicy};
pub use revision::{
    AuthorizationRevision, DeltaSequence, FeatureRevision, ModuleRevision, PlatformRevision,
    SchemaRevision, TenantRevision,
};
pub use secret::{ability_list, open_for_key, RateLimitStore, SealedEnvelope, Sealer, Secret};
pub use strings::{
    excerpt, random, to_camel_case, to_kebab_case, to_slug, to_snake_case, to_studly_case,
    to_title_case, words,
};
pub use telemetry::{TelemetryContext, MAX_BAGGAGE_ENTRIES};
pub use translate::{
    plural_bucket, trans_choice, translate, validate_locale, MessageCatalog, Translated,
    CHOICE_BUCKETS,
};
pub use tz::timezone_offset_secs;
pub use viewcontext::{ViewContext, AUTH_KEY, CSRF_KEY, ERRORS_KEY, LANG_KEY, LOCALE_KEY};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_id_parse_rules() {
        assert!(OperationId::parse("appointment.book").is_ok());
        assert!(OperationId::parse("inventory.adjust-stock").is_ok());
        assert!(OperationId::parse("no-dot").is_err());
        assert!(OperationId::parse("Upper.case").is_err());
        assert!(OperationId::parse("a..b").is_err());
        assert_eq!(
            OperationId::parse("appointment.book").unwrap().module(),
            "appointment"
        );
    }

    #[test]
    fn profiles_resolve_deterministically() {
        let fin = ExecutionProfile::resolve(ExecutionProfileKind::Financial);
        assert!(fin.idempotency_required && fin.delta_required && fin.audit_required);
        assert_eq!(fin.concurrency, ConcurrencyStrategy::Serialized);
        let read = ExecutionProfile::resolve(ExecutionProfileKind::Read);
        assert!(read.is_readonly() && !read.transaction_required);
    }

    #[test]
    fn revision_staleness() {
        let r142 = AuthorizationRevision(142);
        let r143 = AuthorizationRevision(143);
        assert!(r142.is_stale(r143));
        assert!(!r143.is_stale(r142));
        assert_eq!(r142.next(), r143);
    }

    #[test]
    fn money_validation() {
        assert!(MoneyCents::new(1000, "INR").is_ok());
        assert!(MoneyCents::new(1000, "inr").is_err());
    }

    #[test]
    fn timezone_parse_rules() {
        assert!(TimeZone::parse("Asia/Kolkata").is_ok());
        assert!(TimeZone::parse("America/Argentina/Buenos_Aires").is_ok());
        assert!(TimeZone::parse("UTC").is_ok());
        assert!(TimeZone::parse("not a zone").is_err());
        assert!(TimeZone::parse("Asia/").is_err());
        assert_eq!(TimeZone::utc().as_str(), "UTC");
        assert_eq!(TimeZone::default(), TimeZone::utc());
    }

    #[test]
    fn shared_identity_types_are_kernel_reexports() {
        let foundation_tenant: TenantId = TenantId::new();
        let kernel_tenant: kernel::identity::TenantId = foundation_tenant;
        assert_eq!(foundation_tenant, kernel_tenant);

        let operation = OperationId::parse("appointment.book").unwrap();
        assert_eq!(operation.module(), "appointment");
        assert_eq!(operation.as_str(), "appointment.book");
    }

    #[test]
    fn legacy_error_conversion_preserves_public_contract_only() {
        let legacy =
            AppError::validation("email format is invalid").with_internal("raw parser dump");
        let kernel_error: kernel::AppError = legacy.into();
        assert_eq!(kernel_error.to_public().message, "email format is invalid");
        assert!(kernel_error.details.is_some());

        let round_trip: AppError = kernel_error.into();
        assert_eq!(round_trip.public_message, "email format is invalid");
        assert!(
            round_trip.internal.is_none(),
            "diagnostic details must not cross the legacy compatibility bridge"
        );
    }

    #[test]
    fn legacy_error_serde_never_emits_or_imports_diagnostics() {
        let legacy = AppError::internal("INTERNAL_CANARY_DB_PASSWORD_9f43")
            .with_meta("credential", "META_CANARY_API_TOKEN_71ac")
            .with_meta("ordinary", "also-not-public");
        let encoded = serde_json::to_string(&legacy).expect("serialize public error");
        assert!(!encoded.contains("INTERNAL_CANARY_DB_PASSWORD_9f43"));
        assert!(!encoded.contains("META_CANARY_API_TOKEN_71ac"));
        assert!(!encoded.contains("\"internal\":"));
        assert!(!encoded.contains("\"meta\":"));
        assert!(!encoded.contains("\"correlation\":"));

        let decoded: AppError = serde_json::from_str(&encoded).expect("decode public error");
        assert_eq!(decoded.code, legacy.code);
        assert_eq!(decoded.category, legacy.category);
        assert_eq!(decoded.public_message, legacy.public_message);
        assert!(decoded.internal.is_none());
        assert!(decoded.meta.is_empty());
        assert!(decoded.correlation.is_none());
    }

    #[test]
    fn legacy_error_deserializer_discards_injected_diagnostic_fields() {
        let wire = serde_json::json!({
            "code": "KSN_INTERNAL",
            "category": "Internal",
            "severity": "High",
            "retryable": "Retryable",
            "public_message": "internal error",
            "internal": "UNTRUSTED_INTERNAL_CANARY_442a",
            "meta": { "token": "UNTRUSTED_META_CANARY_53be" },
            "correlation": "00000000-0000-0000-0000-000000000000"
        });
        let decoded: AppError = serde_json::from_value(wire).expect("decode public error");
        assert!(decoded.internal.is_none());
        assert!(decoded.meta.is_empty());
        assert!(decoded.correlation.is_none());
    }

    #[test]
    fn trace_id_is_typed_and_ordered() {
        let a = TraceId::new();
        let b = TraceId::new();
        assert_ne!(a, b);
        assert_eq!(a.to_string(), a.as_uuid().to_string());
    }
}
