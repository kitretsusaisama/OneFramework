//! # eghil-command
//! The command bus: handler registry + dispatch into the execution engine.
//! Authorization, idempotency, transaction, delta, audit all happen in the engine —
//! handlers stay small and business-pure.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub mod typed;
pub use typed::{Json, TypedHandleFn, TypedHandler, TypedInput, TypedOutput};

use eghil_context::ExecutionContext;
#[cfg(not(target_arch = "wasm32"))]
use eghil_context::{SignedExecutionContextV2, VerifiedExecutionContext};
use eghil_execution::{Engine, IdempotencyKey, OperationHandler, OperationOutcome};
use eghil_foundation::{AppError, OperationId};
use serde_json::Value;

pub struct CommandBus {
    engine: Arc<Engine>,
    handlers: HashMap<OperationId, Arc<dyn OperationHandler>>,
}

impl CommandBus {
    pub fn new(engine: Arc<Engine>) -> Self {
        Self {
            engine,
            handlers: HashMap::new(),
        }
    }

    pub fn register(&mut self, handler: Arc<dyn OperationHandler>) -> Result<(), AppError> {
        let op = handler.plan().operation.clone();
        // Check before mutation. HashMap::insert followed by an is_some check
        // reports the duplicate but has already replaced the live handler.
        if self.handlers.contains_key(&op) {
            return Err(AppError::internal(format!(
                "command handler registered twice: {op}"
            )));
        }
        self.handlers.insert(op, handler);
        Ok(())
    }

    /// Construct a command bus whose executable handlers exactly close the
    /// operation set declared by the compiled application plan.
    ///
    /// The application/composition layer passes `ApplicationPlan.services`
    /// as qualified operation strings. This lower execution crate accepts the
    /// canonical identifiers without depending upward on `eghil-registry`.
    /// Missing, extra, malformed or duplicate declarations and duplicate
    /// handlers all fail before the bus becomes visible to request dispatch.
    pub fn from_declared_operations(
        engine: Arc<Engine>,
        declared_operations: &[String],
        handlers: Vec<Arc<dyn OperationHandler>>,
    ) -> Result<Self, AppError> {
        let mut expected = HashSet::with_capacity(declared_operations.len());
        for raw in declared_operations {
            let operation = OperationId::parse(raw.clone())?;
            if !expected.insert(operation.clone()) {
                return Err(AppError::validation(format!(
                    "application plan declares operation more than once: {operation}"
                )));
            }
        }

        let mut bus = Self::new(engine);
        for handler in handlers {
            let operation = handler.plan().operation.clone();
            if !expected.contains(&operation) {
                return Err(AppError::validation(format!(
                    "handler {operation} is not declared by the application plan"
                )));
            }
            bus.register(handler)?;
        }

        bus.validate_declared_operations(declared_operations)?;
        Ok(bus)
    }

    /// Refuse to serve unless this already-assembled handler table exactly
    /// matches the operation set in the final compiled ApplicationPlan.
    /// This is useful for boot paths where module providers must initialize
    /// validation/catalog extensions before the graph can be compiled.
    pub fn validate_declared_operations(
        &self,
        declared_operations: &[String],
    ) -> Result<(), AppError> {
        let mut expected = HashSet::with_capacity(declared_operations.len());
        for raw in declared_operations {
            let operation = OperationId::parse(raw.clone())?;
            if !expected.insert(operation.clone()) {
                return Err(AppError::validation(format!(
                    "application plan declares operation more than once: {operation}"
                )));
            }
        }

        let provided: HashSet<OperationId> = self.handlers.keys().cloned().collect();
        let mut missing: Vec<String> = expected
            .difference(&provided)
            .map(ToString::to_string)
            .collect();
        let mut extra: Vec<String> = provided
            .difference(&expected)
            .map(ToString::to_string)
            .collect();
        missing.sort();
        extra.sort();
        if !missing.is_empty() || !extra.is_empty() {
            return Err(AppError::validation(format!(
                "command handler closure differs from ApplicationPlan; missing=[{}], undeclared=[{}]",
                missing.join(", "),
                extra.join(", "),
            )));
        }
        Ok(())
    }

    pub fn operations(&self) -> Vec<OperationId> {
        let mut ops: Vec<OperationId> = self.handlers.keys().cloned().collect();
        ops.sort();
        ops
    }

    pub fn handler(&self, operation: &OperationId) -> Option<Arc<dyn OperationHandler>> {
        self.handlers.get(operation).cloned()
    }

    /// Legacy raw-context entry point. This method is deprecated and always
    /// fails closed; it never bypasses the engine's pinned context verifier.
    #[deprecated(
        note = "raw context dispatch is disabled; use dispatch_attested or dispatch_verified"
    )]
    #[allow(deprecated)]
    pub async fn dispatch(
        &self,
        ctx: Arc<ExecutionContext>,
        operation: &OperationId,
        input: Value,
        key: Option<IdempotencyKey>,
    ) -> Result<OperationOutcome, AppError> {
        let handler = self
            .handlers
            .get(operation)
            .ok_or_else(|| AppError::not_found(format!("operation {operation}")))?;
        self.engine.execute(ctx, handler.as_ref(), input, key).await
    }

    /// Verify a signed host context with the engine's bootstrap-pinned trust root,
    /// then dispatch one registered operation. For several operations within one
    /// bounded request, call `verify_context` once and use `dispatch_verified`.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn dispatch_attested(
        &self,
        signed: SignedExecutionContextV2,
        operation: &OperationId,
        input: Value,
        key: Option<IdempotencyKey>,
    ) -> Result<OperationOutcome, AppError> {
        let handler = self
            .handlers
            .get(operation)
            .ok_or_else(|| AppError::not_found(format!("operation {operation}")))?;
        self.engine
            .execute_attested(signed, handler.as_ref(), input, key)
            .await
    }

    /// Verify once at trusted ingress. The returned capability is bound to this
    /// CommandBus' Engine verifier and can be reused for a bounded set of
    /// operations without replaying the signed nonce.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn verify_context(
        &self,
        signed: SignedExecutionContextV2,
    ) -> Result<VerifiedExecutionContext, AppError> {
        self.engine.verify_context(signed).await
    }

    /// Dispatch under a context verified by this bus' Engine. A context verified
    /// by a different Engine instance is rejected by the engine trust seal.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn dispatch_verified(
        &self,
        verified: &VerifiedExecutionContext,
        operation: &OperationId,
        input: Value,
        key: Option<IdempotencyKey>,
    ) -> Result<OperationOutcome, AppError> {
        let handler = self
            .handlers
            .get(operation)
            .ok_or_else(|| AppError::not_found(format!("operation {operation}")))?;
        self.engine
            .execute_verified_context(verified, handler.as_ref(), input, key)
            .await
    }

    /// Legacy raw-context handler dispatch. Retained for source compatibility;
    /// it is deprecated and always fails closed. For dynamic module resolution,
    /// resolve the handler under the pinned runtime generation, then use
    /// `dispatch_handler_verified` with a context verified at trusted ingress.
    #[deprecated(
        note = "raw context dispatch is disabled; use dispatch_handler_attested or dispatch_handler_verified"
    )]
    #[allow(deprecated)]
    pub async fn dispatch_handler(
        &self,
        handler: &Arc<dyn OperationHandler>,
        ctx: Arc<ExecutionContext>,
        input: Value,
        key: Option<IdempotencyKey>,
    ) -> Result<OperationOutcome, AppError> {
        self.engine.execute(ctx, handler.as_ref(), input, key).await
    }

    /// Dispatch a caller-resolved runtime handler under a previously verified
    /// host context. This supports several module-selected handlers in one
    /// bounded request without accepting a caller-created authority object.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn dispatch_handler_verified(
        &self,
        handler: &Arc<dyn OperationHandler>,
        verified: &VerifiedExecutionContext,
        input: Value,
        key: Option<IdempotencyKey>,
    ) -> Result<OperationOutcome, AppError> {
        self.engine
            .execute_verified_context(verified, handler.as_ref(), input, key)
            .await
    }

    /// Signed-context variant for a caller-resolved runtime handler.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn dispatch_handler_attested(
        &self,
        handler: &Arc<dyn OperationHandler>,
        signed: SignedExecutionContextV2,
        input: Value,
        key: Option<IdempotencyKey>,
    ) -> Result<OperationOutcome, AppError> {
        self.engine
            .execute_attested(signed, handler.as_ref(), input, key)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_execution::{
        AuthorizationPort, AuthzDecision, AuthzRequest, BoxFuture, ExecutionPlan, ExecutionUnit,
        InMemoryBackend, InMemoryIdempotency, MutationRecord,
    };

    struct AllowAll;
    impl AuthorizationPort for AllowAll {
        fn authorize(&self, _ctx: &ExecutionContext, _request: &AuthzRequest) -> AuthzDecision {
            AuthzDecision::allow("test")
        }
    }

    struct H {
        plan: ExecutionPlan,
    }
    impl OperationHandler for H {
        fn plan(&self) -> &ExecutionPlan {
            &self.plan
        }
        fn handle(
            &self,
            _ctx: Arc<ExecutionContext>,
            _input: Value,
            unit: &mut dyn ExecutionUnit,
        ) -> BoxFuture<'static, Result<Value, AppError>> {
            unit.record_mutation(MutationRecord {
                resource_type: "x".into(),
                resource_id: None,
                resource_version: 1,
                before: None,
                after: Value::Null,
                stream: None,
            });
            Box::pin(async move { Ok(Value::Null) })
        }
    }

    fn handler_for(operation: &'static str) -> Arc<dyn OperationHandler> {
        Arc::new(H {
            plan: ExecutionPlan::new(
                OperationId::from_static(operation),
                eghil_foundation::ExecutionProfileKind::Command,
            ),
        })
    }

    fn handler() -> Arc<dyn OperationHandler> {
        handler_for("demo.op")
    }

    fn test_attestor() -> (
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
        pkcs8.extend_from_slice(&[0x53; 32]);
        let issuer = eghil_context::ContextIssuer::from_pkcs8_der(
            "command-test-issuer",
            "command-test-key",
            "eghil-engine",
            30_000,
            &pkcs8,
        )
        .expect("test signing key");
        let trust = ContextTrustRoot {
            schema_version: ContextTrustRoot::VERSION,
            keys: vec![ContextTrustKey {
                issuer_id: "command-test-issuer".into(),
                key_id: "command-test-key".into(),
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

    fn test_context() -> Arc<ExecutionContext> {
        use eghil_context::{PrincipalContext, ScopeSnapshot, TenantContext};
        use eghil_foundation::{AuthorizationRevision, ExecutionProfileKind, SecurityPlane};
        ExecutionContext::builder(
            ExecutionProfileKind::Command,
            time::OffsetDateTime::now_utc(),
        )
        .principal(PrincipalContext {
            id: eghil_foundation::PrincipalId::new(),
            display: Some("command-test".into()),
        })
        .plane(SecurityPlane::Tenant)
        .tenant(TenantContext {
            id: eghil_foundation::TenantId::new(),
            slug: "command-test".into(),
            plan: "test".into(),
        })
        .scope(ScopeSnapshot {
            nodes: vec![],
            tenant_id: None,
            revision: AuthorizationRevision(1),
            computed_at: time::OffsetDateTime::now_utc(),
        })
        .build()
        .expect("valid test context")
    }

    #[tokio::test]
    async fn verified_context_can_dispatch_multiple_commands_but_raw_context_is_denied() {
        let (issuer, verifier) = test_attestor();
        let engine = Arc::new(
            Engine::new(
                Arc::new(AllowAll),
                Arc::new(InMemoryBackend::new()),
                Arc::new(InMemoryIdempotency::new()),
            )
            .with_context_verifier(verifier),
        );
        let mut bus = CommandBus::new(engine);
        bus.register(handler()).unwrap();

        let context = test_context();
        let verified = bus
            .verify_context(issuer.sign_context(&context).expect("signed context"))
            .await
            .expect("verified context");

        let operation = OperationId::from_static("demo.op");
        bus.dispatch_verified(
            &verified,
            &operation,
            Value::Null,
            Some(IdempotencyKey("command-1".into())),
        )
        .await
        .expect("first command");
        bus.dispatch_verified(
            &verified,
            &operation,
            Value::Null,
            Some(IdempotencyKey("command-2".into())),
        )
        .await
        .expect("second command under same bounded request");

        #[allow(deprecated)]
        let raw_error = bus
            .dispatch(
                context,
                &operation,
                Value::Null,
                Some(IdempotencyKey("raw-command".into())),
            )
            .await
            .expect_err("raw command dispatch must remain closed");
        assert_eq!(raw_error.code, eghil_foundation::codes::DENIED);
    }

    fn test_engine() -> Arc<Engine> {
        Arc::new(Engine::new(
            Arc::new(AllowAll),
            Arc::new(InMemoryBackend::new()),
            Arc::new(InMemoryIdempotency::new()),
        ))
    }

    #[test]
    fn duplicate_registration_rejected_without_replacing_original_handler() {
        let mut bus = CommandBus::new(test_engine());
        let original = handler();
        let rejected = handler();
        bus.register(Arc::clone(&original)).unwrap();
        assert!(bus.register(rejected).is_err());
        assert_eq!(bus.operations().len(), 1);
        let retained = bus.handler(&OperationId::from_static("demo.op")).unwrap();
        assert!(Arc::ptr_eq(&retained, &original));
    }

    #[test]
    fn declared_operation_set_requires_an_exact_handler_closure() {
        let declared = vec!["demo.op".to_string(), "demo.read".to_string()];
        let handlers = vec![handler_for("demo.op"), handler_for("demo.read")];
        let bus = CommandBus::from_declared_operations(test_engine(), &declared, handlers)
            .expect("each declared operation has exactly one handler");
        assert_eq!(bus.operations().len(), 2);
    }

    #[test]
    fn declared_operation_set_rejects_missing_handler() {
        let declared = vec!["demo.op".to_string(), "demo.read".to_string()];
        let error = CommandBus::from_declared_operations(
            test_engine(),
            &declared,
            vec![handler_for("demo.op")],
        )
        .err()
        .expect("missing executable handler must fail closed");
        assert!(error.to_string().contains("demo.read"));
    }

    #[test]
    fn declared_operation_set_rejects_undeclared_handler() {
        let declared = vec!["demo.op".to_string()];
        let error = CommandBus::from_declared_operations(
            test_engine(),
            &declared,
            vec![handler_for("demo.op"), handler_for("demo.extra")],
        )
        .err()
        .expect("extra executable handler must fail closed");
        assert!(error.to_string().contains("demo.extra"));
    }

    #[test]
    fn declared_operation_set_rejects_duplicate_plan_entries() {
        let declared = vec!["demo.op".to_string(), "demo.op".to_string()];
        let error = CommandBus::from_declared_operations(
            test_engine(),
            &declared,
            vec![handler_for("demo.op")],
        )
        .err()
        .expect("duplicate plan operation must fail closed");
        assert!(error.to_string().contains("more than once"));
    }

    #[test]
    fn existing_handler_bus_can_be_checked_against_the_final_plan() {
        let mut bus = CommandBus::new(test_engine());
        bus.register(handler_for("demo.op")).unwrap();
        assert!(bus
            .validate_declared_operations(&["demo.op".into()])
            .is_ok());
        let mismatch = bus
            .validate_declared_operations(&["demo.read".into()])
            .expect_err("mismatched compiled plan must fail before serving");
        assert!(mismatch.to_string().contains("missing=[demo.read]"));
        assert!(mismatch.to_string().contains("undeclared=[demo.op]"));
    }
}
