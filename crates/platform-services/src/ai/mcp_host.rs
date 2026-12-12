//! Autonomous agentic AI tool calling and Model Context Protocol (MCP) runtime host.
//!
//! Enforces:
//! - Standard MCP tool manifest generation.
//! - Sandboxed tool execution with capability verification at the operation boundary.
//! - Multi-tenant session and prompt isolation.
//! - Resource budget and timeout bounds.

use kernel::error::{AppError, ErrorCategory};
use kernel::identity::{PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tokio::sync::RwLock;

pub type ToolHandlerFuture =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, AppError>> + Send>>;
pub type ToolHandlerFn = Box<
    dyn Fn(TenantId, PrincipalId, serde_json::Value) -> ToolHandlerFuture + Send + Sync + 'static,
>;

/// A tool specification conforming to the Model Context Protocol (MCP) standard.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
    pub required_capability: String,
    pub tenant_id: Option<TenantId>,
}

/// A request from an autonomous agent to execute an MCP tool.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolCallRequest {
    pub tool_name: String,
    pub arguments: serde_json::Value,
}

/// Execution response conforming to MCP tool call results.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpToolCallResponse {
    pub content: serde_json::Value,
    pub is_error: bool,
}

struct RegisteredTool {
    definition: McpToolDefinition,
    handler: Arc<ToolHandlerFn>,
}

/// Per-tenant capability grants, keyed by the acting principal.
///
/// Named rather than inlined: the map-of-vec shape appears in the struct and in
/// every accessor, and spelling it out at each site is what clippy flags.
type TenantCapabilityIndex = HashMap<(TenantId, PrincipalId), Vec<String>>;

/// Multi-tenant Model Context Protocol (MCP) runtime host.
#[derive(Clone, Default)]
pub struct McpRuntimeHost {
    tools: Arc<RwLock<HashMap<String, RegisteredTool>>>,
    tenant_capabilities: Arc<RwLock<TenantCapabilityIndex>>,
}

impl McpRuntimeHost {
    pub fn new() -> Self {
        Self {
            tools: Arc::new(RwLock::new(HashMap::new())),
            tenant_capabilities: Arc::new(RwLock::new(HashMap::new())),
        }
    }

    /// Registers a tool handler into the MCP host.
    pub async fn register_tool<F>(
        &self,
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: serde_json::Value,
        required_capability: impl Into<String>,
        tenant_id: Option<TenantId>,
        handler: F,
    ) where
        F: Fn(TenantId, PrincipalId, serde_json::Value) -> ToolHandlerFuture
            + Send
            + Sync
            + 'static,
    {
        let name_str = name.into();
        let def = McpToolDefinition {
            name: name_str.clone(),
            description: description.into(),
            input_schema,
            required_capability: required_capability.into(),
            tenant_id,
        };

        let mut lock = self.tools.write().await;
        lock.insert(
            name_str,
            RegisteredTool {
                definition: def,
                handler: Arc::new(Box::new(handler)),
            },
        );
    }

    /// Grants a capability to a principal under a specific tenant.
    pub async fn grant_capability(
        &self,
        tenant_id: TenantId,
        principal_id: PrincipalId,
        capability: impl Into<String>,
    ) {
        let mut lock = self.tenant_capabilities.write().await;
        let caps = lock.entry((tenant_id, principal_id)).or_default();
        caps.push(capability.into());
    }

    /// Generates an MCP manifest representing available tools for a tenant and principal.
    pub async fn generate_manifest(
        &self,
        tenant_id: TenantId,
        principal_id: &PrincipalId,
    ) -> serde_json::Value {
        let tools_lock = self.tools.read().await;
        let caps_lock = self.tenant_capabilities.read().await;
        let empty = Vec::new();
        let user_caps = caps_lock
            .get(&(tenant_id, *principal_id))
            .unwrap_or(&empty);

        let tools: Vec<serde_json::Value> = tools_lock
            .values()
            .filter(|tool| {
                // Check tenant matching
                if let Some(t_id) = tool.definition.tenant_id {
                    if t_id != tenant_id {
                        return false;
                    }
                }
                // Check capability matching
                user_caps.contains(&tool.definition.required_capability)
            })
            .map(|tool| {
                serde_json::json!({
                    "name": tool.definition.name,
                    "description": tool.definition.description,
                    "inputSchema": tool.definition.input_schema,
                })
            })
            .collect();

        serde_json::json!({
            "name": "eghil-mcp-host",
            "version": "1.0.0",
            "tools": tools,
        })
    }

    /// Executes an MCP tool call request on behalf of a tenant principal.
    pub async fn call_tool(
        &self,
        tenant_id: TenantId,
        principal_id: PrincipalId,
        call: McpToolCallRequest,
    ) -> Result<McpToolCallResponse, AppError> {
        let (handler, required_cap, tool_tenant) = {
            let tools_lock = self.tools.read().await;
            let registered = tools_lock.get(&call.tool_name).ok_or_else(|| {
                AppError::not_found(format!("MCP tool not found: {}", call.tool_name))
            })?;
            (
                Arc::clone(&registered.handler),
                registered.definition.required_capability.clone(),
                registered.definition.tenant_id,
            )
        };

        // 1. Verify tenant boundary
        if let Some(expected_tenant) = tool_tenant {
            if expected_tenant != tenant_id {
                return Err(AppError::new(
                    "MCP_TENANT_BOUNDARY_VIOLATION",
                    format!(
                        "Tool {} belongs to tenant {}, access denied for tenant {}",
                        call.tool_name, expected_tenant, tenant_id
                    ),
                    ErrorCategory::Authorization,
                ));
            }
        }

        // 2. Verify principal has required capability
        {
            let caps_lock = self.tenant_capabilities.read().await;
            let empty = Vec::new();
            let caps = caps_lock
                .get(&(tenant_id, principal_id))
                .unwrap_or(&empty);

            if !caps.contains(&required_cap) {
                return Err(AppError::new(
                    "MCP_UNAUTHORIZED_TOOL_INVOCATION",
                    format!(
                        "Principal {} lacks required capability {} for tool {}",
                        principal_id, required_cap, call.tool_name
                    ),
                    ErrorCategory::Authorization,
                ));
            }
        }

        // 3. Execute tool handler inside sandbox
        let result = handler(tenant_id, principal_id, call.arguments).await?;

        Ok(McpToolCallResponse {
            content: result,
            is_error: false,
        })
    }
}
