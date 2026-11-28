use control::infrastructure::ZeroTrustInfrastructureSecurity;
use kernel::infra::InfrastructureError;

#[test]
fn test_zero_trust_infrastructure_authentication_and_revocation() {
    let security = ZeroTrustInfrastructureSecurity::new();

    let now_epoch_ms = 1_700_000_000;
    let validity_ms = 60_000; // 60s validity

    let cred = security.issue_credential(
        "edge-agent-node-12",
        "spiffe://kelson.internal/ns/prod/sa/edge-node-12",
        validity_ms,
        now_epoch_ms,
    );

    // 1. Valid authentication within lifetime
    let identity = security
        .authenticate("edge-agent-node-12", &cred.token, now_epoch_ms + 10_000)
        .expect("Valid credential should authenticate");
    assert_eq!(identity, "spiffe://kelson.internal/ns/prod/sa/edge-node-12");

    // 2. Tampered token rejected
    let bad_token_res = security.authenticate(
        "edge-agent-node-12",
        "invalid_token_payload",
        now_epoch_ms + 10_000,
    );
    match bad_token_res {
        Err(InfrastructureError::PermissionDenied { reason }) => {
            assert!(reason.contains("does not match active credential"));
        }
        other => panic!("Expected PermissionDenied, got {:?}", other),
    }

    // 3. Expired token rejected
    let expired_res =
        security.authenticate("edge-agent-node-12", &cred.token, now_epoch_ms + 70_000);
    match expired_res {
        Err(InfrastructureError::PermissionDenied { reason }) => {
            assert!(reason.contains("Credential expired"));
        }
        other => panic!("Expected PermissionDenied, got {:?}", other),
    }

    // 4. Revoked token rejected immediately fail-closed
    security.revoke_credential(
        "edge-agent-node-12",
        "Host security alert: key leak suspected",
    );
    let revoked_res =
        security.authenticate("edge-agent-node-12", &cred.token, now_epoch_ms + 20_000);
    match revoked_res {
        Err(InfrastructureError::PermissionDenied { reason }) => {
            assert!(reason.contains("has been revoked"));
        }
        other => panic!("Expected PermissionDenied, got {:?}", other),
    }
}
