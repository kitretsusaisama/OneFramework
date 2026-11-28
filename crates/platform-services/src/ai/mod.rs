//! Autonomous agent, Model Context Protocol (MCP), and Multi-Provider AI services (P13.2).

pub mod mcp_host;
pub mod model_provider;
pub mod retrieval;
pub mod tool_sandbox;

pub use mcp_host::{
    McpRuntimeHost, McpToolCallRequest, McpToolCallResponse, McpToolDefinition,
};
pub use model_provider::{
    ModelDescriptor, ModelError, ModelFuture, ModelInvocation, ModelProvider,
    ModelProviderRegistry, ModelResponse, ModelUsage,
};
pub use retrieval::{GovernedRetrievalEngine, KnowledgeDocument, RetrievalQuery, RetrievalResult};
pub use tool_sandbox::{
    ToolDefinition, ToolError, ToolExecutionRequest, ToolExecutionResult,
    ToolExecutionSandbox, ToolHandler, ToolSideEffect,
};
