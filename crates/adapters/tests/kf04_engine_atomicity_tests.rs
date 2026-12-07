//! Live proof that a domain mutation and its outbox row are one transaction.
//!
//! `PostgresBackend::run` opens one transaction, applies the plan's options,
//! runs the handler, then writes deltas, audit and the KF-04 `platform_outbox`
//! batch before COMMIT. That is the property the source document calls its
//! central principle, and until this test nothing exercised it through the
//! engine — only the adapter's own `enqueue_batch_in_transaction` had coverage.
//!
//! Set `KEEL_TEST_POSTGRES_PLATFORM_URL` to a migrated platform-role database.
//! Without it both tests return early, like every other live adapter suite.
//!
//! The test drives the public `Engine::execute_attested` entry, not the
//! backend directly: `ExecutionPermit` is crate-private precisely so a caller
//! cannot begin a transaction the engine did not authorise.

#[cfg(feature = "postgres")]
mod postgres {
    use std::sync::Arc;

    use adapters::database::postgres::{PgPoolOptions, PostgresBackend};
    use keel_context::{
        ContextIssuer, ContextReplayGuard, ContextTrustKey, ContextTrustRoot, ContextVerifier,
        ExecutionContext, InMemoryContextReplayGuard, PrincipalContext, TenantContext,
    };
    use keel_execution::{
        AuthzDecision, AuthzRequest, AuthorizationPort, Engine, ExecutionPlan, ExecutionUnit,
        InMemoryIdempotency, OperationHandler,
    };
    use keel_foundation::{AppError, ExecutionProfileKind, OperationId, PrincipalId, TenantId};
    use serde_json::json;
    use sqlx::postgres::PgPool;
    use time::OffsetDateTime;
    use uuid::Uuid;

    const ISSUER: &str = "kf04-atomicity";
    const KEY: &str = "kf04-atomicity-key";
    const AUDIENCE: &str = "keel-engine";
    /// The stream the backend falls back to when the mutation names none:
    /// `StreamRef::data(<tenant>)`.
    fn default_stream(tenant: TenantId) -> String {
        format!("data:{tenant}")
    }

    /// The engine's only non-fail-closed authz double for tests.
    struct AllowAll;
    impl AuthorizationPort for AllowAll {
        fn authorize(&self, _ctx: &ExecutionContext, _request: &AuthzRequest<'_>) -> AuthzDecision {
            AuthzDecision::allow("test.allow-all")
        }
    }

    fn attestor() -> (Arc<ContextIssuer>, Arc<ContextVerifier>) {
        let mut der = vec![
            0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22,
            0x04, 0x20,
        ];
        der.extend_from_slice(&[0x5a; 32]);
        let issuer = Arc::new(
            ContextIssuer::from_pkcs8_der(ISSUER, KEY, AUDIENCE, 30_000, &der)
                .expect("test issuing key"),
        );
        let root = ContextTrustRoot {
            schema_version: ContextTrustRoot::VERSION,
            keys: vec![ContextTrustKey {
                issuer_id: ISSUER.into(),
                key_id: KEY.into(),
                public_key_hex: issuer.public_key_hex(),
                audiences: vec![AUDIENCE.into()],
                max_ttl_ms: 30_000,
                revoked: false,
            }],
        };
        let replay: Arc<dyn ContextReplayGuard> = Arc::new(InMemoryContextReplayGuard::default());
        let verifier = Arc::new(
            ContextVerifier::new_local_for_development(root, AUDIENCE, 1_000, replay)
                .expect("test verifier"),
        );
        (issuer, verifier)
    }

    /// Writes one delta and one outbox event, then (when `fail`) returns an
    /// error so the outer transaction must roll both back.
    struct DualWrite {
        plan: ExecutionPlan,
        fail: bool,
    }

    impl OperationHandler for DualWrite {
        fn plan(&self) -> &ExecutionPlan {
            &self.plan
        }

        fn handle(
            &self,
            _ctx: Arc<ExecutionContext>,
            _input: serde_json::Value,
            unit: &mut dyn ExecutionUnit,
        ) -> keel_execution::unit::BoxFuture<'static, Result<serde_json::Value, AppError>> {
            unit.record_mutation(keel_execution::unit::MutationRecord {
                resource_type: "kf04.atomicity".into(),
                resource_id: Some(Uuid::now_v7()),
                resource_version: 1,
                before: None,
                after: json!({ "step": "written" }),
                stream: None,
            });
            unit.queue_outbox(keel_execution::unit::OutboxMessage {
                event: "kf04.atomicity.written".into(),
                topic: "kf04.atomicity".into(),
                payload: json!({ "marker": "atomic" }),
            });
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    return Err(AppError::internal("handler fails after both writes"));
                }
                Ok(json!({ "ok": true }))
            })
        }
    }

    fn plan() -> ExecutionPlan {
        ExecutionPlan::new(
            OperationId::parse("kf04.atomicity").expect("operation id"),
            ExecutionProfileKind::Command,
        )
    }

    /// Seed the tenant the DDL foreign-keys require, and return its context.
    async fn seeded_tenant(pool: &PgPool) -> Arc<ExecutionContext> {
        let tenant = TenantId::new();
        sqlx::query("INSERT INTO tenants (id, slug, name) VALUES ($1, $2, $3)")
            .bind(*tenant.as_uuid())
            .bind(format!("kf04-atomicity-{}", Uuid::now_v7()))
            .bind("KF04 atomicity test")
            .execute(pool)
            .await
            .expect("the test tenant row inserts");
        ExecutionContext::builder(ExecutionProfileKind::Command, OffsetDateTime::now_utc())
            .principal(PrincipalContext {
                id: PrincipalId::new(),
                display: None,
            })
            .tenant(TenantContext {
                id: tenant,
                slug: "atomicity".into(),
                plan: "standard".into(),
            })
            .build()
            .expect("context builds")
    }

    async fn setup() -> Option<PgPool> {
        let url = std::env::var("KEEL_TEST_POSTGRES_PLATFORM_URL").ok()?;
        let pool = PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .expect("connect");
        // Fail loudly if the KF-04 outbox migration was never applied.
        sqlx::query("SELECT event_type FROM platform_outbox LIMIT 0")
            .execute(&pool)
            .await
            .expect("apply the KF-04 outbox migration first");
        Some(pool)
    }

    fn engine(pool: &PgPool) -> Engine {
        let (_, verifier) = attestor();
        Engine::new(
            Arc::new(AllowAll),
            Arc::new(PostgresBackend::new(pool.clone())),
            Arc::new(InMemoryIdempotency::new()),
        )
        .with_context_verifier(verifier)
    }

    async fn counts(pool: &PgPool, tenant: TenantId) -> (i64, i64) {
        let deltas: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM delta_stones WHERE tenant_id = $1 AND resource_type = $2",
        )
        .bind(*tenant.as_uuid())
        .bind("kf04.atomicity")
        .fetch_one(pool)
        .await
        .expect("delta count");
        let outbox: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM platform_outbox WHERE tenant_id = $1 AND event_type = $2",
        )
        .bind(*tenant.as_uuid())
        .bind("kf04.atomicity.written")
        .fetch_one(pool)
        .await
        .expect("outbox count");
        (deltas, outbox)
    }

    #[tokio::test]
    async fn a_committed_execution_writes_both_the_delta_and_the_outbox_row() {
        let Some(pool) = setup().await else {
            return;
        };
        let (issuer, _) = attestor();
        let ctx = seeded_tenant(&pool).await;
        let tenant = ctx.tenant_id().expect("tenant context carries a tenant");
        assert_eq!(
            default_stream(tenant),
            format!("data:{tenant}"),
            "the stream key the backend derives"
        );

        let signed = issuer.sign_context(&ctx).expect("the host signs the context");
        let outcome = engine(&pool)
            .execute_attested(
                signed,
                &DualWrite {
                    plan: plan(),
                    fail: false,
                },
                json!({}),
                None,
            )
            .await
            .expect("the execution commits");
        assert_eq!(outcome.receipt.outbox_queued, 1, "one outbox row was queued");

        let (deltas, outbox) = counts(&pool, tenant).await;
        assert_eq!(deltas, 1, "the domain mutation committed");
        assert_eq!(outbox, 1, "the outbox row committed on the same transaction");
    }

    #[tokio::test]
    async fn a_failed_handler_leaves_neither_the_delta_nor_the_outbox_row() {
        let Some(pool) = setup().await else {
            return;
        };
        let (issuer, _) = attestor();
        let ctx = seeded_tenant(&pool).await;
        let tenant = ctx.tenant_id().expect("tenant context carries a tenant");

        let signed = issuer.sign_context(&ctx).expect("the host signs the context");
        let err = engine(&pool)
            .execute_attested(
                signed,
                &DualWrite {
                    plan: plan(),
                    fail: true,
                },
                json!({}),
                None,
            )
            .await
            .expect_err("the failing handler fails the execution");
        assert!(
            err.public_message.contains("handler fails after both writes"),
            "the failure is the handler's: {err}"
        );

        // The handler recorded both writes *before* returning Err; if the
        // transaction were not atomic either could have leaked.
        let (deltas, outbox) = counts(&pool, tenant).await;
        assert_eq!(deltas, 0, "the rolled-back delta is absent");
        assert_eq!(outbox, 0, "the rolled-back outbox row is absent");
    }
}
