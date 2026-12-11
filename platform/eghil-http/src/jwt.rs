//! Stateless HS256 JWT bearer interop (B-22, report R5). Opt-in behind the
//! `app.jwt` feature flag; hashed PAT + HMAC session stays the default auth
//! model. This is an *interop verifier*: it accepts externally-issued HS256
//! bearer tokens so stateless clients can call Kelson without a PAT exchange.
//!
//! Security posture:
//! - Only `alg = HS256` is accepted. `none` and every other algorithm are
//!   rejected before any crypto runs (no algorithm-confusion oracle).
//! - The signature is recomputed over the exact received `header.payload`
//!   ASCII substring (RFC 7515 signing input) — never over a re-encoding —
//!   and compared with the crate's constant-time `constant_time_eq`.
//! - `exp` is mandatory and enforced; malformed/expired/bad-signature tokens
//!   all collapse to `AppError::unauthenticated()` (401, no distinguishing
//!   error), matching the edge policy for invalid bearer credentials.
//! - HMAC-SHA256 reuses the single tested `signed::hmac_sha256` (sha2-based,
//!   RFC 2104) — no second HMAC implementation, no new crate.

use std::collections::BTreeMap;

use eghil_foundation::AppError;
use eghil_tokens::{InMemoryJwtRevocationStore, JwtRevocationStore};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use time::OffsetDateTime;

const MAX_JWT_BYTES: usize = 16 * 1024;
const MIN_HMAC_KEY_BYTES: usize = 32;

/// `aud` is permitted by RFC 7519 as either one string or an array.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum JwtAudience {
    One(String),
    Many(Vec<String>),
}

impl JwtAudience {
    fn contains(&self, expected: &str) -> bool {
        match self {
            Self::One(value) => value == expected,
            Self::Many(values) => values.iter().any(|value| value == expected),
        }
    }
}

/// JWT claims carried by a KELSON bearer token. The verifier requires `exp`,
/// `iat` and a bounded `jti`; `iss` and `aud` become mandatory when a strict
/// validation policy is configured.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JwtClaims {
    pub sub: String,
    #[serde(default)]
    pub tenant: Option<String>,
    pub exp: i64,
    #[serde(default)]
    pub iat: Option<i64>,
    #[serde(default)]
    pub nbf: Option<i64>,
    #[serde(default)]
    pub jti: Option<String>,
    #[serde(default)]
    pub iss: Option<String>,
    #[serde(default)]
    pub aud: Option<JwtAudience>,
}

#[derive(Debug, Clone)]
pub struct JwtValidationPolicy {
    pub expected_issuer: Option<String>,
    pub expected_audience: Option<String>,
    pub clock_skew_seconds: i64,
    pub max_lifetime_seconds: i64,
}

impl Default for JwtValidationPolicy {
    fn default() -> Self {
        Self {
            expected_issuer: None,
            expected_audience: None,
            clock_skew_seconds: 30,
            max_lifetime_seconds: 86_400,
        }
    }
}

impl JwtValidationPolicy {
    pub fn strict(issuer: impl Into<String>, audience: impl Into<String>) -> Self {
        Self {
            expected_issuer: Some(issuer.into()),
            expected_audience: Some(audience.into()),
            ..Self::default()
        }
    }

    fn validate(&self) -> Result<(), AppError> {
        if self.clock_skew_seconds < 0 || self.clock_skew_seconds > 300 {
            return Err(AppError::validation(
                "JWT clock skew must be between 0 and 300 seconds",
            ));
        }
        if self.max_lifetime_seconds <= 0 || self.max_lifetime_seconds > 86_400 * 30 {
            return Err(AppError::validation(
                "JWT maximum lifetime is outside the supported range",
            ));
        }
        if self
            .expected_issuer
            .as_ref()
            .is_some_and(|value| value.trim().is_empty() || value.len() > 512)
            || self
                .expected_audience
                .as_ref()
                .is_some_and(|value| value.trim().is_empty() || value.len() > 256)
        {
            return Err(AppError::validation(
                "JWT issuer/audience is blank or exceeds its configured bound",
            ));
        }
        Ok(())
    }
}

/// HS256 signer/verifier with explicit key IDs and a bounded verification key
/// ring. The active key signs new tokens; previous keys may remain in the ring
/// during a controlled rotation window.
#[derive(Clone)]
pub struct JwtHs256 {
    keys: BTreeMap<String, Vec<u8>>,
    active_kid: String,
    validation: JwtValidationPolicy,
    revocations: Arc<dyn JwtRevocationStore>,
}

impl JwtHs256 {
    /// Compatibility constructor for tests and one-key deployments. Strict
    /// issuer/audience validation should use `new_with_keyring`.
    ///
    /// # Errors
    ///
    /// Refuses a key shorter than [`MIN_HMAC_KEY_BYTES`], the same rule
    /// `new_with_keyring` enforces. This used to `.expect(...)` that
    /// delegation, which turned caller-supplied key material into a panic: an
    /// embedder wiring a short `EGHIL_JWT_SECRET` got a process abort at boot
    /// (or, on a lazy init path, on the request that first verified a token)
    /// instead of an attributable error. A constructor that can fail for
    /// ordinary input returns `Result`, like the `new_with_keyring` it wraps.
    pub fn new(secret: Vec<u8>) -> Result<Self, AppError> {
        let mut keys = BTreeMap::new();
        keys.insert("default".to_string(), secret);
        Self::new_with_keyring("default", keys, JwtValidationPolicy::default())
    }

    pub fn new_with_keyring(
        active_kid: impl Into<String>,
        keys: BTreeMap<String, Vec<u8>>,
        validation: JwtValidationPolicy,
    ) -> Result<Self, AppError> {
        validation.validate()?;
        let active_kid = active_kid.into();
        if !valid_kid(&active_kid) || keys.is_empty() || keys.len() > 16 {
            return Err(AppError::validation(
                "JWT key ring has an invalid active kid or key count",
            ));
        }
        if !keys.contains_key(&active_kid) {
            return Err(AppError::validation(
                "JWT active kid is absent from the key ring",
            ));
        }
        if keys
            .iter()
            .any(|(kid, key)| !valid_kid(kid) || key.len() < MIN_HMAC_KEY_BYTES)
        {
            return Err(AppError::validation(
                "JWT key ids or HMAC key material are invalid",
            ));
        }
        Ok(Self {
            keys,
            active_kid,
            validation,
            // Convenience/default path is explicitly process-local. Production
            // boot replaces this with the selected database adapter below.
            revocations: Arc::new(InMemoryJwtRevocationStore::new()),
        })
    }

    /// Replace the process-local default with a shared revocation store.
    /// Production hosts MUST provide a durable adapter before accepting JWTs.
    pub fn with_revocation_store(mut self, store: Arc<dyn JwtRevocationStore>) -> Self {
        self.revocations = store;
        self
    }

    /// Revoke a previously verified JWT until its `exp` instant. Repeated
    /// calls are idempotent. Revocation is issuer-scoped because `jti` is only
    /// unique within an issuer's namespace.
    /// Revoke every token for one subject issued before the next whole-second
    /// boundary. JWT `iat` has second precision, so the +1 threshold prevents
    /// a token minted in the same second as the reset from surviving it. A
    /// newly issued token becomes valid on the following second.
    pub fn revoke_subject(&self, subject: &str) -> Result<(), AppError> {
        if subject.is_empty() || subject.len() > 128 || subject.chars().any(char::is_control) {
            return Err(AppError::validation("invalid JWT subject for revocation"));
        }
        // Subject-wide reset revocation must address one authoritative issuer;
        // a policy accepting arbitrary issuers cannot safely revoke by subject.
        let issuer = self.validation.expected_issuer.as_deref().ok_or_else(|| {
            AppError::validation("subject-wide JWT revocation requires a configured issuer")
        })?;
        let threshold = OffsetDateTime::now_utc().unix_timestamp().saturating_add(1);
        self.revocations.revoke_subject(issuer, subject, threshold)
    }

    pub fn revoke(&self, claims: &JwtClaims) -> Result<(), AppError> {
        let jti = claims
            .jti
            .as_deref()
            .filter(|value| {
                !value.is_empty() && value.len() <= 128 && !value.chars().any(char::is_control)
            })
            .ok_or_else(AppError::unauthenticated)?;
        let issuer = claims.iss.as_deref().unwrap_or("");
        if issuer.len() > 512 || issuer.chars().any(char::is_control) {
            return Err(AppError::unauthenticated());
        }
        let now = OffsetDateTime::now_utc();
        self.validate_claims(claims, now.unix_timestamp())?;
        let expires_at = OffsetDateTime::from_unix_timestamp(claims.exp)
            .map_err(|_| AppError::unauthenticated())?;
        if expires_at <= now {
            return Err(AppError::unauthenticated());
        }
        self.revocations.revoke(issuer, jti, expires_at, now)
    }

    /// Issue a compact JWS (header.payload.signature). `kid` is always emitted
    /// so verification and rollover select a specific configured key.
    pub fn sign(&self, claims: &JwtClaims) -> String {
        let header = serde_json::json!({
            "alg": "HS256",
            "typ": "JWT",
            "kid": self.active_kid,
        });
        let header_b64 = b64url_encode(header.to_string().as_bytes());
        let payload_b64 = b64url_encode(&serde_json::to_vec(claims).expect("claims serialize"));
        let signing_input = format!("{header_b64}.{payload_b64}");
        let tag = crate::signed::hmac_sha256(
            self.keys
                .get(&self.active_kid)
                .expect("active key validated"),
            signing_input.as_bytes(),
        );
        format!("{signing_input}.{}", b64url_encode(&tag))
    }

    /// Verify a compact JWS and return claims. Every failure maps to the same
    /// unauthenticated response to avoid creating a validation oracle.
    pub fn verify(&self, token: &str) -> Result<JwtClaims, AppError> {
        if token.len() > MAX_JWT_BYTES {
            return Err(AppError::unauthenticated());
        }
        let mut parts = token.split('.');
        let header_b64 = parts.next().ok_or_else(AppError::unauthenticated)?;
        let payload_b64 = parts.next().ok_or_else(AppError::unauthenticated)?;
        let sig_b64 = parts.next().ok_or_else(AppError::unauthenticated)?;
        if parts.next().is_some() {
            return Err(AppError::unauthenticated());
        }

        let header_bytes = b64url_decode(header_b64).ok_or_else(AppError::unauthenticated)?;
        let header: serde_json::Value =
            serde_json::from_slice(&header_bytes).map_err(|_| AppError::unauthenticated())?;
        if header.get("alg").and_then(|v| v.as_str()) != Some("HS256")
            || header
                .get("typ")
                .and_then(|v| v.as_str())
                .is_some_and(|typ| !typ.eq_ignore_ascii_case("JWT"))
            || header.get("crit").is_some()
            || header.get("b64").and_then(|v| v.as_bool()) == Some(false)
        {
            return Err(AppError::unauthenticated());
        }
        let kid = match header.get("kid").and_then(|value| value.as_str()) {
            Some(kid) => kid,
            None if self.keys.len() == 1 => {
                self.keys.keys().next().map(String::as_str).unwrap_or("")
            }
            None => return Err(AppError::unauthenticated()),
        };
        let key = self.keys.get(kid).ok_or_else(AppError::unauthenticated)?;

        let signing_input = format!("{header_b64}.{payload_b64}");
        let expected = crate::signed::hmac_sha256(key, signing_input.as_bytes());
        let provided = b64url_decode(sig_b64).ok_or_else(AppError::unauthenticated)?;
        if !crate::signed::constant_time_eq(&expected, &provided) {
            return Err(AppError::unauthenticated());
        }

        let payload_bytes = b64url_decode(payload_b64).ok_or_else(AppError::unauthenticated)?;
        let claims: JwtClaims =
            serde_json::from_slice(&payload_bytes).map_err(|_| AppError::unauthenticated())?;
        let now = OffsetDateTime::now_utc();
        self.validate_claims(&claims, now.unix_timestamp())?;
        let issuer = claims.iss.as_deref().unwrap_or("");
        let jti = claims
            .jti
            .as_deref()
            .ok_or_else(AppError::unauthenticated)?;
        // Storage failures propagate as an infrastructure error and are never
        // interpreted as a clean revocation lookup. This is fail-closed.
        if self.revocations.is_revoked(issuer, jti, now)?
            || self.revocations.is_subject_revoked(
                issuer,
                &claims.sub,
                claims.iat.ok_or_else(AppError::unauthenticated)?,
            )?
        {
            return Err(AppError::unauthenticated());
        }
        Ok(claims)
    }

    fn validate_claims(&self, claims: &JwtClaims, now: i64) -> Result<(), AppError> {
        let skew = self.validation.clock_skew_seconds;
        let iat = claims.iat.ok_or_else(AppError::unauthenticated)?;
        let jti = claims
            .jti
            .as_deref()
            .filter(|value| {
                !value.is_empty() && value.len() <= 128 && !value.chars().any(char::is_control)
            })
            .ok_or_else(AppError::unauthenticated)?;
        if claims.sub.is_empty() || claims.sub.len() > 128 || claims.sub.chars().any(char::is_control)
            || claims.iss.as_ref().is_some_and(|issuer| issuer.len() > 512 || issuer.chars().any(char::is_control))
            || claims.aud.as_ref().is_some_and(|audience| match audience {
                JwtAudience::One(value) => value.is_empty() || value.len() > 256 || value.chars().any(char::is_control),
                JwtAudience::Many(values) => values.is_empty() || values.len() > 16 || values.iter().any(|value| value.is_empty() || value.len() > 256 || value.chars().any(char::is_control)),
            })
            || jti.is_empty()
            // Issued-at is an assertion about issuer history, not a
            // not-before policy; accepting future iat would let pre-reset
            // credentials evade subject-wide cutoff revocation.
            || iat > now
            || claims.exp <= now.saturating_sub(skew)
            || claims.exp <= iat
            || claims.exp.saturating_sub(iat) > self.validation.max_lifetime_seconds
            || claims.nbf.is_some_and(|nbf| nbf > now.saturating_add(skew))
        {
            return Err(AppError::unauthenticated());
        }
        if let Some(expected) = &self.validation.expected_issuer {
            if claims.iss.as_deref() != Some(expected.as_str()) {
                return Err(AppError::unauthenticated());
            }
        }
        if let Some(expected) = &self.validation.expected_audience {
            if !claims
                .aud
                .as_ref()
                .is_some_and(|audience| audience.contains(expected))
            {
                return Err(AppError::unauthenticated());
            }
        }
        Ok(())
    }
}

fn valid_kid(kid: &str) -> bool {
    !kid.is_empty()
        && kid.len() <= 64
        && kid
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
}

// ------------------------------------------------------------- base64url

/// URL-safe base64 without padding (RFC 4648 §5), matching kelson-tokens.
pub(crate) fn b64url_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((triple >> 18) & 0x3F) as usize] as char);
        out.push(ALPHABET[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((triple >> 6) & 0x3F) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(triple & 0x3F) as usize] as char);
        }
    }
    out
}

fn b64url_val(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some((c - b'A') as u32),
        b'a'..=b'z' => Some((c - b'a') as u32 + 26),
        b'0'..=b'9' => Some((c - b'0') as u32 + 52),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

/// Decode URL-safe base64 (no padding accepted). Per RFC 7515 any non-zero
/// leftover bits in the final group are ignored (interop-tolerant); invalid
/// characters or padding reject.
pub(crate) fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let bytes = s.as_bytes();
    if bytes.contains(&b'=') {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4 + 1);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for &b in bytes {
        let v = b64url_val(b)?;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;

    fn signer() -> JwtHs256 {
        JwtHs256::new(b"jwt-interop-test-secret-32-bytes-minimum".to_vec())
            .expect("the fixture key meets the minimum")
    }

    fn claims(ttl: Duration) -> JwtClaims {
        let now = OffsetDateTime::now_utc();
        JwtClaims {
            sub: "11111111-1111-7111-8111-111111111111".into(),
            tenant: Some("22222222-2222-7222-8222-222222222222".into()),
            exp: (now + ttl).unix_timestamp(),
            iat: Some(now.unix_timestamp()),
            nbf: None,
            jti: Some("jti-1".into()),
            iss: None,
            aud: None,
        }
    }

    #[test]
    fn sign_and_verify_roundtrip() {
        let s = signer();
        let token = s.sign(&claims(Duration::minutes(10)));
        let got = s.verify(&token).unwrap();
        assert_eq!(got.sub, "11111111-1111-7111-8111-111111111111");
        assert_eq!(
            got.tenant.as_deref(),
            Some("22222222-2222-7222-8222-222222222222")
        );
    }

    #[test]
    fn expired_token_rejected() {
        let s = signer();
        let token = s.sign(&claims(Duration::minutes(-1)));
        assert!(s.verify(&token).is_err());
    }

    #[test]
    fn wrong_secret_rejected() {
        let token = signer().sign(&claims(Duration::minutes(10)));
        let other = JwtHs256::new(b"a-different-secret-32-bytes-minimum".to_vec())
            .expect("the fixture key meets the minimum");
        assert!(other.verify(&token).is_err());
    }

    #[test]
    fn tampered_payload_rejected() {
        let s = signer();
        let token = s.sign(&claims(Duration::minutes(10)));
        let mut parts: Vec<String> = token.split('.').map(str::to_string).collect();
        // Flip a character in the payload segment.
        let mut payload = parts[1].clone();
        let last = payload.pop().unwrap();
        payload.push(if last == 'A' { 'B' } else { 'A' });
        parts[1] = payload;
        assert!(s.verify(&parts.join(".")).is_err());
    }

    #[test]
    fn alg_none_rejected() {
        let header = b64url_encode(br#"{"alg":"none","typ":"JWT"}"#);
        let payload = b64url_encode(
            serde_json::to_vec(&claims(Duration::minutes(10)))
                .unwrap()
                .as_slice(),
        );
        let forged = format!("{header}.{payload}.");
        assert!(signer().verify(&forged).is_err());
    }

    #[test]
    fn alg_substitution_rejected() {
        let s = signer();
        let token = s.sign(&claims(Duration::minutes(10)));
        let mut parts: Vec<String> = token.split('.').map(str::to_string).collect();
        // Swap the header for an RS256 declaration; signature is now over a
        // different header, so verification must fail.
        parts[0] = b64url_encode(br#"{"alg":"RS256","typ":"JWT"}"#);
        assert!(s.verify(&parts.join(".")).is_err());
    }

    #[test]
    fn strict_issuer_and_audience_are_enforced() {
        let mut keys = BTreeMap::new();
        keys.insert(
            "primary".to_string(),
            b"strict-jwt-secret-32-bytes-minimum".to_vec(),
        );
        let strict = JwtHs256::new_with_keyring(
            "primary",
            keys,
            JwtValidationPolicy::strict("https://issuer.example.test", "kelson-api"),
        )
        .unwrap();
        let mut valid = claims(Duration::minutes(5));
        valid.iss = Some("https://issuer.example.test".into());
        valid.aud = Some(JwtAudience::Many(vec![
            "other-api".into(),
            "kelson-api".into(),
        ]));
        assert!(strict.verify(&strict.sign(&valid)).is_ok());

        let mut wrong_issuer = valid.clone();
        wrong_issuer.iss = Some("https://attacker.example.test".into());
        assert!(strict.verify(&strict.sign(&wrong_issuer)).is_err());
        let mut wrong_audience = valid;
        wrong_audience.aud = Some(JwtAudience::One("other-api".into()));
        assert!(strict.verify(&strict.sign(&wrong_audience)).is_err());
    }

    #[test]
    fn key_rotation_accepts_old_key_until_removed() {
        let mut old_keys = BTreeMap::new();
        old_keys.insert(
            "old".to_string(),
            b"old-jwt-key-material-32-bytes-minimum".to_vec(),
        );
        let old =
            JwtHs256::new_with_keyring("old", old_keys, JwtValidationPolicy::default()).unwrap();
        let old_token = old.sign(&claims(Duration::minutes(5)));

        let mut rotated_keys = BTreeMap::new();
        rotated_keys.insert(
            "old".to_string(),
            b"old-jwt-key-material-32-bytes-minimum".to_vec(),
        );
        rotated_keys.insert(
            "new".to_string(),
            b"new-jwt-key-material-32-bytes-minimum".to_vec(),
        );
        let rotated =
            JwtHs256::new_with_keyring("new", rotated_keys, JwtValidationPolicy::default())
                .unwrap();
        assert!(rotated.verify(&old_token).is_ok());
        let newly_issued = rotated.sign(&claims(Duration::minutes(5)));
        let header = b64url_decode(newly_issued.split('.').next().unwrap()).unwrap();
        let header: serde_json::Value = serde_json::from_slice(&header).unwrap();
        assert_eq!(header.get("kid").and_then(|v| v.as_str()), Some("new"));

        let mut retired_keys = BTreeMap::new();
        retired_keys.insert(
            "new".to_string(),
            b"new-jwt-key-material-32-bytes-minimum".to_vec(),
        );
        let retired =
            JwtHs256::new_with_keyring("new", retired_keys, JwtValidationPolicy::default())
                .unwrap();
        assert!(retired.verify(&old_token).is_err());
    }

    #[test]
    fn unknown_kid_and_bad_key_material_are_rejected() {
        let signer = signer();
        let mut token_parts: Vec<String> = signer
            .sign(&claims(Duration::minutes(5)))
            .split('.')
            .map(str::to_string)
            .collect();
        let header = b64url_encode(br#"{"alg":"HS256","typ":"JWT","kid":"unknown"}"#);
        let signing_input = format!("{header}.{}", token_parts[1]);
        let signature = crate::signed::hmac_sha256(
            b"jwt-interop-test-secret-32-bytes-minimum",
            signing_input.as_bytes(),
        );
        token_parts[0] = header;
        token_parts[2] = b64url_encode(&signature);
        assert!(signer.verify(&token_parts.join(".")).is_err());

        let mut weak = BTreeMap::new();
        weak.insert("primary".into(), b"short".to_vec());
        assert!(
            JwtHs256::new_with_keyring("primary", weak, JwtValidationPolicy::default()).is_err()
        );
    }

    /// The convenience constructor reports a short key as an error instead of
    /// panicking. It delegates to `new_with_keyring`, which already refused
    /// this; the old `.expect(...)` turned that refusal into a process abort,
    /// so an embedder wiring a short secret was crashed by configuration
    /// rather than told about it. Both constructors must agree on the rule.
    #[test]
    fn the_convenience_constructor_refuses_a_short_key_instead_of_panicking() {
        let short = JwtHs256::new(b"too-short".to_vec());
        assert!(
            short.is_err(),
            "a key under MIN_HMAC_KEY_BYTES must be a validation error, not a panic"
        );
        // Exactly one byte under the floor is still refused: this pins the
        // boundary rather than "some short key".
        assert!(JwtHs256::new(vec![b'k'; MIN_HMAC_KEY_BYTES - 1]).is_err());
        // At the floor it is accepted, so the rule is not accidentally stricter
        // than `new_with_keyring`.
        assert!(JwtHs256::new(vec![b'k'; MIN_HMAC_KEY_BYTES]).is_ok());
    }

    #[test]
    fn future_not_before_and_excessive_lifetime_are_rejected() {
        let signer = signer();
        let mut future = claims(Duration::minutes(5));
        future.nbf = Some((OffsetDateTime::now_utc() + Duration::minutes(2)).unix_timestamp());
        assert!(signer.verify(&signer.sign(&future)).is_err());

        let mut excessive = claims(Duration::days(2));
        assert!(signer.verify(&signer.sign(&excessive)).is_err());
        excessive.exp = (OffsetDateTime::now_utc() - Duration::seconds(1)).unix_timestamp();
        assert!(signer.verify(&signer.sign(&excessive)).is_err());
    }

    #[test]
    fn future_issued_at_is_rejected_even_inside_clock_skew_window() {
        let signer = signer();
        let mut future = claims(Duration::minutes(5));
        future.iat = Some((OffsetDateTime::now_utc() + Duration::seconds(10)).unix_timestamp());
        future.exp = future.iat.unwrap() + 120;
        assert!(signer.verify(&signer.sign(&future)).is_err());
    }

    #[test]
    fn explicit_revocation_refuses_token_until_expiry() {
        let signer = signer();
        let claims = claims(Duration::minutes(5));
        let token = signer.sign(&claims);
        assert!(signer.verify(&token).is_ok());
        signer.revoke(&claims).unwrap();
        assert!(signer.verify(&token).is_err());
        // Revocation API is idempotent while the token is still live.
        signer.revoke(&claims).unwrap();
    }

    #[test]
    fn revocation_is_scoped_by_issuer_and_jti() {
        let store = Arc::new(InMemoryJwtRevocationStore::new());
        let signer = JwtHs256::new(b"jwt-interop-test-secret-32-bytes-minimum".to_vec())
            .expect("the fixture key meets the minimum")
            .with_revocation_store(store.clone());
        let mut first = claims(Duration::minutes(5));
        first.iss = Some("https://issuer-a.example".into());
        let token_a = signer.sign(&first);
        signer.revoke(&first).unwrap();
        assert!(signer.verify(&token_a).is_err());

        let mut second = first.clone();
        second.iss = Some("https://issuer-b.example".into());
        let token_b = signer.sign(&second);
        assert!(signer.verify(&token_b).is_ok());
    }

    #[test]
    fn revoked_token_does_not_become_valid_after_store_failure() {
        struct FailingStore;
        impl JwtRevocationStore for FailingStore {
            fn is_revoked(&self, _: &str, _: &str, _: OffsetDateTime) -> Result<bool, AppError> {
                Err(AppError::persistence("revocation store unavailable"))
            }
            fn revoke(
                &self,
                _: &str,
                _: &str,
                _: OffsetDateTime,
                _: OffsetDateTime,
            ) -> Result<(), AppError> {
                Err(AppError::persistence("revocation store unavailable"))
            }
            fn is_subject_revoked(&self, _: &str, _: &str, _: i64) -> Result<bool, AppError> {
                Err(AppError::persistence("revocation store unavailable"))
            }
            fn revoke_subject(&self, _: &str, _: &str, _: i64) -> Result<(), AppError> {
                Err(AppError::persistence("revocation store unavailable"))
            }
            fn purge_expired(&self, _: OffsetDateTime, _: u32) -> Result<u64, AppError> {
                Err(AppError::persistence("revocation store unavailable"))
            }
        }
        let signer = JwtHs256::new(b"jwt-interop-test-secret-32-bytes-minimum".to_vec())
            .expect("the fixture key meets the minimum")
            .with_revocation_store(Arc::new(FailingStore));
        let token = signer.sign(&claims(Duration::minutes(5)));
        assert!(signer.verify(&token).is_err());
    }

    #[test]
    fn malformed_shapes_rejected() {
        let s = signer();
        assert!(s.verify("").is_err());
        assert!(s.verify("not-a-jwt").is_err());
        assert!(s.verify("a.b").is_err());
        assert!(s.verify("a.b.c.d").is_err());
        assert!(s.verify("!!!.@@@.###").is_err());
    }

    #[test]
    fn padding_in_signature_rejected() {
        let s = signer();
        let token = s.sign(&claims(Duration::minutes(10)));
        assert!(s.verify(&format!("{token}=")).is_err());
    }

    #[test]
    fn base64url_roundtrip() {
        for input in [
            b"".to_vec(),
            b"a".to_vec(),
            b"ab".to_vec(),
            b"abc".to_vec(),
            (0u8..=255).collect(),
        ] {
            let encoded = b64url_encode(&input);
            assert!(!encoded.contains('='));
            let decoded = b64url_decode(&encoded).unwrap();
            assert_eq!(decoded, input, "roundtrip len={}", input.len());
        }
    }
    #[test]
    fn subject_revocation_invalidates_pre_reset_tokens() {
        let mut keys = BTreeMap::new();
        keys.insert(
            "primary".to_string(),
            b"strict-jwt-secret-32-bytes-minimum".to_vec(),
        );
        let jwt = JwtHs256::new_with_keyring(
            "primary",
            keys,
            JwtValidationPolicy::strict("https://issuer.example.test", "kelson-api"),
        )
        .unwrap();
        let mut old_claims = claims(Duration::minutes(5));
        old_claims.iss = Some("https://issuer.example.test".into());
        old_claims.aud = Some(JwtAudience::One("kelson-api".into()));
        let old = jwt.sign(&old_claims);
        jwt.revoke_subject("11111111-1111-7111-8111-111111111111")
            .unwrap();
        assert!(jwt.verify(&old).is_err());
    }
}
