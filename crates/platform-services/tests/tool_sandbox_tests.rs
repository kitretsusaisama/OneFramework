//! Tests for Governed Tool Contracts & Sandbox Execution (P13.4, P13-TOOL-001 to P13-TOOL-003).

use kernel::agent::AgentIdentity;
use kernel::identity::TenantId;
use platform_services::ai::{
    ToolDefinition, ToolError, ToolExecutionRequest, ToolExecutionSandbox, ToolSideEffect,
};
use serde_json::json;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

#[tokio::test]
async fn test_tool_successful_execution_and_schema_validation() {
    let sandbox = ToolExecutionSandbox::new();

    let def = ToolDefinition {
        tool_name: "calculate_tax".to_string(),
        version: "1.0.0".to_string(),
        description: "Calculates jurisdiction tax on sales".to_string(),
        input_schema: json!({
            "type": "object",
            "required": ["amount", "jurisdiction"]
        }),
        output_schema: json!({
            "type": "object",
            "required": ["tax_due"]
        }),
        required_capability: "finance:calculate".to_string(),
        side_effect: ToolSideEffect::Deterministic,
        timeout_millis: 1000,
        max_payload_bytes: 4096,
    };

    let handler = Arc::new(|args: serde_json::Value| {
        let amount = args["amount"].as_f64().unwrap_or(0.0);
        let tax = amount * 0.08;
        Ok(json!({ "tax_due": tax }))
    });

    sandbox.register_tool(def, handler).await;

    // 1. Success execution
    let req = ToolExecutionRequest {
        invocation_id: "inv-tax-1".to_string(),
        agent_id: AgentIdentity::new(),
        tenant_id: TenantId::new(),
        tool_name: "calculate_tax".to_string(),
        arguments: json!({ "amount": 100.0, "jurisdiction": "NY" }),
        idempotency_key: None,
    };

    let res = sandbox
        .execute(req)
        .await
        .expect("Execution should succeed");
    assert_eq!(res.output["tax_due"], 8.0);
    assert_eq!(res.side_effect, ToolSideEffect::Deterministic);
    assert!(!res.cached_from_idempotency);

    // 2. Schema failure: missing "jurisdiction"
    let req_invalid = ToolExecutionRequest {
        invocation_id: "inv-tax-2".to_string(),
        agent_id: AgentIdentity::new(),
        tenant_id: TenantId::new(),
        tool_name: "calculate_tax".to_string(),
        arguments: json!({ "amount": 50.0 }),
        idempotency_key: None,
    };

    let err = sandbox.execute(req_invalid).await.unwrap_err();
    assert!(matches!(
        err,
        ToolError::SchemaValidationFailed { ref details, .. } if details.contains("jurisdiction")
    ));
}

#[tokio::test]
async fn test_payload_size_limit_enforcement() {
    let sandbox = ToolExecutionSandbox::new();

    let def = ToolDefinition {
        tool_name: "quick_echo".to_string(),
        version: "1.0.0".to_string(),
        description: "Small echo".to_string(),
        input_schema: json!({}),
        output_schema: json!({}),
        required_capability: "echo".to_string(),
        side_effect: ToolSideEffect::ReadOnly,
        timeout_millis: 500,
        max_payload_bytes: 50, // Strict 50-byte limit
    };

    let handler = Arc::new(|args| Ok(args));
    sandbox.register_tool(def, handler).await;

    // Payload > 50 bytes
    let large_payload = json!({
        "large_data": "a".repeat(200)
    });

    let req = ToolExecutionRequest {
        invocation_id: "inv-large".to_string(),
        agent_id: AgentIdentity::new(),
        tenant_id: TenantId::new(),
        tool_name: "quick_echo".to_string(),
        arguments: large_payload,
        idempotency_key: None,
    };

    let err = sandbox.execute(req).await.unwrap_err();
    assert!(matches!(err, ToolError::PayloadSizeExceeded { .. }));
}

#[tokio::test]
async fn test_idempotency_caching_and_duplicate_prevention() {
    let sandbox = ToolExecutionSandbox::new();
    let execution_counter = Arc::new(AtomicU32::new(0));

    let def = ToolDefinition {
        tool_name: "charge_credit_card".to_string(),
        version: "1.0.0".to_string(),
        description: "Charges customer card".to_string(),
        input_schema: json!({ "type": "object", "required": ["charge_id", "amount"] }),
        output_schema: json!({}),
        required_capability: "finance:charge".to_string(),
        side_effect: ToolSideEffect::Financial,
        timeout_millis: 3000,
        max_payload_bytes: 4096,
    };

    let counter_clone = Arc::clone(&execution_counter);
    let handler = Arc::new(move |_args| {
        counter_clone.fetch_add(1, Ordering::SeqCst);
        Ok(json!({ "status": "settled" }))
    });

    sandbox.register_tool(def, handler).await;

    let idempotency_key = "unique-order-token-7788".to_string();
    let tenant_id = TenantId::new();

    let req1 = ToolExecutionRequest {
        invocation_id: "inv-charge-1".to_string(),
        agent_id: AgentIdentity::new(),
        tenant_id,
        tool_name: "charge_credit_card".to_string(),
        arguments: json!({ "charge_id": "ch_123", "amount": 250 }),
        idempotency_key: Some(idempotency_key.clone()),
    };

    // First execution: handler executes
    let res1 = sandbox.execute(req1).await.expect("First run succeeds");
    assert_eq!(execution_counter.load(Ordering::SeqCst), 1);
    assert!(!res1.cached_from_idempotency);

    // Second execution with same idempotency key and same args: returns cached result without running handler again!
    let req2 = ToolExecutionRequest {
        invocation_id: "inv-charge-2".to_string(),
        agent_id: AgentIdentity::new(),
        tenant_id,
        tool_name: "charge_credit_card".to_string(),
        arguments: json!({ "charge_id": "ch_123", "amount": 250 }),
        idempotency_key: Some(idempotency_key.clone()),
    };

    let res2 = sandbox.execute(req2).await.expect("Second run succeeds");
    assert_eq!(execution_counter.load(Ordering::SeqCst), 1); // Handler was NOT executed again!
    assert!(res2.cached_from_idempotency);
    assert_eq!(res2.invocation_id, "inv-charge-2");

    // Third execution with same idempotency key but CONFLICTING arguments: fails closed!
    let req3 = ToolExecutionRequest {
        invocation_id: "inv-charge-3".to_string(),
        agent_id: AgentIdentity::new(),
        tenant_id,
        tool_name: "charge_credit_card".to_string(),
        arguments: json!({ "charge_id": "ch_123", "amount": 9999 }), // Altered amount!
        idempotency_key: Some(idempotency_key.clone()),
    };

    let err3 = sandbox.execute(req3).await.unwrap_err();
    assert!(matches!(err3, ToolError::ConflictingIdempotencyKey(_)));
}

#[test]
fn test_side_effect_risk_tiers() {
    assert!(!ToolSideEffect::ReadOnly.requires_approval());
    assert!(!ToolSideEffect::Deterministic.requires_approval());
    assert!(ToolSideEffect::NonIdempotentMutation.requires_approval());
    assert!(ToolSideEffect::Administrative.requires_approval());
    assert!(ToolSideEffect::Financial.requires_approval());
}

#[tokio::test]
async fn idempotency_tokens_are_isolated_between_tenants() {
    let sandbox = ToolExecutionSandbox::new();
    let execution_counter = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&execution_counter);
    sandbox
        .register_tool(
            ToolDefinition {
                tool_name: "tenant_report".to_string(),
                version: "2.1.0".to_string(),
                description: "Returns a tenant-scoped report".to_string(),
                input_schema: json!({ "type": "object" }),
                output_schema: json!({}),
                required_capability: "reports:read".to_string(),
                side_effect: ToolSideEffect::ReadOnly,
                timeout_millis: 1000,
                max_payload_bytes: 4096,
            },
            Arc::new(move |_| {
                let run = counter.fetch_add(1, Ordering::SeqCst) + 1;
                Ok(json!({ "run": run }))
            }),
        )
        .await;

    let key = Some("same-client-token".to_string());
    let args = json!({ "report": "monthly" });
    let tenant_a = ToolExecutionRequest {
        invocation_id: "tenant-a-invocation".to_string(),
        agent_id: AgentIdentity::new(),
        tenant_id: TenantId::new(),
        tool_name: "tenant_report".to_string(),
        arguments: args.clone(),
        idempotency_key: key.clone(),
    };
    let tenant_b = ToolExecutionRequest {
        invocation_id: "tenant-b-invocation".to_string(),
        agent_id: AgentIdentity::new(),
        tenant_id: TenantId::new(),
        tool_name: "tenant_report".to_string(),
        arguments: args,
        idempotency_key: key,
    };

    let a = sandbox.execute(tenant_a).await.expect("tenant A succeeds");
    let b = sandbox.execute(tenant_b).await.expect("tenant B succeeds");

    assert_eq!(execution_counter.load(Ordering::SeqCst), 2);
    assert_eq!(a.output["run"], 1);
    assert_eq!(b.output["run"], 2);
    assert!(!b.cached_from_idempotency);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_same_tenant_tool_key_executes_only_once_in_process() {
    let sandbox = ToolExecutionSandbox::new();
    let execution_counter = Arc::new(AtomicU32::new(0));
    let counter = Arc::clone(&execution_counter);
    sandbox
        .register_tool(
            ToolDefinition {
                tool_name: "idempotent_write".to_string(),
                version: "1.0.0".to_string(),
                description: "Idempotent write fixture".to_string(),
                input_schema: json!({ "type": "object" }),
                output_schema: json!({}),
                required_capability: "fixture:write".to_string(),
                side_effect: ToolSideEffect::IdempotentMutation,
                timeout_millis: 1000,
                max_payload_bytes: 4096,
            },
            Arc::new(move |_| {
                counter.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(20));
                Ok(json!({ "written": true }))
            }),
        )
        .await;

    let tenant = TenantId::new();
    let key = Some("same-process-concurrent-key".to_string());
    let first = ToolExecutionRequest {
        invocation_id: "concurrent-1".to_string(),
        agent_id: AgentIdentity::new(),
        tenant_id: tenant,
        tool_name: "idempotent_write".to_string(),
        arguments: json!({ "record": 42 }),
        idempotency_key: key.clone(),
    };
    let second = ToolExecutionRequest {
        invocation_id: "concurrent-2".to_string(),
        agent_id: AgentIdentity::new(),
        tenant_id: tenant,
        tool_name: "idempotent_write".to_string(),
        arguments: json!({ "record": 42 }),
        idempotency_key: key,
    };

    let (first_result, second_result) =
        tokio::join!(sandbox.execute(first), sandbox.execute(second));
    first_result.expect("first concurrent request succeeds");
    second_result.expect("second concurrent request succeeds");
    assert_eq!(execution_counter.load(Ordering::SeqCst), 1);
}
