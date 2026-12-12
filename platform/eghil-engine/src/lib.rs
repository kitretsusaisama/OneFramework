//! # eghil-execution
//! Execution kernel (TCB): `ExecutionPlan`, the engine pipeline, backend ports and
//! the in-memory reference backend. The postgres backend lives in `eghil-postgres`.

// `result_large_err`: `AppError` is the framework's rich by-value error context
// (see crates/kernel/src/lib.rs). Boxing it would churn every caller signature.
#![allow(clippy::result_large_err)]

pub mod concurrency;
pub mod engine;
pub mod handlers;
pub mod idempotency;
pub mod memory;
pub mod plan;
pub mod plan_compiler;
pub mod ports;
pub mod trace;
pub mod unit;

pub use concurrency::{
    expand_key, BoxFuture as ConcurrencyFuture, ConcurrencyLease, ConcurrencyPort,
    InMemoryConcurrency,
};
pub use engine::{Engine, OperationHandler, OperationOutcome};
pub use handlers::HandlerRegistry;
pub use idempotency::{
    payload_hash, ClaimOutcome, EngineIdempotencyGate, GateOutcome, IdempotencyClaim,
    IdempotencyKey, IdempotencyPort, InMemoryIdempotency,
};
pub use memory::InMemoryBackend;
pub use plan::{
    AuditPlan, AuthorizationPlan, ConcurrencyPlan, ConsistencyModel, ConsistencyPlan,
    ExecutionPlan, IdempotencyPlan, IncrementalIntent, TransactionPlan,
};
pub use plan_compiler::{PlanCompiler, PlanIntent};
pub use ports::{AuthorizationPort, AuthzDecision, AuthzRequest};
pub use trace::{
    detect_n_plus_one, render_trace, ExecutionTrace, FileTraceStore, InMemoryTraceStore,
    NPlusOneFinding, QueryProbe, QueryTap, TraceStore,
};
pub use unit::{
    guard, AuditOutcome, AuditRecord, BoxFuture, CommitReceipt, ExecutionBackend, ExecutionPermit,
    ExecutionUnit, HandlerFn, MutationRecord, OutboxMessage, RunOutcome,
};
#[cfg(not(target_arch = "wasm32"))]
pub use unit::{ExecutionFence, ExecutionFenceFuture};

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_context::{ExecutionContext, PrincipalContext, ScopeSnapshot, TenantContext};
    use eghil_foundation::AuthorizationRevision;
    use eghil_foundation::{ExecutionProfileKind, OperationId, SecurityPlane};
    use serde_json::json;
    use std::sync::Arc;

    struct AllowAll;
    impl AuthorizationPort for AllowAll {
        fn authorize(&self, _ctx: &ExecutionContext, _request: &AuthzRequest) -> AuthzDecision {
            AuthzDecision::allow("test.allow-all")
        }
    }

    struct DenyAll;
    impl AuthorizationPort for DenyAll {
        fn authorize(&self, _ctx: &ExecutionContext, _request: &AuthzRequest) -> AuthzDecision {
            AuthzDecision::deny("test.deny-all", "always denied")
        }
    }

    struct CreateNote {
        plan: ExecutionPlan,
    }

    impl CreateNote {
        fn new() -> Self {
            Self {
                plan: ExecutionPlan::new(
                    OperationId::from_static("demo.create_note"),
                    ExecutionProfileKind::Command,
                ),
            }
        }
    }

    impl OperationHandler for CreateNote {
        fn plan(&self) -> &ExecutionPlan {
            &self.plan
        }
        fn handle(
            &self,
            _ctx: Arc<ExecutionContext>,
            input: serde_json::Value,
            unit: &mut dyn ExecutionUnit,
        ) -> BoxFuture<'static, Result<serde_json::Value, eghil_foundation::AppError>> {
            unit.record_mutation(MutationRecord {
                resource_type: "note".into(),
                resource_id: Some(uuid::Uuid::now_v7()),
                resource_version: 1,
                before: None,
                after: input,
                stream: None,
            });
            Box::pin(async move { Ok(json!({"ok": true})) })
        }
    }

    struct NoopMutation {
        plan: ExecutionPlan,
    }
    impl OperationHandler for NoopMutation {
        fn plan(&self) -> &ExecutionPlan {
            &self.plan
        }
        fn handle(
            &self,
            _ctx: Arc<ExecutionContext>,
            _input: serde_json::Value,
            _unit: &mut dyn ExecutionUnit,
        ) -> BoxFuture<'static, Result<serde_json::Value, eghil_foundation::AppError>> {
            Box::pin(async move { Ok(json!(null)) })
        }
    }

    fn ctx() -> Arc<ExecutionContext> {
        ExecutionContext::builder(
            ExecutionProfileKind::Command,
            time::OffsetDateTime::now_utc(),
        )
        .principal(PrincipalContext {
            id: eghil_foundation::PrincipalId::new(),
            display: None,
        })
        .tenant(TenantContext {
            id: eghil_foundation::TenantId::new(),
            slug: "acme".into(),
            plan: "standard".into(),
        })
        .scope(ScopeSnapshot {
            nodes: vec![],
            tenant_id: None,
            revision: AuthorizationRevision(1),
            computed_at: time::OffsetDateTime::now_utc(),
        })
        .build()
        .unwrap()
    }

    fn test_issuer_and_verifier() -> (
        eghil_context::ContextIssuer,
        Arc<eghil_context::ContextVerifier>,
    ) {
        use eghil_context::{
            ContextReplayGuard, ContextTrustKey, ContextTrustRoot, InMemoryContextReplayGuard,
        };
        let mut pkcs8 = vec![
            0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22,
            0x04, 0x20,
        ];
        pkcs8.extend_from_slice(&[0x42; 32]);
        let issuer = eghil_context::ContextIssuer::from_pkcs8_der(
            "engine-test-issuer",
            "engine-test-key",
            "eghil-engine",
            30_000,
            &pkcs8,
        )
        .expect("test signing key");
        let trust = ContextTrustRoot {
            schema_version: ContextTrustRoot::VERSION,
            keys: vec![ContextTrustKey {
                issuer_id: "engine-test-issuer".into(),
                key_id: "engine-test-key".into(),
                public_key_hex: issuer.public_key_hex(),
                audiences: vec!["eghil-engine".into()],
                max_ttl_ms: 30_000,
                revoked: false,
            }],
        };
        let replay: Arc<dyn ContextReplayGuard> = Arc::new(InMemoryContextReplayGuard::default());
        let verifier = Arc::new(
            eghil_context::ContextVerifier::new_local_for_development(
                trust,
                "eghil-engine",
                1_000,
                replay,
            )
            .expect("test verifier"),
        );
        (issuer, verifier)
    }

    fn engine(
        authz: Arc<dyn AuthorizationPort>,
    ) -> (Engine, Arc<InMemoryBackend>, eghil_context::ContextIssuer) {
        let backend = Arc::new(InMemoryBackend::new());
        let (issuer, verifier) = test_issuer_and_verifier();
        let eng = Engine::new(authz, backend.clone(), Arc::new(InMemoryIdempotency::new()))
            .with_context_verifier(verifier);
        (eng, backend, issuer)
    }

    fn signed(
        issuer: &eghil_context::ContextIssuer,
        context: &ExecutionContext,
    ) -> eghil_context::SignedExecutionContextV2 {
        issuer.sign_context(context).expect("signed test context")
    }

    #[tokio::test]
    async fn command_writes_delta_stone() {
        let (eng, backend, issuer) = engine(Arc::new(AllowAll));
        let outcome = eng
            .execute_attested(
                signed(&issuer, &ctx()),
                &CreateNote::new(),
                json!({"body": "hi"}),
                Some(IdempotencyKey("k1".into())),
            )
            .await
            .unwrap();
        assert_eq!(outcome.receipt.deltas_written, 1);
        let stones = backend.stones();
        assert_eq!(stones.len(), 1);
        assert_eq!(stones[0].sequence, Some(1));
        assert_eq!(stones[0].resource_type, "note");
    }

    #[tokio::test]
    async fn idempotent_replay_returns_same_result_without_new_stone() {
        let (eng, backend, issuer) = engine(Arc::new(AllowAll));
        let h = CreateNote::new();
        let same_ctx = ctx();
        let r1 = eng
            .execute_attested(
                signed(&issuer, &same_ctx),
                &h,
                json!({"body": "hi"}),
                Some(IdempotencyKey("k1".into())),
            )
            .await
            .unwrap();
        let r2 = eng
            .execute_attested(
                signed(&issuer, &same_ctx),
                &h,
                json!({"body": "hi"}),
                Some(IdempotencyKey("k1".into())),
            )
            .await
            .unwrap();
        assert!(r2.receipt.replayed);
        assert_eq!(r1.result, r2.result);
        assert_eq!(backend.stones().len(), 1);
    }

    #[tokio::test]
    async fn same_key_different_payload_conflicts() {
        let (eng, _b, issuer) = engine(Arc::new(AllowAll));
        let h = CreateNote::new();
        let same_ctx = ctx();
        eng.execute_attested(
            signed(&issuer, &same_ctx),
            &h,
            json!({"a": 1}),
            Some(IdempotencyKey("k".into())),
        )
        .await
        .unwrap();
        let err = eng
            .execute_attested(
                signed(&issuer, &same_ctx),
                &h,
                json!({"a": 2}),
                Some(IdempotencyKey("k".into())),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, eghil_foundation::codes::IDEMPOTENCY_CONFLICT);
    }

    #[tokio::test]
    async fn denied_authorization_short_circuits() {
        let (eng, backend, issuer) = engine(Arc::new(DenyAll));
        let err = eng
            .execute_attested(
                signed(&issuer, &ctx()),
                &CreateNote::new(),
                json!({}),
                Some(IdempotencyKey("k".into())),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, eghil_foundation::codes::DENIED);
        assert!(backend.stones().is_empty());
    }

    #[tokio::test]
    async fn mutation_without_effect_is_refused() {
        let (eng, _b, issuer) = engine(Arc::new(AllowAll));
        let op = NoopMutation {
            plan: ExecutionPlan::new(
                OperationId::from_static("demo.noop"),
                ExecutionProfileKind::Command,
            ),
        };
        let err = eng
            .execute_attested(
                signed(&issuer, &ctx()),
                &op,
                json!({}),
                Some(IdempotencyKey("k".into())),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, eghil_foundation::codes::NO_EFFECT);
    }

    #[tokio::test]
    async fn plane_mismatch_is_denied() {
        let (eng, _b, issuer) = engine(Arc::new(AllowAll));
        let mut ctxb = ExecutionContext::builder(
            ExecutionProfileKind::Command,
            time::OffsetDateTime::now_utc(),
        );
        ctxb = ctxb
            .principal(PrincipalContext {
                id: eghil_foundation::PrincipalId::new(),
                display: None,
            })
            .plane(SecurityPlane::Platform);
        let cx = ctxb.build().unwrap();
        let err = eng
            .execute_attested(
                signed(&issuer, &cx),
                &CreateNote::new(),
                json!({}),
                Some(IdempotencyKey("k".into())),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, eghil_foundation::codes::DENIED);
    }
    #[tokio::test]
    async fn verified_context_is_bound_to_the_exact_engine_verifier() {
        let (engine_a, _backend_a, issuer) = engine(Arc::new(AllowAll));
        let (engine_b, backend_b, _issuer_b) = engine(Arc::new(AllowAll));
        let verified = engine_a
            .verify_context(signed(&issuer, &ctx()))
            .await
            .unwrap();
        let err = engine_b
            .execute_verified_context(
                &verified,
                &CreateNote::new(),
                json!({"body": "cross-engine"}),
                Some(IdempotencyKey("cross-engine".into())),
            )
            .await
            .expect_err("a verified context from another engine must be rejected");
        assert_eq!(err.code, eghil_foundation::codes::DENIED);
        assert!(backend_b.stones().is_empty());
    }

    #[tokio::test]
    async fn builder_issued_context_cannot_enter_engine_without_attestation() {
        let (eng, backend, _issuer) = engine(Arc::new(AllowAll));
        let err = eng
            .execute(
                ctx(),
                &CreateNote::new(),
                json!({"body": "must not execute"}),
                Some(IdempotencyKey("unverified".into())),
            )
            .await
            .expect_err("builder-issued context must fail closed");
        assert_eq!(err.code, eghil_foundation::codes::DENIED);
        assert!(backend.stones().is_empty());
    }
}
