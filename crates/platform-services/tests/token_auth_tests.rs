use kernel::identity::{PrincipalId, TenantId};
use platform_services::identity::token::{AuthClaims, TokenEngine};

#[test]
fn test_auth_token_issue_and_verify_success() {
    let engine = TokenEngine::new("test-super-secret-key-32-bytes-long!!");
    let principal = PrincipalId::new();
    let tenant = TenantId::new();
    let roles = vec!["admin".to_string(), "billing".to_string()];

    let claims = AuthClaims::new(principal, tenant, roles.clone(), 3600);
    let token = engine
        .issue_token(&claims)
        .expect("Token issuance should succeed");

    let verified = engine
        .verify_token(&token)
        .expect("Token verification should succeed");
    assert_eq!(verified.sub, principal);
    assert_eq!(verified.tenant_id, tenant);
    assert_eq!(verified.roles, roles);
    assert!(!verified.is_expired());
}

#[test]
fn test_auth_token_tampering_rejected() {
    let engine = TokenEngine::new("test-super-secret-key-32-bytes-long!!");
    let principal = PrincipalId::new();
    let tenant = TenantId::new();

    let claims = AuthClaims::new(principal, tenant, vec!["user".to_string()], 3600);
    let mut token = engine.issue_token(&claims).unwrap();

    // Tamper with one character of the signature
    let last_char = if token.ends_with('a') { 'b' } else { 'a' };
    token.pop();
    token.push(last_char);

    let err = engine.verify_token(&token).unwrap_err();
    assert_eq!(err.message, "Invalid token signature");
}

#[test]
fn test_auth_token_expiration_rejected() {
    let engine = TokenEngine::new("test-super-secret-key-32-bytes-long!!");
    let principal = PrincipalId::new();
    let tenant = TenantId::new();

    // -10 seconds (already expired)
    let claims = AuthClaims::new(principal, tenant, vec!["user".to_string()], -10);
    let token = engine.issue_token(&claims).unwrap();

    let err = engine.verify_token(&token).unwrap_err();
    assert_eq!(err.message, "Token has expired");
}
