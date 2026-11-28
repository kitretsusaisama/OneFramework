//! Conformance and security tests for the signed compact-JWS federation profile.

use platform_services::identity::federation::{
    FederationError, GroupMappingRule, IdentityFederationProvider, JwksKey, JwksKeySet,
    StandardIdentityFederationValidator,
};
use ring::signature::{Ed25519KeyPair, KeyPair};
use serde_json::json;
use time::OffsetDateTime;

const SEED: [u8; 32] = [7u8; 32];
const KID: &str = "idp-ed25519-2027-01";

fn b64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let word = (b0 << 16) | (b1 << 8) | b2;
        output.push(ALPHABET[((word >> 18) & 63) as usize] as char);
        output.push(ALPHABET[((word >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            output.push(ALPHABET[((word >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            output.push(ALPHABET[(word & 63) as usize] as char);
        }
    }
    output
}

fn key_set() -> JwksKeySet {
    let pair = Ed25519KeyPair::from_seed_unchecked(&SEED).unwrap();
    let keys = JwksKeySet::new();
    keys.add_key(JwksKey {
        kid: KID.into(),
        kty: "OKP".into(),
        alg: "EdDSA".into(),
        secret_or_public_key: pair.public_key().as_ref().to_vec(),
        expires_at_unix: None,
    })
    .unwrap();
    keys
}

fn issue_token(claims: serde_json::Value) -> String {
    let pair = Ed25519KeyPair::from_seed_unchecked(&SEED).unwrap();
    let header = b64url(br#"{"alg":"EdDSA","typ":"JWT","kid":"idp-ed25519-2027-01"}"#);
    let payload = b64url(&serde_json::to_vec(&claims).unwrap());
    let input = format!("{header}.{payload}");
    let signature = pair.sign(input.as_bytes());
    format!("{input}.{}", b64url(signature.as_ref()))
}

fn claims(overrides: serde_json::Value) -> serde_json::Value {
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let mut base = json!({
        "iss": "https://auth.enterprise.example",
        "sub": "user-12345",
        "aud": ["kelson-platform-api", "billing-api"],
        "exp": now + 300,
        "nbf": now - 10,
        "iat": now - 10,
        "jti": "jwt-unique-001",
        "email": "alice@enterprise.example",
        "groups": ["devops-leads", "security-auditors"]
    });
    if let (Some(base), Some(overrides)) = (base.as_object_mut(), overrides.as_object()) {
        for (key, value) in overrides {
            base.insert(key.clone(), value.clone());
        }
    }
    base
}

fn verify_map(
    token: &str,
    issuer: &str,
    audience: &str,
    skew: i64,
) -> Result<platform_services::identity::federation::FederatedIdentity, FederationError> {
    let verified = key_set().verify_compact_jws(token)?;
    let rules = vec![
        GroupMappingRule {
            external_group: "devops-leads".into(),
            internal_role: "PlatformOperator".into(),
        },
        GroupMappingRule {
            external_group: "security-auditors".into(),
            internal_role: "ComplianceAuditor".into(),
        },
    ];
    StandardIdentityFederationValidator
        .verify_and_map_claims(verified, issuer, audience, skew, &rules)
}

#[test]
fn valid_ed25519_jws_is_verified_before_group_mapping() {
    let token = issue_token(claims(json!({})));
    let identity = verify_map(
        &token,
        "https://auth.enterprise.example",
        "kelson-platform-api",
        30,
    )
    .expect("valid signed token should verify and map");

    assert_eq!(identity.subject, "user-12345");
    assert_eq!(identity.issuer, "https://auth.enterprise.example");
    assert_eq!(identity.email.as_deref(), Some("alice@enterprise.example"));
    assert_eq!(
        identity.mapped_roles,
        vec![
            "PlatformOperator".to_string(),
            "ComplianceAuditor".to_string()
        ]
    );
}

#[test]
fn signature_tampering_and_unsupported_algorithms_fail_closed() {
    let token = issue_token(claims(json!({})));
    let mut parts = token.split('.').map(str::to_string).collect::<Vec<_>>();
    let mut signature_bytes = parts[2].as_bytes().to_vec();
    signature_bytes[0] = if signature_bytes[0] == b'A' {
        b'B'
    } else {
        b'A'
    };
    parts[2] = String::from_utf8(signature_bytes).unwrap();
    let tampered = parts.join(".");
    assert_eq!(
        key_set().verify_compact_jws(&tampered),
        Err(FederationError::SignatureInvalid)
    );

    let header = b64url(br#"{"alg":"RS256","typ":"JWT","kid":"idp-ed25519-2027-01"}"#);
    let payload = b64url(&serde_json::to_vec(&claims(json!({}))).unwrap());
    let unsupported = format!("{header}.{payload}.{}", b64url(&[0u8; 64]));
    assert!(matches!(
        key_set().verify_compact_jws(&unsupported),
        Err(FederationError::AlgorithmNotAllowed(_))
    ));
}

#[test]
fn issuer_and_audience_mismatch_fail_closed_after_signature_verification() {
    let token = issue_token(claims(json!({"iss": "https://rogue-idp.example"})));
    assert!(matches!(
        verify_map(
            &token,
            "https://auth.enterprise.example",
            "kelson-platform-api",
            30
        ),
        Err(FederationError::IssuerMismatch { .. })
    ));

    let token = issue_token(claims(json!({"aud": ["other-api"]})));
    assert!(matches!(
        verify_map(
            &token,
            "https://auth.enterprise.example",
            "kelson-platform-api",
            30
        ),
        Err(FederationError::AudienceMismatch { .. })
    ));
}

#[test]
fn temporal_claims_and_profile_bounds_are_enforced() {
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let expired = issue_token(claims(
        json!({"exp": now - 60, "iat": now - 3600, "nbf": null}),
    ));
    assert!(matches!(
        verify_map(
            &expired,
            "https://auth.enterprise.example",
            "kelson-platform-api",
            30
        ),
        Err(FederationError::TokenExpired { .. })
    ));

    let not_yet_valid = issue_token(claims(json!({"nbf": now + 600})));
    assert!(matches!(
        verify_map(
            &not_yet_valid,
            "https://auth.enterprise.example",
            "kelson-platform-api",
            30
        ),
        Err(FederationError::TokenNotYetValid { .. })
    ));

    let future_iat = issue_token(claims(json!({"iat": now + 600, "exp": now + 900})));
    assert!(matches!(
        verify_map(
            &future_iat,
            "https://auth.enterprise.example",
            "kelson-platform-api",
            30
        ),
        Err(FederationError::InvalidClaims(_))
    ));

    let invalid_skew = issue_token(claims(json!({})));
    assert!(matches!(
        verify_map(
            &invalid_skew,
            "https://auth.enterprise.example",
            "kelson-platform-api",
            301
        ),
        Err(FederationError::InvalidClaims(_))
    ));
}

#[test]
fn key_validation_rotation_and_expiry_are_bounded() {
    let keys = key_set();
    let token = issue_token(claims(json!({})));
    assert!(keys.verify_compact_jws(&token).is_ok());
    assert!(keys.revoke_key(KID).unwrap());
    assert!(matches!(
        keys.verify_compact_jws(&token),
        Err(FederationError::KeyNotFound(_))
    ));

    let bad = JwksKey {
        kid: "bad-key".into(),
        kty: "RSA".into(),
        alg: "RS256".into(),
        secret_or_public_key: b"not-a-key".to_vec(),
        expires_at_unix: None,
    };
    assert!(matches!(
        keys.add_key(bad),
        Err(FederationError::InvalidSigningKey(_))
    ));
}
