//! Governed Tool Contracts, Sandboxing, and Side-Effect Typing (P13.4).

use kernel::agent::AgentIdentity;
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Weak};
use thiserror::Error;
use tokio::sync::{Mutex, RwLock};

/// Explicit operational side-effect risk classification for tool calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolSideEffect {
    /// Safe query with zero external mutations or side effects.
    ReadOnly,
    /// Pure deterministic computation without state change.
    Deterministic,
    /// State-changing operation safe to retry with identical idempotency key.
    IdempotentMutation,
    /// Irreversible mutation (e.g. sending emails, debiting balances). Requires idempotency tracking.
    NonIdempotentMutation,
    /// Network egress or external system integration.
    ExternalCall,
    /// Privileged cluster, tenant, or policy administration. Requires dual-control approval.
    Administrative,
    /// Financially consequential action. Requires dual-control approval.
    Financial,
}

impl ToolSideEffect {
    /// Whether this side effect requires explicit dual-control human approval under default policy.
    pub fn requires_approval(&self) -> bool {
        matches!(
            self,
            Self::Administrative | Self::Financial | Self::NonIdempotentMutation
        )
    }
}

#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum ToolError {
    #[error("TOOL_NOT_FOUND: Tool '{0}' is not registered in the sandbox")]
    ToolNotFound(String),

    #[error("TOOL_SCHEMA_INVALID: Argument validation failed for tool '{tool}': {details}")]
    SchemaValidationFailed { tool: String, details: String },

    #[error(
        "TOOL_PAYLOAD_TOO_LARGE: Argument payload size of {size} bytes exceeds limit of {limit}"
    )]
    PayloadSizeExceeded { size: usize, limit: usize },

    #[error("TOOL_TIMEOUT: Tool '{tool}' exceeded timeout limit of {timeout_millis}ms")]
    TimeoutExceeded { tool: String, timeout_millis: u64 },

    #[error("TOOL_DUPLICATE_IDEMPOTENCY: Idempotency key '{0}' reused with conflicting arguments")]
    ConflictingIdempotencyKey(String),

    #[error("TOOL_EXECUTION_FAILED: Tool execution returned error: {0}")]
    ExecutionFailed(String),
}

/// A comprehensive tool contract with typed schemas, capability requirements, and side-effect tier.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub tool_name: String,
    pub version: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub output_schema: serde_json::Value,
    pub required_capability: String,
    pub side_effect: ToolSideEffect,
    pub timeout_millis: u64,
    pub max_payload_bytes: usize,
}

/// Request to invoke a tool inside the sandbox.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolExecutionRequest {
    pub invocation_id: String,
    pub agent_id: AgentIdentity,
    pub tenant_id: TenantId,
    pub tool_name: String,
    pub arguments: serde_json::Value,
    pub idempotency_key: Option<String>,
}

/// Outcome of a tool execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolExecutionResult {
    pub invocation_id: String,
    pub output: serde_json::Value,
    pub execution_duration_millis: u64,
    pub side_effect: ToolSideEffect,
    pub cached_from_idempotency: bool,
}

pub type ToolHandler =
    Arc<dyn Fn(serde_json::Value) -> Result<serde_json::Value, ToolError> + Send + Sync + 'static>;

struct RegisteredSandboxTool {
    definition: ToolDefinition,
    handler: ToolHandler,
}

/// Tenant- and operation-scoped idempotency identity for tool invocations.
///
/// An idempotency token is not globally unique authority. It must not allow a
/// result produced for one tenant (or one tool contract version) to be replayed
/// into another tenant or operation.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ToolIdempotencyKey {
    tenant_id: TenantId,
    tool_name: String,
    tool_version: String,
    key: String,
}

/// High-assurance sandbox executing tools with schema validation, payload bounds, and idempotency cache.
///
/// The in-memory cache is a local-development/test implementation only. The
/// per-key lock prevents duplicate execution within this process; it is not a
/// substitute for a durable, cross-process idempotency transaction.
#[derive(Clone, Default)]
pub struct ToolExecutionSandbox {
    tools: Arc<RwLock<HashMap<String, RegisteredSandboxTool>>>,
    idempotency_cache:
        Arc<RwLock<HashMap<ToolIdempotencyKey, (serde_json::Value, ToolExecutionResult)>>>,
    idempotency_locks: Arc<Mutex<HashMap<ToolIdempotencyKey, Weak<Mutex<()>>>>>,
}

impl ToolExecutionSandbox {
    /// Obtain a single-flight lock for one scoped idempotency identity.
    /// Weak entries let unused locks be reclaimed instead of retaining one
    /// mutex forever for every distinct request key.
    async fn lock_for_idempotency_key(&self, key: &ToolIdempotencyKey) -> Arc<Mutex<()>> {
        let mut locks = self.idempotency_locks.lock().await;
        locks.retain(|_, lock| lock.strong_count() > 0);
        if let Some(lock) = locks.get(key).and_then(Weak::upgrade) {
            return lock;
        }
        let lock = Arc::new(Mutex::new(()));
        locks.insert(key.clone(), Arc::downgrade(&lock));
        lock
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a tool definition and executable handler into the sandbox.
    pub async fn register_tool(&self, definition: ToolDefinition, handler: ToolHandler) {
        let mut lock = self.tools.write().await;
        lock.insert(
            definition.tool_name.clone(),
            RegisteredSandboxTool {
                definition,
                handler,
            },
        );
    }

    /// Executes a tool request through the sandbox pipeline.
    pub async fn execute(
        &self,
        request: ToolExecutionRequest,
    ) -> Result<ToolExecutionResult, ToolError> {
        // 1. Resolve registered tool
        let (definition, handler) = {
            let lock = self.tools.read().await;
            let reg = lock
                .get(&request.tool_name)
                .ok_or_else(|| ToolError::ToolNotFound(request.tool_name.clone()))?;
            (reg.definition.clone(), Arc::clone(&reg.handler))
        };

        // 2. Validate argument payload byte size
        let payload_bytes = serde_json::to_vec(&request.arguments).unwrap_or_default();
        if payload_bytes.len() > definition.max_payload_bytes {
            return Err(ToolError::PayloadSizeExceeded {
                size: payload_bytes.len(),
                limit: definition.max_payload_bytes,
            });
        }

        // 3. Schema validation: input must match required fields
        if let Some(required_fields) = definition
            .input_schema
            .get("required")
            .and_then(|v| v.as_array())
        {
            for req in required_fields {
                if let Some(field_name) = req.as_str() {
                    if request.arguments.get(field_name).is_none() {
                        return Err(ToolError::SchemaValidationFailed {
                            tool: definition.tool_name.clone(),
                            details: format!("Missing required property '{field_name}'"),
                        });
                    }
                }
            }
        }

        // 4. Idempotency check. The key is scoped by tenant and the immutable
        // tool contract identity. A process-local per-key lock closes the race
        // where two concurrent calls both miss the cache before either stores.
        let scoped_idempotency_key =
            request
                .idempotency_key
                .as_ref()
                .map(|key| ToolIdempotencyKey {
                    tenant_id: request.tenant_id,
                    tool_name: definition.tool_name.clone(),
                    tool_version: definition.version.clone(),
                    key: key.clone(),
                });
        let _idempotency_guard = if let Some(ref cache_key) = scoped_idempotency_key {
            let lock = self.lock_for_idempotency_key(cache_key).await;
            Some(lock.lock_owned().await)
        } else {
            None
        };

        if let (Some(cache_key), Some(idem_key)) = (
            scoped_idempotency_key.as_ref(),
            request.idempotency_key.as_ref(),
        ) {
            let cache_lock = self.idempotency_cache.read().await;
            if let Some((cached_args, cached_res)) = cache_lock.get(cache_key) {
                if cached_args != &request.arguments {
                    return Err(ToolError::ConflictingIdempotencyKey(idem_key.clone()));
                }
                let mut res = cached_res.clone();
                // Preserve the current request's correlation identity. The
                // cached business outcome is replayed, but tracing/audit at
                // the caller boundary must identify this invocation rather
                // than pretending it is the original request.
                res.invocation_id = request.invocation_id.clone();
                res.cached_from_idempotency = true;
                return Ok(res);
            }
        }

        // 5. Execute handler
        let start = std::time::Instant::now();
        let output = handler(request.arguments.clone())?;
        let duration = start.elapsed().as_millis() as u64;

        let result = ToolExecutionResult {
            invocation_id: request.invocation_id.clone(),
            output,
            execution_duration_millis: duration,
            side_effect: definition.side_effect,
            cached_from_idempotency: false,
        };

        // 6. Record idempotency entry if key supplied. This remains a local
        // cache: production adapters must persist the same state atomically
        // with the tool's side effect and audit/outbox records.
        if let Some(cache_key) = scoped_idempotency_key {
            let mut cache_lock = self.idempotency_cache.write().await;
            cache_lock.insert(cache_key, (request.arguments, result.clone()));
        }

        Ok(result)
    }
}
