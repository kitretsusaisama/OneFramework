//! Token-based authentication support (signed bearer tokens).
//!
//! Provides cryptographically signed auth tokens with expiration, principal, tenant, and role claims.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use kernel::digest::ContentDigest;
use kernel::error::AppError;
use kernel::identity::{PrincipalId, TenantId};

/// Payload carried by a Eghil Auth Token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthClaims {
    pub jti: Uuid,
    pub sub: PrincipalId,
    pub tenant_id: TenantId,
    pub roles: Vec<String>,
    pub issued_at_unix: i64,
    pub expires_at_unix: i64,
}

impl AuthClaims {
    pub fn new(
        principal: PrincipalId,
        tenant: TenantId,
        roles: Vec<String>,
        ttl_seconds: i64,
    ) -> Self {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        Self {
            jti: Uuid::now_v7(),
            sub: principal,
            tenant_id: tenant,
            roles,
            issued_at_unix: now,
            expires_at_unix: now + ttl_seconds,
        }
    }

    pub fn is_expired(&self) -> bool {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        now > self.expires_at_unix
    }
}

/// Token engine for issuing and verifying HMAC-like SHA-256 signed bearer tokens.
#[derive(Clone)]
pub struct TokenEngine {
    secret: Vec<u8>,
}

impl TokenEngine {
    pub fn new(secret: impl Into<Vec<u8>>) -> Self {
        Self {
            secret: secret.into(),
        }
    }

    /// Sign and encode a claims payload into a compact `hex(payload).hex(signature)` token.
    pub fn issue_token(&self, claims: &AuthClaims) -> Result<String, AppError> {
        let payload_json = serde_json::to_vec(claims)
            .map_err(|e| AppError::internal(format!("Failed to serialize claims: {e}")))?;
        let payload_hex = hex_encode(&payload_json);

        let sig = self.compute_signature(payload_hex.as_bytes());
        let sig_hex = hex_encode(&sig);

        Ok(format!("{payload_hex}.{sig_hex}"))
    }

    /// Verify signature and expiration, returning decoded claims.
    pub fn verify_token(&self, token: &str) -> Result<AuthClaims, AppError> {
        let mut parts = token.split('.');
        let payload_hex = parts
            .next()
            .ok_or_else(|| AppError::unauthorized("Malformed auth token"))?;
        let sig_hex = parts
            .next()
            .ok_or_else(|| AppError::unauthorized("Malformed auth token"))?;
        if parts.next().is_some() {
            return Err(AppError::unauthorized("Malformed auth token"));
        }

        let expected_sig = self.compute_signature(payload_hex.as_bytes());
        let expected_sig_hex = hex_encode(&expected_sig);

        // Constant time comparison to prevent timing attacks
        if !constant_time_eq(expected_sig_hex.as_bytes(), sig_hex.as_bytes()) {
            return Err(AppError::unauthorized("Invalid token signature"));
        }

        let payload_bytes = hex_decode(payload_hex)
            .map_err(|_| AppError::unauthorized("Invalid token payload encoding"))?;

        let claims: AuthClaims = serde_json::from_slice(&payload_bytes)
            .map_err(|_| AppError::unauthorized("Invalid token payload"))?;

        if claims.is_expired() {
            return Err(AppError::unauthorized("Token has expired"));
        }

        Ok(claims)
    }

    fn compute_signature(&self, data: &[u8]) -> [u8; 32] {
        // Standard HMAC-SHA256 formulation using ContentDigest
        let mut key = [0u8; 64];
        if self.secret.len() > 64 {
            let hash = ContentDigest::of_bytes(&self.secret);
            key[..32].copy_from_slice(hash.as_bytes());
        } else {
            key[..self.secret.len()].copy_from_slice(&self.secret);
        }

        let mut o_pad = [0x5cu8; 64];
        let mut i_pad = [0x36u8; 64];
        for i in 0..64 {
            o_pad[i] ^= key[i];
            i_pad[i] ^= key[i];
        }

        let mut inner_input = Vec::with_capacity(64 + data.len());
        inner_input.extend_from_slice(&i_pad);
        inner_input.extend_from_slice(data);
        let inner_hash = ContentDigest::of_bytes(&inner_input);

        let mut outer_input = Vec::with_capacity(64 + 32);
        outer_input.extend_from_slice(&o_pad);
        outer_input.extend_from_slice(inner_hash.as_bytes());
        *ContentDigest::of_bytes(&outer_input).as_bytes()
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut s, "{:02x}", b);
    }
    s
}

fn hex_decode(hex: &str) -> Result<Vec<u8>, ()> {
    if !hex.len().is_multiple_of(2) {
        return Err(());
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| ()))
        .collect()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
