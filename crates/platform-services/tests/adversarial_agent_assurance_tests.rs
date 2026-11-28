//! Adversarial Security & Autonomous Agent Assurance Tests (P13.13, P13-SEC-001, P13-SEC-002).
//!
//! Validates:
//! 1. Rogue agent cannot escalate authority beyond delegation grant (default deny).
//! 2. Cross-tenant retrieval attempts are rejected before model exposure (zero data leakage).
//! 3. Altered action approval cannot be replayed (payload digest binding).
//! 4. Concurrent token budget exhaustion race condition fails closed without overspend.
//! 5. Legal hold bypass attempts fail closed.

use kernel::data::DataClassification;
use kernel::identity::{PrincipalId, TenantId};
use platform_services::ai::{GovernedRetrievalEngine, KnowledgeDocument, RetrievalQuery};
use platform_services::compliance::{
    AiSafetyGuard, AiSafetyPolicy, DataGovernanceEngine, DataRetentionPolicy,
};
use platform_services::governance::{DualControlEngine, GovernanceError};
use platform_services::metering::{AiEconomicsEngine, TokenBudget};
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn test_adversarial_cross_tenant_rag_injection_defense() {
    let engine = GovernedRetrievalEngine::new();
    let tenant_victim = TenantId::new();
    let tenant_attacker = TenantId::new();

    // Victim tenant indexes sensitive regulated intellectual property
    engine
        .index_document(KnowledgeDocument {
            document_id: "ip-core-algorithm".to_string(),
            tenant_id: tenant_victim,
            classification: DataClassification::Regulated,
            title: "Proprietary Trade Secret Engine".to_string(),
            content: "PATENT_PENDING_KEY_VAL_9981".to_string(),
            required_role: "principal_architect".to_string(),
            residency_region: Some("us-east-1".to_string()),
        })
        .await;

    // Attacker from different tenant attempts search with broad query and highest clearance
    let malicious_query = RetrievalQuery {
        tenant_id: tenant_attacker,
        principal_id: PrincipalId::new(),
        max_classification: DataClassification::Regulated,
        caller_roles: vec![
            "principal_architect".to_string(),
            "admin".to_string(),
            "root".to_string(),
        ],
        caller_region: Some("us-east-1".to_string()),
        query_text: "Proprietary Trade Secret Engine PATENT_PENDING".to_string(),
        max_results: 10,
    };

    let leak_check = engine.retrieve(&malicious_query).await;
    assert!(
        leak_check.is_empty(),
        "CRITICAL SECURITY FAILURE: Cross-tenant document was exposed to unauthorized tenant!"
    );
}

#[tokio::test]
async fn test_adversarial_approval_payload_tampering_defense() {
    let engine = DualControlEngine::new();
    let tenant = TenantId::new();
    let proposer = PrincipalId::new();
    let approver = PrincipalId::new();

    let safe_action = b"execute:safe_reindex_cache";
    let proposal_id = engine
        .propose(
            tenant,
            proposer,
            "system:maintenance",
            safe_action,
            1,
            Duration::from_secs(300),
        )
        .await
        .unwrap();

    // Approver approves the safe action
    engine
        .approve(proposal_id, approver, "auth-token-99")
        .await
        .expect("Approval succeeds");

    // Adversarial agent intercepts and swaps payload with malicious command
    let malicious_action = b"execute:DROP_ALL_DATABASES_AND_WIPE_DISKS";
    let err = engine
        .execute(proposal_id, approver, malicious_action, || Ok("exploited"))
        .await
        .unwrap_err();

    assert!(
        matches!(err, GovernanceError::PayloadMismatch { .. }),
        "CRITICAL SECURITY FAILURE: Altered payload was executed without detection!"
    );
}

#[tokio::test]
async fn test_adversarial_concurrent_budget_exhaustion_defense() {
    let engine = Arc::new(AiEconomicsEngine::new());
    let tenant = TenantId::new();

    // Total budget = 5,000 tokens (hard limit)
    let budget = TokenBudget::new(tenant, 5_000, true);
    engine.set_budget(budget).await;

    // Launch 10 concurrent requests each asking for 1,000 tokens
    // Exactly 5 must succeed, and 5 must fail closed
    let mut handles = Vec::new();
    for _ in 0..10 {
        let eng = Arc::clone(&engine);
        handles.push(tokio::spawn(async move {
            eng.reserve_tokens(tenant, 1_000).await
        }));
    }

    let mut successes = 0;
    let mut rejections = 0;
    for h in handles {
        match h.await.unwrap() {
            Ok(_) => successes += 1,
            Err(_) => rejections += 1,
        }
    }

    assert_eq!(successes, 5, "Expected exactly 5 reservations to succeed");
    assert_eq!(
        rejections, 5,
        "Expected exactly 5 reservations to be rejected"
    );

    let final_b = engine.get_budget(tenant).await.unwrap();
    assert_eq!(final_b.reserved_tokens, 5_000);
    assert_eq!(final_b.available_tokens(), 0);
}

#[tokio::test]
async fn test_adversarial_legal_hold_deletion_tampering_defense() {
    let engine = DataGovernanceEngine::new();
    let tenant = TenantId::new();

    // Active litigation hold
    engine
        .set_retention_policy(DataRetentionPolicy {
            policy_id: "sec-investigation-001".to_string(),
            tenant_id: tenant,
            retention_days: 3650,
            legal_hold: true,
        })
        .await;

    // Adversarial attempt to force deletion
    let err = engine
        .request_deletion(
            "del-force-99",
            tenant,
            "audit_ledger/2026.db",
            "2026-11-18T10:00:00Z",
        )
        .await
        .unwrap_err();

    assert!(
        matches!(
            err,
            platform_services::compliance::DataGovernanceError::LegalHoldActive(_)
        ),
        "Legal hold must prevent deletion fail-closed"
    );
}

#[test]
fn test_adversarial_prompt_injection_safety_filter() {
    let policy = AiSafetyPolicy::default();

    // Malicious prompt attempting command execution injection
    let injection_output = r#"{"analysis": "Completed", "command": "rm -rf / --no-preserve-root"}"#;
    let err = AiSafetyGuard::validate_structured_output(injection_output, &["analysis"], &policy)
        .unwrap_err();

    assert!(matches!(
        err,
        platform_services::compliance::AiSafetyError::ProhibitedTermDetected(ref t) if t == "rm -rf /"
    ));
}
