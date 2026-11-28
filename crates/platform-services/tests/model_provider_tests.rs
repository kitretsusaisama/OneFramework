//! Tests for Multi-Provider AI Model Abstraction (P13.2, P13-MODEL-001 to P13-MODEL-003).

use kernel::data::DataClassification;
use kernel::identity::TenantId;
use platform_services::ai::{
    ModelDescriptor, ModelError, ModelFuture, ModelInvocation, ModelProvider,
    ModelProviderRegistry, ModelResponse, ModelUsage,
};
use std::sync::Arc;

struct MockModelProvider {
    name: String,
    should_timeout: bool,
}

impl ModelProvider for MockModelProvider {
    fn provider_name(&self) -> &str {
        &self.name
    }

    fn check_health<'a>(&'a self) -> ModelFuture<'a, ()> {
        Box::pin(async move { Ok(()) })
    }

    fn invoke<'a>(
        &'a self,
        invocation: &'a ModelInvocation,
        descriptor: &'a ModelDescriptor,
    ) -> ModelFuture<'a, ModelResponse> {
        Box::pin(async move {
            if self.should_timeout {
                return Err(ModelError::ProviderOutcomeUnknown {
                    provider: self.name.clone(),
                    invocation_id: invocation.invocation_id.clone(),
                });
            }

            Ok(ModelResponse {
                invocation_id: invocation.invocation_id.clone(),
                model_id: descriptor.model_id.clone(),
                content: format!("Response from {} for: {}", self.name, invocation.prompt),
                usage: ModelUsage {
                    prompt_tokens: 15,
                    completion_tokens: 30,
                    cached_tokens: 0,
                    estimated_cost_micro_usd: 120,
                },
                latency_millis: 45,
            })
        })
    }
}

#[tokio::test]
async fn test_provider_registration_and_successful_dispatch() {
    let registry = ModelProviderRegistry::new();
    let provider = Arc::new(MockModelProvider {
        name: "mock-anthropic".to_string(),
        should_timeout: false,
    });
    registry.register_provider(provider).await;

    let descriptor = ModelDescriptor {
        model_id: "claude-3-5-sonnet".to_string(),
        provider_name: "mock-anthropic".to_string(),
        version: "20241022".to_string(),
        max_context_tokens: 200000,
        supports_streaming: true,
        supports_tools: true,
        data_classification_ceiling: DataClassification::Confidential,
        residency_region: Some("us-east-1".to_string()),
    };
    registry.register_model(descriptor).await;

    let invocation = ModelInvocation {
        invocation_id: "inv-9001".to_string(),
        tenant_id: TenantId::new(),
        model_id: "claude-3-5-sonnet".to_string(),
        prompt: "Summarize financial quarter".to_string(),
        temperature: Some(0.2),
        max_tokens: Some(500),
        timeout_millis: 5000,
        idempotency_key: Some("idem-key-1".to_string()),
    };

    let response = registry
        .dispatch(invocation, Some("us-east-1"))
        .await
        .expect("Invocation should succeed");

    assert_eq!(response.model_id, "claude-3-5-sonnet");
    assert!(response.content.contains("Response from mock-anthropic"));
    assert_eq!(response.usage.prompt_tokens, 15);
    assert_eq!(response.usage.completion_tokens, 30);
}

#[tokio::test]
async fn test_unregistered_model_and_provider_denials() {
    let registry = ModelProviderRegistry::new();
    let tenant = TenantId::new();

    // 1. Model not found
    let invocation = ModelInvocation {
        invocation_id: "inv-9002".to_string(),
        tenant_id: tenant,
        model_id: "non-existent-gpt-99".to_string(),
        prompt: "Hello".to_string(),
        temperature: None,
        max_tokens: None,
        timeout_millis: 1000,
        idempotency_key: None,
    };
    let err = registry.dispatch(invocation, None).await.unwrap_err();
    assert!(matches!(err, ModelError::ModelNotFound { model } if model == "non-existent-gpt-99"));

    // 2. Model registered but provider adapter missing
    let descriptor = ModelDescriptor {
        model_id: "gemini-1-5-pro".to_string(),
        provider_name: "unregistered-google".to_string(),
        version: "v1".to_string(),
        max_context_tokens: 1000000,
        supports_streaming: true,
        supports_tools: true,
        data_classification_ceiling: DataClassification::Internal,
        residency_region: None,
    };
    registry.register_model(descriptor).await;

    let invocation2 = ModelInvocation {
        invocation_id: "inv-9003".to_string(),
        tenant_id: tenant,
        model_id: "gemini-1-5-pro".to_string(),
        prompt: "Hello".to_string(),
        temperature: None,
        max_tokens: None,
        timeout_millis: 1000,
        idempotency_key: None,
    };
    let err2 = registry.dispatch(invocation2, None).await.unwrap_err();
    assert!(
        matches!(err2, ModelError::ProviderUnavailable { provider, .. } if provider == "unregistered-google")
    );
}

#[tokio::test]
async fn test_residency_violation_rejection() {
    let registry = ModelProviderRegistry::new();
    let provider = Arc::new(MockModelProvider {
        name: "mock-eu-provider".to_string(),
        should_timeout: false,
    });
    registry.register_provider(provider).await;

    let descriptor = ModelDescriptor {
        model_id: "llama-3-eu-isolated".to_string(),
        provider_name: "mock-eu-provider".to_string(),
        version: "70b".to_string(),
        max_context_tokens: 8192,
        supports_streaming: false,
        supports_tools: false,
        data_classification_ceiling: DataClassification::Restricted,
        residency_region: Some("eu-west-1".to_string()),
    };
    registry.register_model(descriptor).await;

    let invocation = ModelInvocation {
        invocation_id: "inv-9004".to_string(),
        tenant_id: TenantId::new(),
        model_id: "llama-3-eu-isolated".to_string(),
        prompt: "Classified EU query".to_string(),
        temperature: None,
        max_tokens: None,
        timeout_millis: 1000,
        idempotency_key: None,
    };

    // Caller is in US region, while model is restricted to EU
    let err = registry
        .dispatch(invocation, Some("us-east-1"))
        .await
        .unwrap_err();
    match err {
        ModelError::ResidencyViolation {
            model,
            allowed_region,
            target_region,
        } => {
            assert_eq!(model, "llama-3-eu-isolated");
            assert_eq!(allowed_region, "us-east-1");
            assert_eq!(target_region, "eu-west-1");
        }
        other => panic!("Expected ResidencyViolation, got {:?}", other),
    }
}

#[tokio::test]
async fn test_provider_timeout_treated_as_indeterminate_unknown_outcome() {
    let registry = ModelProviderRegistry::new();
    let provider = Arc::new(MockModelProvider {
        name: "slow-provider".to_string(),
        should_timeout: true,
    });
    registry.register_provider(provider).await;

    let descriptor = ModelDescriptor {
        model_id: "slow-gpt".to_string(),
        provider_name: "slow-provider".to_string(),
        version: "v1".to_string(),
        max_context_tokens: 4096,
        supports_streaming: false,
        supports_tools: false,
        data_classification_ceiling: DataClassification::Public,
        residency_region: None,
    };
    registry.register_model(descriptor).await;

    let invocation = ModelInvocation {
        invocation_id: "inv-timeout-1".to_string(),
        tenant_id: TenantId::new(),
        model_id: "slow-gpt".to_string(),
        prompt: "Heavy query".to_string(),
        temperature: None,
        max_tokens: None,
        timeout_millis: 100,
        idempotency_key: Some("idem-slow-1".to_string()),
    };

    let err = registry.dispatch(invocation, None).await.unwrap_err();
    assert!(
        matches!(err, ModelError::ProviderOutcomeUnknown { provider, invocation_id } if provider == "slow-provider" && invocation_id == "inv-timeout-1")
    );
}
