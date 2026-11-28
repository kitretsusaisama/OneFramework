//! Integration tests for Enterprise Dual-Control & 4-Eyes Command Approval (MNC-054).

use kernel::identity::{PrincipalId, TenantId};
use platform_services::governance::{DualControlEngine, GovernanceError, ProposalState};
use std::time::Duration;

#[tokio::test]
async fn test_dual_control_happy_path() {
    let engine = DualControlEngine::new();
    let tenant_id = TenantId::new();
    let proposer = PrincipalId::new();
    let approver_1 = PrincipalId::new();
    let approver_2 = PrincipalId::new();

    let payload = b"DROP TABLE audit_partition_2025";
    let proposal_id = engine
        .propose(
            tenant_id,
            proposer.clone(),
            "DB_MAINTENANCE_PRUNE",
            payload,
            2,
            Duration::from_secs(3600),
        )
        .await
        .expect("Proposal creation should succeed");

    // 1st approval -> state UnderReview
    let state_1 = engine
        .approve(proposal_id, approver_1, "sig-token-abc")
        .await
        .expect("First approval should succeed");
    assert_eq!(state_1, ProposalState::UnderReview);

    // 2nd approval -> state Approved
    let state_2 = engine
        .approve(proposal_id, approver_2, "sig-token-xyz")
        .await
        .expect("Second approval should reach threshold");
    assert_eq!(state_2, ProposalState::Approved);

    // Execution
    let exec_res = engine
        .execute(proposal_id, proposer, payload, || {
            Ok("Partition pruned successfully")
        })
        .await
        .expect("Execution should succeed");

    assert_eq!(exec_res, "Partition pruned successfully");

    // Post-execution state is Executed
    let final_proposal = engine
        .get_proposal(proposal_id)
        .await
        .expect("Should retrieve proposal");
    assert_eq!(final_proposal.state, ProposalState::Executed);
}

#[tokio::test]
async fn test_dual_control_self_approval_denied_proposal_001() {
    let engine = DualControlEngine::new();
    let tenant_id = TenantId::new();
    let proposer = PrincipalId::new();

    let payload = b"GRANT ROLE superuser TO rogue-admin";
    let proposal_id = engine
        .propose(
            tenant_id,
            proposer.clone(),
            "PRIVILEGE_ESCALATE",
            payload,
            1,
            Duration::from_secs(3600),
        )
        .await
        .expect("Proposal creation should succeed");

    // Proposer attempts to approve their own proposal -> PROPOSAL-001 violation
    let err = engine
        .approve(proposal_id, proposer, "self-sig")
        .await
        .expect_err("Self-approval must be strictly denied per PROPOSAL-001");

    assert_eq!(err, GovernanceError::SelfApprovalDenied);
}

#[tokio::test]
async fn test_dual_control_replay_prevented_proposal_002() {
    let engine = DualControlEngine::new();
    let tenant_id = TenantId::new();
    let proposer = PrincipalId::new();
    let approver = PrincipalId::new();

    let payload = b"TRANSFER $1,000,000 TO VENDOR_X";
    let proposal_id = engine
        .propose(
            tenant_id,
            proposer.clone(),
            "WIRE_TRANSFER",
            payload,
            1,
            Duration::from_secs(3600),
        )
        .await
        .expect("Proposal creation should succeed");

    engine
        .approve(proposal_id, approver, "auth-token-1")
        .await
        .expect("Approval should succeed");

    // First execution succeeds
    let res = engine
        .execute(proposal_id, proposer.clone(), payload, || Ok("funds_sent"))
        .await
        .expect("Initial execution must succeed");
    assert_eq!(res, "funds_sent");

    // Replay attempt fails per PROPOSAL-002
    let replay_err = engine
        .execute(proposal_id, proposer, payload, || Ok("funds_sent_again"))
        .await
        .expect_err("Replay execution must be denied per PROPOSAL-002");

    assert_eq!(
        replay_err,
        GovernanceError::ProposalAlreadyExecuted(proposal_id)
    );
}

#[tokio::test]
async fn test_dual_control_ttl_expiration_proposal_003() {
    let engine = DualControlEngine::new();
    let tenant_id = TenantId::new();
    let proposer = PrincipalId::new();
    let approver = PrincipalId::new();

    let payload = b"ROTATE_ENCRYPTION_KEYS";
    // 10 millisecond TTL
    let proposal_id = engine
        .propose(
            tenant_id,
            proposer,
            "KEY_ROTATION",
            payload,
            1,
            Duration::from_millis(10),
        )
        .await
        .expect("Proposal creation should succeed");

    // Sleep past expiration
    tokio::time::sleep(Duration::from_millis(25)).await;

    // Approval after expiration fails per PROPOSAL-003
    let err = engine
        .approve(proposal_id, approver, "token-late")
        .await
        .expect_err("Expired proposal approval must fail per PROPOSAL-003");

    assert_eq!(err, GovernanceError::ProposalExpired(proposal_id));
}

#[tokio::test]
async fn test_dual_control_tampered_payload_rejected() {
    let engine = DualControlEngine::new();
    let tenant_id = TenantId::new();
    let proposer = PrincipalId::new();
    let approver = PrincipalId::new();

    let original_payload = b"GENUINE_SYSTEM_PARAMETER_UPDATE";
    let tampered_payload = b"MALICIOUS_BACKDOOR_INJECTION";

    let proposal_id = engine
        .propose(
            tenant_id,
            proposer.clone(),
            "SYSTEM_UPDATE",
            original_payload,
            1,
            Duration::from_secs(3600),
        )
        .await
        .expect("Proposal creation should succeed");

    engine
        .approve(proposal_id, approver, "valid-sig")
        .await
        .expect("Approval should succeed");

    // Execution with tampered payload is detected and rejected
    let err = engine
        .execute(proposal_id, proposer, tampered_payload, || {
            Ok("should_not_run")
        })
        .await
        .expect_err("Payload mismatch must be detected");

    match err {
        GovernanceError::PayloadMismatch { expected, actual } => {
            assert_ne!(expected, actual);
        }
        other => panic!("Expected PayloadMismatch, got {:?}", other),
    }
}

#[tokio::test]
async fn test_dual_control_duplicate_approval_rejected() {
    let engine = DualControlEngine::new();
    let tenant_id = TenantId::new();
    let proposer = PrincipalId::new();
    let approver = PrincipalId::new();

    let proposal_id = engine
        .propose(
            tenant_id,
            proposer,
            "ACTION",
            b"test",
            2,
            Duration::from_secs(3600),
        )
        .await
        .expect("Proposal creation should succeed");

    engine
        .approve(proposal_id, approver.clone(), "sig-1")
        .await
        .expect("First approval should succeed");

    let dup_err = engine
        .approve(proposal_id, approver.clone(), "sig-2")
        .await
        .expect_err("Duplicate approval by same principal must be rejected");

    assert_eq!(dup_err, GovernanceError::DuplicateApproval(approver));
}
