//! Integration tests for Autonomous Agentic AI Tool Calling & MCP Runtime Host (P9.4).

use kernel::identity::{PrincipalId, TenantId};
use platform_services::ai::{McpRuntimeHost, McpToolCallRequest};
use serde_json::json;

#[tokio::test]
async fn test_mcp_tool_manifest_generation() {
    let host = McpRuntimeHost::new();
    let tenant_id = TenantId::new();
    let principal = PrincipalId::new();

    // Register a clinical lookup tool
    host.register_tool(
        "lookup_patient",
        "Retrieves summary clinical history for a patient ID",
        json!({
            "type": "object",
            "properties": {
                "patient_id": {"type": "string"}
            },
            "required": ["patient_id"]
        }),
        "clinical.read",
        Some(tenant_id),
        |_tenant, _principal, args| {
            Box::pin(async move {
                let p_id = args["patient_id"].as_str().unwrap_or_default();
                Ok(json!({"patient_id": p_id, "status": "active", "allergies": ["penicillin"]}))
            })
        },
    )
    .await;

    // Grant capability to principal
    host.grant_capability(tenant_id, principal.clone(), "clinical.read")
        .await;

    let manifest = host.generate_manifest(tenant_id, &principal).await;
    assert_eq!(manifest["name"], "kelson-mcp-host");
    let tools = manifest["tools"]
        .as_array()
        .expect("Tools list in manifest");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0]["name"], "lookup_patient");
}

#[tokio::test]
async fn test_mcp_sandboxed_tool_execution() {
    let host = McpRuntimeHost::new();
    let tenant_id = TenantId::new();
    let principal = PrincipalId::new();

    host.register_tool(
        "calculate_dosage",
        "Calculates pharmaceutical dosage based on patient weight",
        json!({
            "type": "object",
            "properties": {
                "weight_kg": {"type": "number"},
                "mg_per_kg": {"type": "number"}
            }
        }),
        "prescriptions.write",
        Some(tenant_id),
        |_tenant, _principal, args| {
            Box::pin(async move {
                let weight = args["weight_kg"].as_f64().unwrap_or(0.0);
                let mg_per_kg = args["mg_per_kg"].as_f64().unwrap_or(0.0);
                let total_mg = weight * mg_per_kg;
                Ok(json!({"recommended_total_mg": total_mg}))
            })
        },
    )
    .await;

    host.grant_capability(tenant_id, principal.clone(), "prescriptions.write")
        .await;

    let call = McpToolCallRequest {
        tool_name: "calculate_dosage".into(),
        arguments: json!({"weight_kg": 70.0, "mg_per_kg": 5.0}),
    };

    let res = host.call_tool(tenant_id, principal, call).await.unwrap();
    assert!(!res.is_error);
    assert_eq!(res.content["recommended_total_mg"], 350.0);
}

#[tokio::test]
async fn test_mcp_tenant_isolation_and_unauthorized_call_rejected() {
    let host = McpRuntimeHost::new();
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();
    let attacker = PrincipalId::new();

    host.register_tool(
        "tenant_a_tool",
        "Confidential tool for Tenant A",
        json!({}),
        "confidential.access",
        Some(tenant_a),
        |_tenant, _principal, _args| {
            Box::pin(async move { Ok(json!({"secret": "TENANT_A_DATA"})) })
        },
    )
    .await;

    // Attacker belonging to Tenant B calls tool owned by Tenant A
    let call = McpToolCallRequest {
        tool_name: "tenant_a_tool".into(),
        arguments: json!({}),
    };

    let err = host
        .call_tool(tenant_b, attacker, call)
        .await
        .expect_err("Cross-tenant tool execution must be rejected");

    assert_eq!(err.code, "MCP_TENANT_BOUNDARY_VIOLATION");
}
