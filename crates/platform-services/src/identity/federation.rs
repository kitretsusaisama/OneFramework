//! Signed federated identity token verification and external group mapping.
//!
//! This module intentionally implements a narrow, verifiable compact-JWS
//! profile (EdDSA/Ed25519). It does not claim OIDC discovery, SAML parsing,
//! remote JWKS refresh, or RS256 support. Those are separate integration
//! capabilities and must not be implied by a claims-only validator.

use ring::signature::{UnparsedPublicKey, ED25519};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use thiserror::Error;
use time::OffsetDateTime;

const MAX_FEDERATED_TOKEN_BYTES: usize = 16 * 1024;
const MAX_JWKS_KEYS: usize = 64;
const MAX_GROUP_MAPPING_RULES: usize = 1_024;
const MAX_CLOCK_SKEW_SECONDS: i64 = 300;
const MAX_TOKEN_LIFETIME_SECONDS: i64 = 24 * 60 * 60;

/// Errors arising from enterprise identity federation and token verification.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FederationError {
    #[error("Invalid token format: {0}")]
    InvalidToken(String),

    #[error("Token expired at {expired_at}, current time is {current_time}")]
    TokenExpired { expired_at: i64, current_time: i64 },

    #[error("Token not valid before {valid_at}, current time is {current_time}")]
    TokenNotYetValid { valid_at: i64, current_time: i64 },

    #[error("Issuer mismatch: expected '{expected}', got '{actual}'")]
    IssuerMismatch { expected: String, actual: String },

    #[error("Audience mismatch: expected '{expected}', actual was {actual:?}")]
    AudienceMismatch {
        expected: String,
        actual: Vec<String>,
    },

    #[error("Signing key with kid '{0}' not found in JWKS")]
    KeyNotFound(String),

    #[error("Cryptographic signature verification failed")]
    SignatureInvalid,

    #[error("Unsupported or disallowed signature algorithm: {0}")]
    AlgorithmNotAllowed(String),

    #[error("Invalid signing key: {0}")]
    InvalidSigningKey(String),

    #[error("Federated token claims are invalid: {0}")]
    InvalidClaims(String),

    #[error("Failed to map federated identity: {0}")]
    MappingFailed(String),
}

/// A cryptographic key in the locally configured JWKS snapshot.
///
/// For this verifier `kty` must be `OKP`, `alg` must be `EdDSA`, and
/// `secret_or_public_key` must contain exactly the 32 raw Ed25519 public-key
/// bytes from the JWK `x` member after base64url decoding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JwksKey {
    pub kid: String,
    pub kty: String,
    pub alg: String,
    pub secret_or_public_key: Vec<u8>,
    pub expires_at_unix: Option<i64>,
}

/// Verified claims cannot be constructed by callers. The only public
/// constructor is `JwksKeySet::verify_compact_jws`, which checks the signature
/// over the exact received `header.payload` bytes before deserializing claims.
#[derive(Debug, PartialEq, Eq)]
pub struct VerifiedFederatedClaims {
    claims: FederatedClaims,
    key_id: String,
}

impl VerifiedFederatedClaims {
    pub fn claims(&self) -> &FederatedClaims {
        &self.claims
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }
}

/// Locally provisioned JWKS snapshot. Key distribution/refresh is performed by
/// a trusted control-plane component; this type never performs network I/O.
#[derive(Debug, Default, Clone)]
pub struct JwksKeySet {
    keys: Arc<RwLock<HashMap<String, JwksKey>>>,
}

impl JwksKeySet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds or rotates a validated Ed25519 signing key into the key snapshot.
    pub fn add_key(&self, key: JwksKey) -> Result<(), FederationError> {
        if key.kid.is_empty()
            || key.kid.len() > 64
            || !key
                .kid
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
        {
            return Err(FederationError::InvalidSigningKey("invalid kid".into()));
        }
        if key.kty != "OKP" || key.alg != "EdDSA" || key.secret_or_public_key.len() != 32 {
            return Err(FederationError::InvalidSigningKey(
                "only OKP/EdDSA keys with 32-byte Ed25519 public material are supported".into(),
            ));
        }
        if key
            .expires_at_unix
            .is_some_and(|value| value <= OffsetDateTime::now_utc().unix_timestamp())
        {
            return Err(FederationError::InvalidSigningKey(
                "key is already expired".into(),
            ));
        }
        let mut lock = self
            .keys
            .write()
            .map_err(|e| FederationError::MappingFailed(e.to_string()))?;
        if !lock.contains_key(&key.kid) && lock.len() >= MAX_JWKS_KEYS {
            return Err(FederationError::InvalidSigningKey(
                "JWKS key limit reached".into(),
            ));
        }
        lock.insert(key.kid.clone(), key);
        Ok(())
    }

    /// Removes a key from this local snapshot. Removal does not revoke tokens
    /// already authenticated by a caller; the host must apply its own session
    /// and token revocation policy when a signing key is compromised.
    pub fn revoke_key(&self, kid: &str) -> Result<bool, FederationError> {
        let mut lock = self
            .keys
            .write()
            .map_err(|error| FederationError::MappingFailed(error.to_string()))?;
        Ok(lock.remove(kid).is_some())
    }

    pub fn get_key(&self, kid: &str) -> Result<JwksKey, FederationError> {
        let lock = self
            .keys
            .read()
            .map_err(|e| FederationError::MappingFailed(e.to_string()))?;
        let key = lock
            .get(kid)
            .ok_or_else(|| FederationError::KeyNotFound(kid.to_string()))?;
        if key
            .expires_at_unix
            .is_some_and(|exp| OffsetDateTime::now_utc().unix_timestamp() >= exp)
        {
            return Err(FederationError::KeyNotFound(format!("{kid} (expired)")));
        }
        Ok(key.clone())
    }

    /// Verifies a compact JWS with Ed25519. `kid` is mandatory; unsupported
    /// algorithms, critical extensions, detached payloads, padded/non-URL
    /// base64 and malformed claims are rejected.
    pub fn verify_compact_jws(
        &self,
        token: &str,
    ) -> Result<VerifiedFederatedClaims, FederationError> {
        if token.is_empty() || token.len() > MAX_FEDERATED_TOKEN_BYTES {
            return Err(FederationError::InvalidToken(
                "token size is outside limits".into(),
            ));
        }
        let mut parts = token.split('.');
        let header_segment = parts
            .next()
            .ok_or_else(|| FederationError::InvalidToken("missing header".into()))?;
        let payload_segment = parts
            .next()
            .ok_or_else(|| FederationError::InvalidToken("missing payload".into()))?;
        let signature_segment = parts
            .next()
            .ok_or_else(|| FederationError::InvalidToken("missing signature".into()))?;
        if parts.next().is_some()
            || header_segment.is_empty()
            || payload_segment.is_empty()
            || signature_segment.is_empty()
        {
            return Err(FederationError::InvalidToken(
                "expected three non-empty compact JWS segments".into(),
            ));
        }

        let header_bytes = decode_base64url(header_segment)?;
        let header: serde_json::Value = serde_json::from_slice(&header_bytes)
            .map_err(|_| FederationError::InvalidToken("malformed JWS header".into()))?;
        if header.get("alg").and_then(serde_json::Value::as_str) != Some("EdDSA") {
            return Err(FederationError::AlgorithmNotAllowed(
                header
                    .get("alg")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("missing")
                    .to_string(),
            ));
        }
        if header
            .get("typ")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|v| !v.eq_ignore_ascii_case("JWT"))
            || header.get("crit").is_some()
            || header.get("b64").and_then(serde_json::Value::as_bool) == Some(false)
        {
            return Err(FederationError::InvalidToken(
                "unsupported JWS header extension".into(),
            ));
        }
        let kid = header
            .get("kid")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty() && value.len() <= 64)
            .ok_or_else(|| FederationError::InvalidToken("kid is required".into()))?;
        let key = self.get_key(kid)?;

        let signature = decode_base64url(signature_segment)?;
        if signature.len() != 64 {
            return Err(FederationError::InvalidToken(
                "Ed25519 signature must be 64 bytes".into(),
            ));
        }
        let signing_input = format!("{header_segment}.{payload_segment}");
        UnparsedPublicKey::new(&ED25519, &key.secret_or_public_key)
            .verify(signing_input.as_bytes(), &signature)
            .map_err(|_| FederationError::SignatureInvalid)?;

        let payload = decode_base64url(payload_segment)?;
        let raw: RawFederatedClaims = serde_json::from_slice(&payload)
            .map_err(|_| FederationError::InvalidToken("malformed JWT claims".into()))?;
        let aud = match raw.aud {
            AudienceClaim::One(value) => vec![value],
            AudienceClaim::Many(values) => values,
        };
        let claims = FederatedClaims {
            iss: raw.iss,
            sub: raw.sub,
            aud,
            exp: raw.exp,
            nbf: raw.nbf,
            iat: raw.iat,
            jti: raw.jti,
            email: raw.email,
            groups: raw.groups,
        };
        Ok(VerifiedFederatedClaims {
            claims,
            key_id: kid.to_string(),
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum AudienceClaim {
    One(String),
    Many(Vec<String>),
}

#[derive(Debug, Deserialize)]
struct RawFederatedClaims {
    iss: String,
    sub: String,
    aud: AudienceClaim,
    exp: i64,
    #[serde(default)]
    nbf: Option<i64>,
    iat: i64,
    #[serde(default)]
    jti: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    groups: Vec<String>,
}

/// Standardized claims extracted from a cryptographically verified identity token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederatedClaims {
    pub iss: String,
    pub sub: String,
    pub aud: Vec<String>,
    pub exp: i64,
    pub nbf: Option<i64>,
    pub iat: i64,
    pub jti: Option<String>,
    pub email: Option<String>,
    pub groups: Vec<String>,
}

/// An authenticated federated identity after signature and claim validation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FederatedIdentity {
    pub subject: String,
    pub issuer: String,
    pub email: Option<String>,
    pub groups: Vec<String>,
    pub mapped_roles: Vec<String>,
    pub claims: FederatedClaims,
}

/// Rule for mapping external IdP groups to internal platform roles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupMappingRule {
    pub external_group: String,
    pub internal_role: String,
}

/// Port for mapping claims that have already crossed the cryptographic JWS
/// verification boundary. A caller cannot pass a `signature_valid` boolean.
pub trait IdentityFederationProvider: Send + Sync {
    fn verify_and_map_claims(
        &self,
        verified: VerifiedFederatedClaims,
        expected_issuer: &str,
        expected_audience: &str,
        clock_skew_seconds: i64,
        rules: &[GroupMappingRule],
    ) -> Result<FederatedIdentity, FederationError>;
}

#[derive(Debug, Default, Clone)]
pub struct StandardIdentityFederationValidator;

impl IdentityFederationProvider for StandardIdentityFederationValidator {
    fn verify_and_map_claims(
        &self,
        verified: VerifiedFederatedClaims,
        expected_issuer: &str,
        expected_audience: &str,
        clock_skew_seconds: i64,
        rules: &[GroupMappingRule],
    ) -> Result<FederatedIdentity, FederationError> {
        if !(0..=MAX_CLOCK_SKEW_SECONDS).contains(&clock_skew_seconds) {
            return Err(FederationError::InvalidClaims(
                "clock skew is outside the allowed 0..=300 second range".into(),
            ));
        }
        if expected_issuer.is_empty()
            || expected_issuer.len() > 512
            || expected_issuer.chars().any(char::is_control)
            || expected_audience.is_empty()
            || expected_audience.len() > 256
            || expected_audience.chars().any(char::is_control)
            || rules.len() > MAX_GROUP_MAPPING_RULES
            || rules.iter().any(|rule| {
                rule.external_group.is_empty()
                    || rule.external_group.len() > 256
                    || rule.external_group.chars().any(char::is_control)
                    || rule.internal_role.is_empty()
                    || rule.internal_role.len() > 128
                    || rule.internal_role.chars().any(char::is_control)
            })
        {
            return Err(FederationError::InvalidClaims(
                "federation policy or group mapping rules exceed profile bounds".into(),
            ));
        }
        let mut seen_rules = std::collections::HashSet::new();
        if rules
            .iter()
            .any(|rule| !seen_rules.insert((&rule.external_group, &rule.internal_role)))
        {
            return Err(FederationError::InvalidClaims(
                "duplicate federation group mapping rule".into(),
            ));
        }
        let claims = verified.claims;
        if claims.iss.is_empty()
            || claims.iss.len() > 512
            || claims.iss.chars().any(char::is_control)
            || claims.sub.is_empty()
            || claims.sub.len() > 256
            || claims.sub.chars().any(char::is_control)
            || claims.aud.is_empty()
            || claims.aud.len() > 16
            || claims.aud.iter().any(|value| {
                value.is_empty() || value.len() > 256 || value.chars().any(char::is_control)
            })
            || claims.jti.as_ref().is_some_and(|value| {
                value.is_empty() || value.len() > 128 || value.chars().any(char::is_control)
            })
            || claims
                .email
                .as_ref()
                .is_some_and(|value| value.len() > 320 || value.chars().any(char::is_control))
            || claims.groups.len() > 256
            || claims.groups.iter().any(|value| {
                value.is_empty() || value.len() > 256 || value.chars().any(char::is_control)
            })
        {
            return Err(FederationError::InvalidClaims(
                "one or more claims exceed profile bounds".into(),
            ));
        }
        if claims.iss != expected_issuer {
            return Err(FederationError::IssuerMismatch {
                expected: expected_issuer.to_string(),
                actual: claims.iss.clone(),
            });
        }
        if !claims.aud.iter().any(|value| value == expected_audience) {
            return Err(FederationError::AudienceMismatch {
                expected: expected_audience.to_string(),
                actual: claims.aud.clone(),
            });
        }

        let now = OffsetDateTime::now_utc().unix_timestamp();
        let skew = clock_skew_seconds;
        if claims.exp <= now.saturating_sub(skew)
            || claims.exp <= claims.iat
            || claims.exp.saturating_sub(claims.iat) > MAX_TOKEN_LIFETIME_SECONDS
        {
            return Err(FederationError::TokenExpired {
                expired_at: claims.exp,
                current_time: now,
            });
        }
        if claims.iat > now.saturating_add(skew) {
            return Err(FederationError::InvalidClaims(
                "issued-at is in the future".into(),
            ));
        }
        if let Some(nbf) = claims.nbf {
            if nbf > now.saturating_add(skew) {
                return Err(FederationError::TokenNotYetValid {
                    valid_at: nbf,
                    current_time: now,
                });
            }
        }

        let mut mapped_roles = Vec::new();
        for group in &claims.groups {
            for rule in rules {
                if rule.external_group == *group && !mapped_roles.contains(&rule.internal_role) {
                    mapped_roles.push(rule.internal_role.clone());
                }
            }
        }
        Ok(FederatedIdentity {
            subject: claims.sub.clone(),
            issuer: claims.iss.clone(),
            email: claims.email.clone(),
            groups: claims.groups.clone(),
            mapped_roles,
            claims,
        })
    }
}

fn decode_base64url(input: &str) -> Result<Vec<u8>, FederationError> {
    if input.is_empty() || input.contains('=') {
        return Err(FederationError::InvalidToken(
            "base64url padding is not accepted".into(),
        ));
    }
    let mut output = Vec::with_capacity(input.len() * 3 / 4);
    let mut accumulator = 0u32;
    let mut bits = 0u8;
    for byte in input.bytes() {
        let value = match byte {
            b'A'..=b'Z' => u32::from(byte - b'A'),
            b'a'..=b'z' => u32::from(byte - b'a' + 26),
            b'0'..=b'9' => u32::from(byte - b'0' + 52),
            b'-' => 62,
            b'_' => 63,
            _ => {
                return Err(FederationError::InvalidToken(
                    "invalid base64url character".into(),
                ))
            }
        };
        accumulator = (accumulator << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            output.push(((accumulator >> bits) & 0xff) as u8);
        }
    }
    if bits == 6 {
        return Err(FederationError::InvalidToken(
            "invalid base64url segment length".into(),
        ));
    }
    if bits > 0 && (accumulator & ((1u32 << bits) - 1)) != 0 {
        return Err(FederationError::InvalidToken(
            "non-canonical base64url trailing bits".into(),
        ));
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn b64url(bytes: &[u8]) -> String {
        const ALPHABET: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        let mut out = String::new();
        let mut index = 0;
        while index + 3 <= bytes.len() {
            let value = (u32::from(bytes[index]) << 16)
                | (u32::from(bytes[index + 1]) << 8)
                | u32::from(bytes[index + 2]);
            out.push(ALPHABET[((value >> 18) & 63) as usize] as char);
            out.push(ALPHABET[((value >> 12) & 63) as usize] as char);
            out.push(ALPHABET[((value >> 6) & 63) as usize] as char);
            out.push(ALPHABET[(value & 63) as usize] as char);
            index += 3;
        }
        match bytes.len() - index {
            1 => {
                let value = u32::from(bytes[index]) << 16;
                out.push(ALPHABET[((value >> 18) & 63) as usize] as char);
                out.push(ALPHABET[((value >> 12) & 63) as usize] as char);
            }
            2 => {
                let value = (u32::from(bytes[index]) << 16) | (u32::from(bytes[index + 1]) << 8);
                out.push(ALPHABET[((value >> 18) & 63) as usize] as char);
                out.push(ALPHABET[((value >> 12) & 63) as usize] as char);
                out.push(ALPHABET[((value >> 6) & 63) as usize] as char);
            }
            _ => {}
        }
        out
    }

    fn signed_token(key: &Ed25519KeyPair, payload: &serde_json::Value) -> String {
        let header = serde_json::json!({"alg":"EdDSA", "typ":"JWT", "kid":"idp-key-1"});
        let header_segment = b64url(header.to_string().as_bytes());
        let payload_segment = b64url(&serde_json::to_vec(payload).unwrap());
        let signing_input = format!("{header_segment}.{payload_segment}");
        let signature = key.sign(signing_input.as_bytes());
        format!("{signing_input}.{}", b64url(signature.as_ref()))
    }

    fn key_set_and_pair() -> (JwksKeySet, Ed25519KeyPair) {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let set = JwksKeySet::new();
        set.add_key(JwksKey {
            kid: "idp-key-1".into(),
            kty: "OKP".into(),
            alg: "EdDSA".into(),
            secret_or_public_key: pair.public_key().as_ref().to_vec(),
            expires_at_unix: None,
        })
        .unwrap();
        (set, pair)
    }

    fn claims(now: i64) -> serde_json::Value {
        serde_json::json!({
            "iss": "https://idp.example.test",
            "sub": "user-123",
            "aud": ["kelson-api"],
            "iat": now - 30,
            "nbf": now - 30,
            "exp": now + 3_600,
            "jti": "token-123",
            "email": "user@example.test",
            "groups": ["engineering"]
        })
    }

    #[test]
    fn verifies_ed25519_jws_before_mapping_claims() {
        let (keys, pair) = key_set_and_pair();
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let token = signed_token(&pair, &claims(now));
        let verified = keys.verify_compact_jws(&token).unwrap();
        let identity = StandardIdentityFederationValidator
            .verify_and_map_claims(
                verified,
                "https://idp.example.test",
                "kelson-api",
                30,
                &[GroupMappingRule {
                    external_group: "engineering".into(),
                    internal_role: "developer".into(),
                }],
            )
            .unwrap();
        assert_eq!(identity.subject, "user-123");
        assert_eq!(identity.mapped_roles, vec!["developer"]);
    }

    #[test]
    fn rejects_signature_tampering_and_disallowed_algorithm() {
        let (keys, pair) = key_set_and_pair();
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let token = signed_token(&pair, &claims(now));
        let mut parts = token.split('.').map(str::to_string).collect::<Vec<_>>();
        parts[1] = b64url(br#"{"iss":"https://idp.example.test","sub":"attacker","aud":"kelson-api","iat":1,"exp":4102444800}"#);
        let tampered = parts.join(".");
        assert!(matches!(
            keys.verify_compact_jws(&tampered),
            Err(FederationError::SignatureInvalid)
        ));

        let header = b64url(br#"{"alg":"none","kid":"idp-key-1"}"#);
        let unsigned = format!(
            "{header}.{}.AA",
            b64url(&serde_json::to_vec(&claims(now)).unwrap())
        );
        assert!(matches!(
            keys.verify_compact_jws(&unsigned),
            Err(FederationError::AlgorithmNotAllowed(_))
        ));
    }

    #[test]
    fn rejects_expired_wrong_audience_and_oversized_mapping_rules() {
        let (keys, pair) = key_set_and_pair();
        let now = OffsetDateTime::now_utc().unix_timestamp();
        let mut expired = claims(now);
        expired["iat"] = serde_json::json!(now - 7_200);
        expired["exp"] = serde_json::json!(now - 3_600);
        let verified = keys
            .verify_compact_jws(&signed_token(&pair, &expired))
            .unwrap();
        assert!(matches!(
            StandardIdentityFederationValidator.verify_and_map_claims(
                verified,
                "https://idp.example.test",
                "kelson-api",
                30,
                &[]
            ),
            Err(FederationError::TokenExpired { .. })
        ));

        let wrong_aud = serde_json::json!({
            "iss":"https://idp.example.test", "sub":"user", "aud":"other-api",
            "iat":now-10, "exp":now+600
        });
        let verified = keys
            .verify_compact_jws(&signed_token(&pair, &wrong_aud))
            .unwrap();
        assert!(matches!(
            StandardIdentityFederationValidator.verify_and_map_claims(
                verified,
                "https://idp.example.test",
                "kelson-api",
                30,
                &[]
            ),
            Err(FederationError::AudienceMismatch { .. })
        ));

        let verified = keys
            .verify_compact_jws(&signed_token(&pair, &claims(now)))
            .unwrap();
        let excessive = vec![
            GroupMappingRule {
                external_group: "g".into(),
                internal_role: "r".into()
            };
            MAX_GROUP_MAPPING_RULES + 1
        ];
        assert!(matches!(
            StandardIdentityFederationValidator.verify_and_map_claims(
                verified,
                "https://idp.example.test",
                "kelson-api",
                30,
                &excessive
            ),
            Err(FederationError::InvalidClaims(_))
        ));
    }
}
