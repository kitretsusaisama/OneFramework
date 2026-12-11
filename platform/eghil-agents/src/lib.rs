//! # eghil-ai-agents — agent runtime (item 33, L48)
//!
//! The execution path is fixed: AI Agent -> Tool -> Execution -> Capability ->
//! Scope -> Policy -> Command. An agent can never magically obtain elevated
//! authority: tool calls execute through [`Engine`] under the *caller's*
//! principal and context, so the same capability/scope/policy gates apply.
//! Denied tools are reported back to the model as tool errors — the runtime
//! never retries with a different principal.

use std::sync::Arc;

use eghil_ai::{AiClient, AiMessage, CompletionRequest, ModelTool};
use eghil_ai_tools::{ToolRegistry, ToolSpec};
use eghil_context::ExecutionContext;
#[cfg(not(target_arch = "wasm32"))]
use eghil_context::{SignedExecutionContextV2, VerifiedExecutionContext};
use eghil_execution::{Engine, IdempotencyKey, OperationHandler};
use eghil_foundation::{codes, AppError, OperationId};
use serde::{Deserialize, Serialize};

/// Resolves the live handler for an operation id (wired by the runtime boot).
pub trait HandlerResolver: Send + Sync {
    fn resolve(&self, operation: &OperationId) -> Option<Arc<dyn OperationHandler>>;
}

/// One executed tool call (diagnostic chain for the agent run).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolRun {
    pub tool: String,
    pub operation: String,
    pub allowed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Structured audit trail record for one tool execution or denial (P6.3).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolAuditRecord {
    pub execution_id: String,
    pub tenant_id: Option<String>,
    pub principal_id: String,
    pub tool: String,
    pub operation: String,
    pub allowed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub timestamp: String,
}

/// Final outcome of an agent run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentOutcome {
    pub answer: String,
    pub tool_runs: Vec<ToolRun>,
    pub steps: usize,
    #[serde(default)]
    pub audit_trail: Vec<ToolAuditRecord>,
}

/// Agent loop runner with deterministic step, tool call, and timeout budgets (P6.3).
pub struct AgentRuntime {
    ai: Arc<dyn AiClient>,
    tools: Arc<dyn ToolRegistry>,
    engine: Arc<Engine>,
    handlers: Arc<dyn HandlerResolver>,
    max_steps: usize,
    max_tool_calls: usize,
    timeout: Option<std::time::Duration>,
}

impl AgentRuntime {
    pub fn new(
        ai: Arc<dyn AiClient>,
        tools: Arc<dyn ToolRegistry>,
        engine: Arc<Engine>,
        handlers: Arc<dyn HandlerResolver>,
    ) -> Self {
        Self {
            ai,
            tools,
            engine,
            handlers,
            max_steps: 8,
            max_tool_calls: 25,
            timeout: None,
        }
    }

    pub fn with_max_steps(mut self, max_steps: usize) -> Self {
        self.max_steps = max_steps.max(1);
        self
    }

    pub fn with_max_tool_calls(mut self, max_tool_calls: usize) -> Self {
        self.max_tool_calls = max_tool_calls.max(1);
        self
    }

    pub fn with_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Run with a signed host context. The engine verifies once before the
    /// model is invoked; all tool calls in this bounded agent turn reuse the
    /// resulting Engine-bound context and are checked against its expiry.
    #[cfg(not(target_arch = "wasm32"))]
    pub async fn run_attested(
        &self,
        signed: SignedExecutionContextV2,
        goal: &str,
    ) -> Result<AgentOutcome, AppError> {
        let verified = self.engine.verify_context(signed).await?;
        self.run_verified_context(&verified, goal).await
    }

    /// Legacy builder-context entry point. A caller-built context is not a
    /// trusted identity assertion; use `run_attested` from a host ingress.
    #[deprecated(note = "use run_attested with a signed host execution context")]
    pub async fn run(
        &self,
        _ctx: Arc<ExecutionContext>,
        _goal: &str,
    ) -> Result<AgentOutcome, AppError> {
        Err(AppError::denied(
            "agent execution requires a signed host execution context",
        ))
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn run_verified_context(
        &self,
        verified: &VerifiedExecutionContext,
        goal: &str,
    ) -> Result<AgentOutcome, AppError> {
        let ctx = verified.shared_context();
        let model_tools: Vec<ModelTool> = self
            .tools
            .specs()
            .iter()
            .map(ToolSpec::model_tool)
            .collect();
        let mut messages = vec![
            AiMessage::system(
                "You are a platform agent. Use the provided tools to act; every tool call runs under the caller's permissions and cannot be elevated.",
            ),
            AiMessage::user(goal),
        ];
        let mut tool_runs: Vec<ToolRun> = Vec::new();
        let mut audit_trail: Vec<ToolAuditRecord> = Vec::new();
        let start_time = std::time::Instant::now();
        let mut total_tool_calls = 0;

        for step in 1..=self.max_steps {
            // Check wall-clock timeout budget
            if let Some(timeout) = self.timeout {
                if start_time.elapsed() >= timeout {
                    return Err(AppError::new(
                        codes::CAP_LIMIT,
                        eghil_foundation::ErrorCategory::ResourceExhausted,
                        eghil_foundation::Severity::Medium,
                        eghil_foundation::Retryability::NotRetryable,
                        format!(
                            "ERR_BUDGET_EXHAUSTED: agent exceeded timeout budget of {:?}",
                            timeout
                        ),
                    ));
                }
            }

            let response = self.ai.complete(&CompletionRequest {
                messages: messages.clone(),
                tools: model_tools.clone(),
                temperature: 0.0,
            })?;
            let message = response.message;
            if message.tool_calls.is_empty() {
                return Ok(AgentOutcome {
                    answer: message.content,
                    tool_runs,
                    steps: step,
                    audit_trail,
                });
            }
            messages.push(message.clone());

            // Check tool call limit budget
            if total_tool_calls + message.tool_calls.len() > self.max_tool_calls {
                return Err(AppError::new(
                    codes::CAP_LIMIT,
                    eghil_foundation::ErrorCategory::ResourceExhausted,
                    eghil_foundation::Severity::Medium,
                    eghil_foundation::Retryability::NotRetryable,
                    format!(
                        "ERR_BUDGET_EXHAUSTED: agent exceeded tool call budget of {} calls",
                        self.max_tool_calls
                    ),
                ));
            }
            total_tool_calls += message.tool_calls.len();

            for call in &message.tool_calls {
                let tool_result = self
                    .execute_tool(
                        verified,
                        ctx.clone(),
                        call,
                        &mut tool_runs,
                        &mut audit_trail,
                    )
                    .await;
                messages.push(AiMessage::tool_result(call.id.clone(), tool_result));
            }
        }

        Err(AppError::new(
            codes::INTERNAL,
            eghil_foundation::ErrorCategory::Internal,
            eghil_foundation::Severity::Medium,
            eghil_foundation::Retryability::NotRetryable,
            format!(
                "agent exceeded {} steps without a final answer",
                self.max_steps
            ),
        ))
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn execute_tool(
        &self,
        verified: &VerifiedExecutionContext,
        ctx: Arc<ExecutionContext>,
        call: &eghil_ai::ToolCall,
        tool_runs: &mut Vec<ToolRun>,
        audit_trail: &mut Vec<ToolAuditRecord>,
    ) -> String {
        use eghil_foundation::Clock;
        let tenant_str = ctx.tenant.as_ref().map(|t| t.id.to_string());
        let principal_str = ctx.principal.id.to_string();
        let now_str = eghil_foundation::SystemClock.now().to_string();

        let Some(spec) = self.tools.get(&call.name) else {
            tool_runs.push(ToolRun {
                tool: call.name.clone(),
                operation: String::new(),
                allowed: false,
                error: Some("unknown tool".into()),
            });
            audit_trail.push(ToolAuditRecord {
                execution_id: ctx.execution_id.to_string(),
                tenant_id: tenant_str,
                principal_id: principal_str,
                tool: call.name.clone(),
                operation: String::new(),
                allowed: false,
                error: Some("unknown tool".into()),
                timestamp: now_str,
            });
            return serde_json::json!({ "error": format!("unknown tool: {}", call.name), "code": codes::NOT_FOUND }).to_string();
        };
        let Some(handler) = self.handlers.resolve(&spec.operation) else {
            tool_runs.push(ToolRun {
                tool: call.name.clone(),
                operation: spec.operation.to_string(),
                allowed: false,
                error: Some("no handler registered".into()),
            });
            audit_trail.push(ToolAuditRecord {
                execution_id: ctx.execution_id.to_string(),
                tenant_id: tenant_str,
                principal_id: principal_str,
                tool: call.name.clone(),
                operation: spec.operation.to_string(),
                allowed: false,
                error: Some("no handler registered".into()),
                timestamp: now_str,
            });
            return serde_json::json!({ "error": format!("no handler for operation {}", spec.operation), "code": codes::NOT_IMPLEMENTED })
                .to_string();
        };

        // Deterministic per run+call: same goal replayed is idempotent.
        let idempotency = IdempotencyKey(format!("agent-{}-{}", ctx.execution_id, call.id));
        match self
            .engine
            .execute_verified_context(
                verified,
                &*handler,
                call.arguments.clone(),
                Some(idempotency),
            )
            .await
        {
            Ok(outcome) => {
                tool_runs.push(ToolRun {
                    tool: call.name.clone(),
                    operation: spec.operation.to_string(),
                    allowed: true,
                    error: None,
                });
                audit_trail.push(ToolAuditRecord {
                    execution_id: ctx.execution_id.to_string(),
                    tenant_id: tenant_str,
                    principal_id: principal_str,
                    tool: call.name.clone(),
                    operation: spec.operation.to_string(),
                    allowed: true,
                    error: None,
                    timestamp: now_str,
                });
                outcome.result.to_string()
            }
            Err(error) => {
                tool_runs.push(ToolRun {
                    tool: call.name.clone(),
                    operation: spec.operation.to_string(),
                    allowed: false,
                    error: Some(error.public_message.clone()),
                });
                audit_trail.push(ToolAuditRecord {
                    execution_id: ctx.execution_id.to_string(),
                    tenant_id: tenant_str,
                    principal_id: principal_str,
                    tool: call.name.clone(),
                    operation: spec.operation.to_string(),
                    allowed: false,
                    error: Some(error.public_message.clone()),
                    timestamp: now_str,
                });
                serde_json::json!({ "error": error.public_message, "code": error.code }).to_string()
            }
        }
    }
}

/// Validate that an agent-produced tool call targets a registered tool;
/// wiring-time check for static manifests (MCP generation uses it too).
pub fn known_tool(registry: &dyn ToolRegistry, name: &str) -> bool {
    registry.get(name).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_ai::{StubAiClient, ToolCall};
    use eghil_ai_tools::StaticToolRegistry;
    use eghil_context::{PrincipalContext, ScopeSnapshot, TenantContext};
    use eghil_execution::{
        BoxFuture, ExecutionUnit, InMemoryBackend, InMemoryIdempotency, MutationRecord,
        PlanCompiler, PlanIntent,
    };
    use eghil_foundation::{AuthorizationRevision, ExecutionProfileKind, PrincipalId, TenantId};
    use eghil_policy::{AccessSnapshot, PolicyAuthz, PolicyEngine};
    use std::collections::BTreeMap;

    fn test_context_attestor() -> (
        Arc<eghil_context::ContextIssuer>,
        Arc<eghil_context::ContextVerifier>,
    ) {
        use eghil_context::{
            ContextReplayGuard, ContextTrustKey, ContextTrustRoot, InMemoryContextReplayGuard,
        };
        let mut pkcs8 = vec![
            0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22,
            0x04, 0x20,
        ];
        pkcs8.extend_from_slice(&[0x61; 32]);
        let issuer = Arc::new(
            eghil_context::ContextIssuer::from_pkcs8_der(
                "agents-test-issuer",
                "agents-test-key",
                "eghil-engine",
                30_000,
                &pkcs8,
            )
            .expect("test issuer"),
        );
        let trust = ContextTrustRoot {
            schema_version: ContextTrustRoot::VERSION,
            keys: vec![ContextTrustKey {
                issuer_id: "agents-test-issuer".into(),
                key_id: "agents-test-key".into(),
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

    struct NoteCreate {
        plan: eghil_execution::ExecutionPlan,
    }
    impl NoteCreate {
        fn new() -> Self {
            let intent = PlanIntent::new(
                OperationId::from_static("notes.create"),
                ExecutionProfileKind::Command,
            )
            .with_capability("notes.create");
            Self {
                plan: PlanCompiler::compile(&intent),
            }
        }
    }
    impl OperationHandler for NoteCreate {
        fn plan(&self) -> &eghil_execution::ExecutionPlan {
            &self.plan
        }
        fn handle(
            &self,
            _ctx: Arc<ExecutionContext>,
            input: serde_json::Value,
            unit: &mut dyn ExecutionUnit,
        ) -> BoxFuture<'static, Result<serde_json::Value, AppError>> {
            unit.record_mutation(MutationRecord {
                resource_type: "note".into(),
                resource_id: Some(uuid::Uuid::now_v7()),
                resource_version: 1,
                before: None,
                after: input,
                stream: None,
            });
            Box::pin(async move { Ok(serde_json::json!({ "ok": true })) })
        }
    }

    struct BillingCharge {
        plan: eghil_execution::ExecutionPlan,
    }
    impl BillingCharge {
        fn new() -> Self {
            let intent = PlanIntent::new(
                OperationId::from_static("billing.charge"),
                ExecutionProfileKind::Command,
            )
            .with_capability("billing.charge");
            Self {
                plan: PlanCompiler::compile(&intent),
            }
        }
    }
    impl OperationHandler for BillingCharge {
        fn plan(&self) -> &eghil_execution::ExecutionPlan {
            &self.plan
        }
        fn handle(
            &self,
            _ctx: Arc<ExecutionContext>,
            _input: serde_json::Value,
            unit: &mut dyn ExecutionUnit,
        ) -> BoxFuture<'static, Result<serde_json::Value, AppError>> {
            unit.record_mutation(MutationRecord {
                resource_type: "charge".into(),
                resource_id: Some(uuid::Uuid::now_v7()),
                resource_version: 1,
                before: None,
                after: serde_json::json!({}),
                stream: None,
            });
            Box::pin(async move { Ok(serde_json::json!({ "charged": true })) })
        }
    }

    #[derive(Default)]
    struct Handlers {
        map: BTreeMap<String, Arc<dyn OperationHandler>>,
    }
    impl HandlerResolver for Handlers {
        fn resolve(&self, operation: &OperationId) -> Option<Arc<dyn OperationHandler>> {
            self.map.get(operation.as_str()).cloned()
        }
    }

    fn fixture(
        allowed_capability: Option<&str>,
    ) -> (
        Arc<Engine>,
        Arc<InMemoryBackend>,
        AgentRuntime,
        Arc<StubAiClient>,
        PrincipalId,
        TenantId,
        Arc<eghil_context::ContextIssuer>,
    ) {
        let principal = PrincipalId::new();
        let tenant = TenantId::new();
        // S-001c: granted, not fabricated - the membership bit is the
        // store's answer for this exact pair.
        let memberships = eghil_identity::InMemoryMembershipStore::new();
        eghil_identity::store::MembershipStore::grant(
            &memberships,
            eghil_identity::Membership {
                id: eghil_foundation::MembershipId::new(),
                principal_id: principal,
                tenant_id: tenant,
                status: eghil_identity::MembershipStatus::Active,
                joined_at: time::OffsetDateTime::now_utc(),
            },
        )
        .expect("the fixture edge grants");
        let membership_active =
            eghil_identity::store::MembershipStore::active_for(&memberships, principal, tenant)
                .expect("the store answers")
                .is_some();
        let policies = Arc::new(PolicyEngine::new());
        policies.install_snapshot(AccessSnapshot {
            principal_id: principal,
            tenant_id: tenant,
            membership_active,
            capabilities: allowed_capability
                .into_iter()
                .map(|c| c.to_string())
                .collect(),
            capability_condition_sets: std::collections::BTreeMap::new(),
            valid_until: None,
            scope_paths: ["/".to_string()].into_iter().collect(),
            authorization_revision: policies.revision(),
            feature_revision: eghil_foundation::FeatureRevision(1),
            module_revision: eghil_foundation::ModuleRevision(1),
            computed_at: time::OffsetDateTime::now_utc(),
        });
        let backend = Arc::new(InMemoryBackend::new());
        let (issuer, verifier) = test_context_attestor();
        let engine = Arc::new(
            Engine::new(
                Arc::new(PolicyAuthz { engine: policies }),
                backend.clone(),
                Arc::new(InMemoryIdempotency::new()),
            )
            .with_context_verifier(verifier),
        );
        let handlers = Arc::new(Handlers {
            map: [
                (
                    "notes.create".to_string(),
                    Arc::new(NoteCreate::new()) as Arc<dyn OperationHandler>,
                ),
                (
                    "billing.charge".to_string(),
                    Arc::new(BillingCharge::new()) as Arc<dyn OperationHandler>,
                ),
            ]
            .into_iter()
            .collect(),
        });
        let tools = Arc::new(StaticToolRegistry::with_tools(vec![
            eghil_ai_tools::ToolSpec::new(
                "notes__create",
                "Create a note",
                OperationId::from_static("notes.create"),
            )
            .with_capability("notes.create"),
            eghil_ai_tools::ToolSpec::new(
                "billing__charge",
                "Charge billing",
                OperationId::from_static("billing.charge"),
            )
            .with_capability("billing.charge"),
        ]));
        let stub = Arc::new(StubAiClient::new());
        let runtime = AgentRuntime::new(stub.clone(), tools, engine.clone(), handlers);
        (engine, backend, runtime, stub, principal, tenant, issuer)
    }

    fn ctx(principal: PrincipalId, tenant: TenantId) -> Arc<ExecutionContext> {
        ExecutionContext::builder(
            ExecutionProfileKind::Command,
            time::OffsetDateTime::now_utc(),
        )
        .principal(PrincipalContext {
            id: principal,
            display: Some("agent-tester".into()),
        })
        .tenant(TenantContext {
            id: tenant,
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

    #[tokio::test]
    async fn agent_tool_call_executes_through_engine() {
        let (_engine, backend, runtime, stub, principal, tenant, issuer) =
            fixture(Some("notes.create"));
        let context = ctx(principal, tenant);
        stub.push_turn(AiMessage::tool_calls(vec![ToolCall {
            id: "call-1".into(),
            name: "notes__create".into(),
            arguments: serde_json::json!({ "body": "from agent" }),
        }]));
        stub.push_turn(AiMessage::assistant("note created"));
        let outcome = runtime
            .run_attested(issuer.sign_context(&context).unwrap(), "create a note")
            .await
            .unwrap();
        assert_eq!(outcome.answer, "note created");
        assert_eq!(outcome.tool_runs.len(), 1);
        assert!(
            outcome.tool_runs[0].allowed,
            "tool was denied: {:?}",
            outcome.tool_runs[0].error
        );
        assert_eq!(backend.stones().len(), 1);
    }

    #[tokio::test]
    async fn agent_cannot_exceed_its_capabilities() {
        // Principal only holds notes.create — billing.charge must be denied,
        // surfaced to the model as a tool error, never retried elevated.
        let (_engine, backend, runtime, stub, principal, tenant, issuer) =
            fixture(Some("notes.create"));
        let context = ctx(principal, tenant);
        stub.push_turn(AiMessage::tool_calls(vec![ToolCall {
            id: "call-1".into(),
            name: "billing__charge".into(),
            arguments: serde_json::json!({}),
        }]));
        stub.push_turn(AiMessage::assistant("cannot charge: no permission"));
        let outcome = runtime
            .run_attested(
                issuer.sign_context(&context).unwrap(),
                "charge the customer",
            )
            .await
            .unwrap();
        assert_eq!(outcome.tool_runs.len(), 1);
        assert!(!outcome.tool_runs[0].allowed);
        assert_eq!(backend.stones().len(), 0, "denied tool writes nothing");
        assert!(outcome.answer.contains("no permission"));
    }

    #[tokio::test]
    async fn unknown_tool_reports_error_without_panicking() {
        let (_engine, _backend, runtime, stub, principal, tenant, issuer) =
            fixture(Some("notes.create"));
        let context = ctx(principal, tenant);
        stub.push_turn(AiMessage::tool_calls(vec![ToolCall {
            id: "call-1".into(),
            name: "does_not_exist".into(),
            arguments: serde_json::json!({}),
        }]));
        stub.push_turn(AiMessage::assistant("tool missing"));
        let outcome = runtime
            .run_attested(issuer.sign_context(&context).unwrap(), "try a ghost tool")
            .await
            .unwrap();
        assert!(!outcome.tool_runs[0].allowed);
        assert_eq!(outcome.tool_runs[0].error.as_deref(), Some("unknown tool"));
    }

    #[tokio::test]
    async fn runaway_agent_hits_step_budget() {
        let (_engine, _backend, runtime, stub, principal, tenant, issuer) =
            fixture(Some("notes.create"));
        let context = ctx(principal, tenant);
        for i in 0..8 {
            stub.push_turn(AiMessage::tool_calls(vec![ToolCall {
                id: format!("call-{i}"),
                name: "notes__create".into(),
                arguments: serde_json::json!({ "body": i }),
            }]));
        }
        let error = runtime
            .with_max_steps(3)
            .run_attested(issuer.sign_context(&context).unwrap(), "loop forever")
            .await
            .unwrap_err();
        assert_eq!(error.code, codes::INTERNAL);
        assert!(error.public_message.contains("exceeded"));
    }

    #[tokio::test]
    async fn agent_audit_trail_records_tool_executions() {
        let (_engine, _backend, runtime, stub, principal, tenant, issuer) =
            fixture(Some("notes.create"));
        let context = ctx(principal, tenant);
        stub.push_turn(AiMessage::tool_calls(vec![ToolCall {
            id: "call-1".into(),
            name: "notes__create".into(),
            arguments: serde_json::json!({ "body": "audited note" }),
        }]));
        stub.push_turn(AiMessage::assistant("done"));
        let outcome = runtime
            .run_attested(
                issuer.sign_context(&context).unwrap(),
                "create audited note",
            )
            .await
            .unwrap();

        assert_eq!(outcome.audit_trail.len(), 1);
        let record = &outcome.audit_trail[0];
        assert_eq!(record.execution_id, context.execution_id.to_string());
        assert_eq!(record.principal_id, principal.to_string());
        assert_eq!(record.tool, "notes__create");
        assert_eq!(record.operation, "notes.create");
        assert!(record.allowed);
        assert!(record.error.is_none());
    }

    #[tokio::test]
    async fn agent_tool_call_budget_exhaustion() {
        let (_engine, _backend, runtime, stub, principal, tenant, issuer) =
            fixture(Some("notes.create"));
        let context = ctx(principal, tenant);
        stub.push_turn(AiMessage::tool_calls(vec![
            ToolCall {
                id: "call-1".into(),
                name: "notes__create".into(),
                arguments: serde_json::json!({ "body": 1 }),
            },
            ToolCall {
                id: "call-2".into(),
                name: "notes__create".into(),
                arguments: serde_json::json!({ "body": 2 }),
            },
            ToolCall {
                id: "call-3".into(),
                name: "notes__create".into(),
                arguments: serde_json::json!({ "body": 3 }),
            },
        ]));

        let error = runtime
            .with_max_tool_calls(2)
            .run_attested(
                issuer.sign_context(&context).unwrap(),
                "batch note creation",
            )
            .await
            .unwrap_err();

        assert_eq!(error.code, codes::CAP_LIMIT);
        assert!(error.public_message.contains("ERR_BUDGET_EXHAUSTED"));
    }
}
