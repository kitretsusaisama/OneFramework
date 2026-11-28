//! Verification test suite for KELSON Kernel primitives and invariants.
//! Governed by AGENTS.md and Phase 1 Master Plan.

use kernel::cancellation::CancellationToken;
use kernel::clock::{Clock, SystemClock};
use kernel::digest::{CanonicalSerialize, ContentDigest};
use kernel::error::{AppError, ErrorCategory, Retryability, Severity};
use kernel::identity::{ActorId, CorrelationId, ExecutionId, GenerationId, PrincipalId, TenantId};
use kernel::lifecycle::{validate_transition, LifecycleState, Phase};
use kernel::limits::{ResourceBudget, ResourceKind};
use kernel::version::{AuthorizationRevision, ConfigRevision, FeatureRevision};

#[test]
fn test_tenant_id_parsing_and_invariants() {
    // Valid v7 generation and parsing
    let tid = TenantId::new();
    let str_repr = tid.to_string();
    let parsed = TenantId::parse(&str_repr).expect("valid UUID parses cleanly");
    assert_eq!(tid, parsed);
    assert_eq!(tid.as_bytes(), parsed.as_bytes());

    // System tenant is nil
    let sys = TenantId::system();
    assert!(sys.is_system());
    assert_eq!(*sys.as_bytes(), [0u8; 16]);

    // Invalid UUID is rejected with validation error
    let err = TenantId::parse("invalid-uuid-string").unwrap_err();
    assert_eq!(err.category, ErrorCategory::Validation);
    assert!(err.message.contains("Invalid tenant identifier"));
}

#[test]
fn test_principal_and_actor_identity() {
    let pid = PrincipalId::new();
    let parsed = PrincipalId::parse(&pid.to_string()).expect("parses");
    assert_eq!(pid, parsed);

    let anon = PrincipalId::anonymous();
    assert!(anon.is_anonymous());

    let sys = PrincipalId::system();
    assert!(!sys.is_anonymous());

    let act = ActorId::new();
    assert_eq!(act, ActorId::parse(&act.to_string()).unwrap());

    let exec = ExecutionId::new();
    assert_eq!(exec, ExecutionId::parse(&exec.to_string()).unwrap());

    let corr = CorrelationId::new();
    assert_eq!(corr, CorrelationId::parse(&corr.to_string()).unwrap());
}

#[test]
fn test_generation_id_derivation() {
    let rev = 42u64;
    let gen_from_rev = GenerationId::from_revision(rev);
    assert_eq!(gen_from_rev, GenerationId::from_revision(rev));

    let digest = ContentDigest::of_bytes(b"generation-content-manifest-payload");
    let gen_from_digest = GenerationId::from_digest(&digest);
    assert_eq!(gen_from_digest, GenerationId::from_digest(&digest));
    assert_ne!(gen_from_rev, gen_from_digest);
}

#[test]
fn test_canonical_serialize_and_digest_determinism() {
    let data1 = "kelson-deterministic-payload".to_string();
    let data2 = "kelson-deterministic-payload".to_string();

    let digest1 = data1.canonical_digest().expect("digest computed");
    let digest2 = data2.canonical_digest().expect("digest computed");

    assert_eq!(digest1, digest2);
    assert_eq!(digest1.to_hex(), digest2.to_hex());
    assert_eq!(digest1.as_bytes(), digest2.as_bytes());

    let slice1: &[u8] = b"byte-slice-test";
    let slice2: &[u8] = b"byte-slice-test";
    assert_eq!(
        slice1.canonical_digest().unwrap(),
        slice2.canonical_digest().unwrap()
    );
}

#[test]
fn test_error_classification_and_sanitization() {
    let internal_err = AppError::internal("SQL execution failed: deadlock on lock_table_123")
        .with_details(serde_json::json!({"query": "SELECT * FROM secrets"}));

    assert_eq!(internal_err.category, ErrorCategory::Internal);
    assert_eq!(internal_err.severity, Severity::Critical);
    assert!(internal_err.details.is_some());

    // Sanitization strips sensitive query details and messages
    let sanitized = internal_err.sanitized();
    assert_eq!(sanitized.category, ErrorCategory::Internal);
    assert_eq!(sanitized.message, "An internal error occurred.");
    assert!(sanitized.details.is_none());

    let persistence_err = AppError::persistence("connection dropped by peer");
    assert_eq!(persistence_err.retryability, Retryability::Retryable);
    let sanitized_db = persistence_err.sanitized();
    assert_eq!(sanitized_db.message, "A database error occurred.");
}

#[test]
fn test_lifecycle_state_transitions() {
    // Valid lifecycle forward progression
    assert!(validate_transition(LifecycleState::Discovered, LifecycleState::Validated).is_ok());
    assert!(validate_transition(LifecycleState::Validated, LifecycleState::Registered).is_ok());
    assert!(validate_transition(LifecycleState::Registered, LifecycleState::Initialized).is_ok());
    assert!(validate_transition(LifecycleState::Initialized, LifecycleState::Active).is_ok());
    assert!(validate_transition(LifecycleState::Active, LifecycleState::Draining).is_ok());
    assert!(validate_transition(LifecycleState::Draining, LifecycleState::Stopped).is_ok());

    // Terminal state transitions forbidden
    let stopped_err =
        validate_transition(LifecycleState::Stopped, LifecycleState::Active).unwrap_err();
    assert_eq!(stopped_err.category, ErrorCategory::Conflict);

    let failed_err =
        validate_transition(LifecycleState::Failed, LifecycleState::Initialized).unwrap_err();
    assert_eq!(failed_err.category, ErrorCategory::Conflict);

    // Illegal backward transition forbidden
    let back_err =
        validate_transition(LifecycleState::Active, LifecycleState::Initialized).unwrap_err();
    assert_eq!(back_err.category, ErrorCategory::Conflict);

    // Serving / Terminal checks
    assert!(LifecycleState::Active.is_serving());
    assert!(LifecycleState::Draining.is_serving());
    assert!(!LifecycleState::Registered.is_serving());
    assert!(LifecycleState::Stopped.is_terminal());
    assert!(LifecycleState::Failed.is_terminal());
}

#[test]
fn test_resource_budget_limits() {
    let mut budget = ResourceBudget::new();
    budget.set_limit(ResourceKind::MemoryBytes, 1024 * 1024); // 1 MB
    budget.set_limit(ResourceKind::DatabaseQueries, 10);

    // Within budget
    assert!(budget
        .check_usage(ResourceKind::MemoryBytes, 512 * 1024)
        .is_ok());
    assert!(budget
        .check_usage(ResourceKind::DatabaseQueries, 10)
        .is_ok());

    // Budget exceeded
    let err = budget
        .check_usage(ResourceKind::MemoryBytes, 2 * 1024 * 1024)
        .unwrap_err();
    assert_eq!(err.category, ErrorCategory::ResourceExhausted);
    assert_eq!(err.code, "LIMIT_EXCEEDED");
}

#[test]
fn test_cancellation_token() {
    let token = CancellationToken::new();
    assert!(!token.is_cancelled());

    let token_clone = token.clone();
    token_clone.cancel();

    assert!(token.is_cancelled());
    assert!(token_clone.is_cancelled());
}

#[test]
fn test_monotonic_clock_and_boot_phases() {
    // Assert strictly ordered phases
    assert!(Phase::Foundation < Phase::Kernel);
    assert!(Phase::Kernel < Phase::Platform);
    assert!(Phase::Platform < Phase::Modules);
    assert!(Phase::Modules < Phase::Ready);

    let clock = SystemClock;
    let t1 = clock.now_monotonic();
    let u1 = clock.now_utc();

    std::thread::sleep(std::time::Duration::from_millis(5));

    let t2 = clock.now_monotonic();
    let u2 = clock.now_utc();

    assert!(t1.elapsed() >= std::time::Duration::from_millis(5));
    assert!(t2 > t1);
    assert!(u2 >= u1);
}

#[test]
fn test_monotonic_revisions() {
    let mut auth_rev = AuthorizationRevision::new(10);
    assert_eq!(auth_rev.value(), 10);
    assert_eq!(auth_rev.to_string(), "r10");

    auth_rev = auth_rev.next();
    assert_eq!(auth_rev.value(), 11);

    let feat_rev = FeatureRevision::new(1);
    assert_eq!(feat_rev.next().value(), 2);

    let cfg_rev = ConfigRevision::new(100);
    assert_eq!(cfg_rev.next().value(), 101);
}
