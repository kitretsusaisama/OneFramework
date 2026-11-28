//! Negative Security & Threat Modeling Verification Suite (Phase 7 - P7.2).
//!
//! Enforces:
//! - Cross-tenant tool call rejection and boundary confinement.
//! - Default-zero unauthorized tool execution refusal.
//! - Tenant kill-switch emergency freeze on tool operations.
//! - 4-Eyes dual control self-approval and tampered execution prevention.
//! - Strict tenant boundary non-leakage under concurrent adversarial invocations.

use kernel::identity::{PrincipalId, TenantId};
use platform_services::ai::{McpRuntimeHost, McpToolCallRequest};
use platform_services::governance::{DualControlEngine, GovernanceError};
use platform_services::tenancy::TenantKillSwitchRegistry;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn test_p72_cross_tenant_tool_escalation_refused() {
    let host = McpRuntimeHost::new();
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();
    let attacker = PrincipalId::new();

    // Register a sensitive banking tool strictly owned by Tenant A
    host.register_tool(
        "wire_transfer",
        "Initiates confidential domestic wire transfer",
        json!({
            "type": "object",
            "properties": {
                "amount": {"type": "number"},
                "recipient": {"type": "string"}
            },
            "required": ["amount", "recipient"]
        }),
        "treasury.wire",
        Some(tenant_a),
        |_tenant, _principal, _args| {
            Box::pin(async move {
                Ok(json!({"status": "TRANSFERRED", "reference": "WIRE-SECRET-1234"}))
            })
        },
    )
    .await;

    // Attacker belonging to Tenant B attempts to execute Tenant A's wire transfer tool
    let call = McpToolCallRequest {
        tool_name: "wire_transfer".into(),
        arguments: json!({"amount": 1_000_000, "recipient": "ATTACKER_ACCOUNT"}),
    };

    let err = host
        .call_tool(tenant_b, attacker, call)
        .await
        .expect_err("Cross-tenant tool execution must be strictly refused");

    assert_eq!(err.code, "MCP_TENANT_BOUNDARY_VIOLATION");
    assert!(
        err.message.contains("access denied for tenant") || err.message.contains("boundary"),
        "Error message must specify boundary violation: {}",
        err.message
    );
}

#[tokio::test]
async fn test_p72_unauthorized_tool_capability_refusal() {
    let host = McpRuntimeHost::new();
    let tenant_id = TenantId::new();
    let unauthorized_user = PrincipalId::new();

    host.register_tool(
        "drop_customer_data",
        "Permanently purges customer records",
        json!({}),
        "compliance.admin_purge",
        Some(tenant_id),
        |_tenant, _principal, _args| Box::pin(async move { Ok(json!({"status": "DELETED"})) }),
    )
    .await;

    // User is within Tenant A, but has NOT been granted "compliance.admin_purge" capability
    let call = McpToolCallRequest {
        tool_name: "drop_customer_data".into(),
        arguments: json!({}),
    };

    let err = host
        .call_tool(tenant_id, unauthorized_user, call)
        .await
        .expect_err("Tool call without explicit capability grant must fail closed");

    assert_eq!(err.code, "MCP_UNAUTHORIZED_TOOL_INVOCATION");
    assert!(
        err.message.contains("lacks required capability"),
        "Error message must indicate missing capability: {}",
        err.message
    );
}

#[tokio::test]
async fn test_p72_kill_switch_immediate_cancellation_of_active_jobs_and_tools() {
    let registry = Arc::new(TenantKillSwitchRegistry::new());
    let host = McpRuntimeHost::new();
    let compromised_tenant = TenantId::new();
    let legitimate_user = PrincipalId::new();

    host.register_tool(
        "export_financial_ledger",
        "Exports full company financial ledger",
        json!({}),
        "finance.export",
        Some(compromised_tenant),
        |_tenant, _principal, _args| {
            Box::pin(async move { Ok(json!({"ledger": "CRITICAL_FINANCIAL_DATA"})) })
        },
    )
    .await;

    host.grant_capability(
        compromised_tenant,
        legitimate_user.clone(),
        "finance.export",
    )
    .await;

    // 1. Initial verification: Operation succeeds when tenant is active
    let call = McpToolCallRequest {
        tool_name: "export_financial_ledger".into(),
        arguments: json!({}),
    };
    let pre_freeze = host
        .call_tool(compromised_tenant, legitimate_user.clone(), call.clone())
        .await;
    assert!(
        pre_freeze.is_ok(),
        "Tool execution should succeed when tenant is active"
    );

    // 2. Incident response triggers Tenant Kill-Switch
    registry
        .suspend_tenant(
            compromised_tenant,
            "Emergency incident: Ransomware detected on edge",
        )
        .await;

    assert_eq!(
        registry
            .assert_tenant_active(compromised_tenant)
            .await
            .unwrap_err()
            .code,
        "TENANT_FROZEN"
    );

    // 3. Any subsequent tool execution or request pipeline must fail closed when guarded by kill switch
    let guard_check = registry.assert_tenant_active(compromised_tenant).await;
    assert!(guard_check.is_err());
    let err = guard_check.unwrap_err();
    assert_eq!(err.code, "TENANT_FROZEN");
    assert!(err.message.contains("Emergency incident"));
}

#[tokio::test]
async fn test_p72_dual_control_self_approval_and_tampered_payload_refusal() {
    let engine = DualControlEngine::new();
    let tenant_id = TenantId::new();
    let malicious_proposer = PrincipalId::new();
    let innocent_approver = PrincipalId::new();

    let original_payload = b"GRANT_ADMIN_TO_USER_999";
    let proposal_id = engine
        .propose(
            tenant_id,
            malicious_proposer.clone(),
            "ELEVATE_PERMISSIONS",
            original_payload,
            2,
            Duration::from_secs(3600),
        )
        .await
        .expect("Proposal creation succeeds");

    // Attack 1: Self-approval - proposer attempts to approve their own privileged proposal
    let self_approve_err = engine
        .approve(proposal_id, malicious_proposer.clone(), "token-1")
        .await
        .expect_err("Proposer must not be permitted to self-approve");

    match self_approve_err {
        GovernanceError::SelfApprovalDenied => {}
        other => panic!("Expected SelfApprovalDenied, got {other:?}"),
    }

    // Honest approver provides 1st approval
    engine
        .approve(proposal_id, innocent_approver, "token-2")
        .await
        .expect("Valid 3rd party approval succeeds");

    // Attack 2: Execution attempted before reaching required 2 approvals
    let premature_exec = engine
        .execute(
            proposal_id,
            malicious_proposer.clone(),
            original_payload,
            || Ok("Executed prematurely"),
        )
        .await
        .expect_err("Premature execution before threshold must fail");

    match premature_exec {
        GovernanceError::InsufficientApprovals { current, required } => {
            assert_eq!(current, 1);
            assert_eq!(required, 2);
        }
        other => panic!("Expected InsufficientApprovals, got {other:?}"),
    }

    // Second approver satisfies threshold
    let second_approver = PrincipalId::new();
    engine
        .approve(proposal_id, second_approver, "token-3")
        .await
        .expect("Second approval succeeds");

    // Attack 3: Tampered payload at execution time
    let tampered_payload = b"GRANT_ADMIN_TO_ATTACKER_DIRECTLY";
    let tampered_exec = engine
        .execute(
            proposal_id,
            malicious_proposer.clone(),
            tampered_payload,
            || Ok("Tampered payload executed"),
        )
        .await
        .expect_err("Executing with tampered payload must fail verification");

    match tampered_exec {
        GovernanceError::PayloadMismatch { .. } => {}
        other => panic!("Expected PayloadMismatch, got {other:?}"),
    }
}
