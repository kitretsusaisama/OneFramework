//! Pluggable Multi-Provider AI Model Abstraction and Registry (P13.2).

use kernel::data::DataClassification;
use kernel::identity::TenantId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::RwLock;

/// Future type for asynchronous provider calls, ensuring dyn compatibility without extra macros.
pub type ModelFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, ModelError>> + Send + 'a>>;

/// Typed error taxonomy for AI model providers and invocations.
#[derive(Debug, Error, PartialEq, Eq, Clone, Serialize, Deserialize)]
pub enum ModelError {
    #[error("MODEL_PROVIDER_UNAVAILABLE: Model provider '{provider}' is unreachable: {details}")]
    ProviderUnavailable { provider: String, details: String },

    #[error("MODEL_RATE_LIMITED: Rate limit exceeded for provider '{provider}': retry after {retry_after_secs:?}s")]
    ProviderRateLimited {
        provider: String,
        retry_after_secs: Option<u64>,
    },

    #[error("MODEL_AUTH_FAILED: Authentication failed for provider '{provider}'")]
    AuthenticationFailed { provider: String },

    #[error("MODEL_NOT_FOUND: Model '{model}' not found in registry")]
    ModelNotFound { model: String },

    #[error("MODEL_CONTEXT_EXCEEDED: Prompt token count {tokens} exceeds model limit of {limit}")]
    ContextLimitExceeded { tokens: usize, limit: usize },

    #[error("MODEL_OUTCOME_UNKNOWN: Provider '{provider}' timed out after dispatch; outcome is indeterminate and requires reconciliation")]
    ProviderOutcomeUnknown {
        provider: String,
        invocation_id: String,
    },

    #[error("MODEL_RESIDENCY_VIOLATION: Model '{model}' violates residency policy: allowed '{allowed_region}', actual '{target_region}'")]
    ResidencyViolation {
        model: String,
        allowed_region: String,
        target_region: String,
    },

    #[error("MODEL_BUDGET_EXCEEDED: Invocation blocked because tenant '{tenant_id}' has exhausted its AI budget")]
    BudgetExceeded { tenant_id: String },

    #[error("MODEL_RESPONSE_INVALID: Malformed or unparseable response from provider '{provider}': {details}")]
    ResponseInvalid { provider: String, details: String },
}

/// Metadata and operational limits for an AI model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelDescriptor {
    pub model_id: String,
    pub provider_name: String,
    pub version: String,
    pub max_context_tokens: usize,
    pub supports_streaming: bool,
    pub supports_tools: bool,
    pub data_classification_ceiling: DataClassification,
    pub residency_region: Option<String>,
}

/// Usage accounting for a single model completion or embedding call.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelUsage {
    pub prompt_tokens: usize,
    pub completion_tokens: usize,
    pub cached_tokens: usize,
    pub estimated_cost_micro_usd: u64,
}

/// An invocation request to a model provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInvocation {
    pub invocation_id: String,
    pub tenant_id: TenantId,
    pub model_id: String,
    pub prompt: String,
    pub temperature: Option<f32>,
    pub max_tokens: Option<usize>,
    pub timeout_millis: u64,
    pub idempotency_key: Option<String>,
}

/// A validated response from a model provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelResponse {
    pub invocation_id: String,
    pub model_id: String,
    pub content: String,
    pub usage: ModelUsage,
    pub latency_millis: u64,
}

/// Core pluggable abstraction for model providers (OpenAI, Anthropic, Bedrock, Ollama, vLLM).
pub trait ModelProvider: Send + Sync {
    /// Returns the stable provider name (e.g. "openai", "bedrock", "local-vllm").
    fn provider_name(&self) -> &str;

    /// Checks provider health and connectivity.
    fn check_health<'a>(&'a self) -> ModelFuture<'a, ()>;

    /// Executes an invocation against the provider with timeout and outcome tracking.
    fn invoke<'a>(
        &'a self,
        invocation: &'a ModelInvocation,
        descriptor: &'a ModelDescriptor,
    ) -> ModelFuture<'a, ModelResponse>;
}

/// Multi-tenant registry managing models, providers, and fail-closed routing.
#[derive(Clone, Default)]
pub struct ModelProviderRegistry {
    providers: Arc<RwLock<HashMap<String, Arc<dyn ModelProvider>>>>,
    descriptors: Arc<RwLock<HashMap<String, ModelDescriptor>>>,
}

impl ModelProviderRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a provider adapter into the registry.
    pub async fn register_provider(&self, provider: Arc<dyn ModelProvider>) {
        let mut lock = self.providers.write().await;
        lock.insert(provider.provider_name().to_string(), provider);
    }

    /// Registers a model descriptor into the registry.
    pub async fn register_model(&self, descriptor: ModelDescriptor) {
        let mut lock = self.descriptors.write().await;
        lock.insert(descriptor.model_id.clone(), descriptor);
    }

    /// Dispatches an invocation to the designated model provider with pre-flight checks.
    pub async fn dispatch(
        &self,
        invocation: ModelInvocation,
        allowed_residency_region: Option<&str>,
    ) -> Result<ModelResponse, ModelError> {
        // 1. Resolve model descriptor
        let descriptor = {
            let desc_lock = self.descriptors.read().await;
            desc_lock
                .get(&invocation.model_id)
                .cloned()
                .ok_or_else(|| ModelError::ModelNotFound {
                    model: invocation.model_id.clone(),
                })?
        };

        // 2. Validate residency bounds
        if let (Some(model_reg), Some(allowed_reg)) =
            (&descriptor.residency_region, allowed_residency_region)
        {
            if model_reg != allowed_reg {
                return Err(ModelError::ResidencyViolation {
                    model: descriptor.model_id.clone(),
                    allowed_region: allowed_reg.to_string(),
                    target_region: model_reg.clone(),
                });
            }
        }

        // 3. Resolve provider adapter
        let provider = {
            let prov_lock = self.providers.read().await;
            prov_lock
                .get(&descriptor.provider_name)
                .cloned()
                .ok_or_else(|| ModelError::ProviderUnavailable {
                    provider: descriptor.provider_name.clone(),
                    details: "Provider adapter not registered".to_string(),
                })?
        };

        // 4. Execute invocation
        provider.invoke(&invocation, &descriptor).await
    }
}
