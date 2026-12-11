//! AES-256-GCM at-rest sealer (blueprint L27, S3 item 41).
//!
//! Concrete [`Sealer`] implementation for encryption at rest: AES-256-GCM
//! (authenticated encryption), 96-bit random nonce per seal, algorithm and
//! key identity recorded in the [`SealedEnvelope`]. aes-gcm is a RustCrypto crate;
//! justified in DEPENDENCY-POLICY.md alongside sha2 for the security class.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use eghil_foundation::{
    codes, AppError, ErrorCategory, Retryability, SealedEnvelope, Sealer, Secret, Severity,
};
use rand::RngCore;

/// Algorithm identifier recorded in [`SealedEnvelope::alg`].
pub const ALG_AES256_GCM: &str = "AES-256-GCM";
/// Master key length: 32 bytes (256 bits).
pub const KEY_LEN: usize = 32;
/// Per-seal nonce length: 96 bits (NIST-recommended for GCM).
pub const NONCE_LEN: usize = 12;

/// AES-256-GCM sealer holding one master key.
pub struct AesGcmSealer {
    key: [u8; KEY_LEN],
}

impl AesGcmSealer {
    pub fn new(key: [u8; KEY_LEN]) -> Self {
        Self { key }
    }

    /// Build from a [`Secret`] holding exactly 32 bytes.
    pub fn from_secret(key: &Secret) -> Result<Self, AppError> {
        let raw = key.expose().as_bytes();
        if raw.len() != KEY_LEN {
            return Err(AppError::validation(format!(
                "AES-256-GCM master key must be exactly {KEY_LEN} bytes (got {})",
                raw.len()
            )));
        }
        let mut key = [0u8; KEY_LEN];
        key.copy_from_slice(raw);
        Ok(Self { key })
    }

    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&self.key))
    }
}

impl Drop for AesGcmSealer {
    /// Best-effort wipe of the master-key copy held by this sealer.
    fn drop(&mut self) {
        for byte in self.key.iter_mut() {
            // SAFETY: exclusive reference to our own key copy.
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
    }
}

impl Sealer for AesGcmSealer {
    fn seal(&self, key_id: &str, secret: &Secret) -> Result<SealedEnvelope, AppError> {
        let mut nonce_bytes = [0u8; NONCE_LEN];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = self
            .cipher()
            .encrypt(nonce, secret.expose().as_bytes())
            .map_err(|_| {
                AppError::new(
                    codes::INTERNAL,
                    ErrorCategory::Internal,
                    Severity::Medium,
                    Retryability::Retryable,
                    "seal failed",
                )
            })?;
        Ok(SealedEnvelope::new(
            ALG_AES256_GCM,
            key_id,
            nonce_bytes.to_vec(),
            ciphertext,
        ))
    }

    fn open(&self, envelope: &SealedEnvelope) -> Result<Secret, AppError> {
        if envelope.alg != ALG_AES256_GCM {
            return Err(AppError::validation(format!(
                "unsupported envelope alg {}",
                envelope.alg
            )));
        }
        if envelope.nonce.len() != NONCE_LEN {
            return Err(AppError::validation(format!(
                "envelope nonce must be {NONCE_LEN} bytes"
            )));
        }
        let nonce = Nonce::from_slice(&envelope.nonce);
        let plaintext = self
            .cipher()
            .decrypt(nonce, envelope.ciphertext.as_slice())
            .map_err(|_| {
                AppError::new(
                    codes::ELEVATION,
                    ErrorCategory::Authorization,
                    Severity::High,
                    Retryability::NotRetryable,
                    "envelope authentication failed",
                )
            })?;
        Secret::from_bytes(plaintext)
    }
}

/// A **key ring**: the current master key seals, every retired key can still
/// open.
///
/// The rotation contract the [`SealedEnvelope`] documents ("master key identity that
/// sealed this envelope") only holds with a ring: rotating the key without
/// retiring the old one makes every previously sealed value unreadable. This
/// sealer closes that:
///
/// - `seal` always uses the **current** key and records **its** id, so a new
///   envelope is never written under a retired key;
/// - `open` picks the key by the envelope's own `key_id` — the current key, or
///   a retired one — so **an envelope sealed before the rotation still opens**;
/// - an envelope whose `key_id` is in no ring entry is **refused** (fail
///   closed), never opened with the wrong key.
pub struct RotatingSealer {
    current_id: String,
    current: AesGcmSealer,
    /// Retired keys, oldest first. A retired key can OPEN, never seal.
    retired: Vec<(String, AesGcmSealer)>,
}

impl RotatingSealer {
    /// A ring whose current key is `current_id`.
    pub fn new(current_id: impl Into<String>, current: AesGcmSealer) -> Self {
        Self {
            current_id: current_id.into(),
            current,
            retired: Vec::new(),
        }
    }

    /// Build from a [`Secret`] holding exactly 32 bytes.
    pub fn from_secret(current_id: impl Into<String>, key: &Secret) -> Result<Self, AppError> {
        Ok(Self::new(current_id, AesGcmSealer::from_secret(key)?))
    }

    /// Retire a key: it keeps opening its own envelopes, and stops sealing.
    pub fn with_retired(mut self, key_id: impl Into<String>, key: AesGcmSealer) -> Self {
        self.retired.push((key_id.into(), key));
        self
    }

    /// The key identity new envelopes are sealed under.
    pub fn current_key_id(&self) -> &str {
        &self.current_id
    }

    /// The retired key identities (for diagnostics).
    pub fn retired_key_ids(&self) -> Vec<&str> {
        self.retired.iter().map(|(id, _)| id.as_str()).collect()
    }
}

impl Sealer for RotatingSealer {
    /// Seal under the **current** key. The `key_id` argument is ignored on
    /// purpose: the ring decides which key writes, so a caller cannot seal
    /// under a retired key by mistake.
    fn seal(&self, _key_id: &str, secret: &Secret) -> Result<SealedEnvelope, AppError> {
        self.current.seal(&self.current_id, secret)
    }

    /// Open with the key the envelope names — the current one, or a retired
    /// one. An envelope whose key id is in no ring entry is refused.
    fn open(&self, envelope: &SealedEnvelope) -> Result<Secret, AppError> {
        if envelope.key_id == self.current_id {
            return self.current.open(envelope);
        }
        match self.retired.iter().find(|(id, _)| *id == envelope.key_id) {
            Some((_, sealer)) => sealer.open(envelope),
            None => Err(AppError::new(
                codes::ELEVATION,
                ErrorCategory::Authorization,
                Severity::High,
                Retryability::NotRetryable,
                "no key in the ring for this envelope's key identity",
            )),
        }
    }
}

/// The HKDF-SHA256 (RFC 5869) salt for the PHI lane.
const PHI_SALT: &[u8] = b"kelson-phi-hkdf-salt-v1";

/// MNC-019: derive the PHI master key from the application key.
///
/// One secret (`app.key`) seeds many purposes. Encrypting PHI *with* that
/// secret would mean every consumer of it — chain signatures, reset tokens —
/// can open the PHI envelopes, and rotating `app.key` would silently change
/// the PHI key. HKDF (extract, then one expand block) bound to a purpose label
/// gives a 256-bit key that is only ever the PHI key, so a PHI rotation is a
/// deliberate `phi.v1 → phi.v2` step and the envelope records which one wrote
/// it.
///
/// `key_id` is the label, not a secret: it enters the expand info so two
/// labels over the same app key answer with two unrelated keys.
pub fn derive_phi_key(app_key: &[u8], key_id: &str) -> [u8; KEY_LEN] {
    // extract: PRK = HMAC(salt, IKM)
    let prk = eghil_integrity::hmac_sha256(PHI_SALT, app_key);
    // expand, one block (T(1) = HMAC(PRK, info || 0x01)) — exactly KEY_LEN out
    let info = format!("kelson.phi.{key_id}");
    let mut block = Vec::with_capacity(info.len() + 1);
    block.extend_from_slice(info.as_bytes());
    block.push(0x01);
    eghil_integrity::hmac_sha256(&prk, &block)
}

/// [`derive_phi_key`] wired to the cipher: the sealer a PHI-aware boot binds.
pub fn phi_sealer(app_key: &[u8], key_id: &str) -> AesGcmSealer {
    AesGcmSealer::new(derive_phi_key(app_key, key_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sealer() -> AesGcmSealer {
        AesGcmSealer::new([7u8; KEY_LEN])
    }

    /// **Rotation**: an envelope sealed under the OLD key still opens after
    /// the ring rotates, and new envelopes are written under the new key.
    #[test]
    fn a_rotated_key_still_opens_older_envelopes() {
        let old = AesGcmSealer::new([1u8; KEY_LEN]);
        let new = AesGcmSealer::new([2u8; KEY_LEN]);
        let secret = Secret::new("sealed-before-the-rotation");

        // Sealed while `old` was current.
        let legacy = old.seal("master-2025", &secret).unwrap();
        assert_eq!(legacy.key_id, "master-2025");

        // The ring rotates: `new` is current, `old` is retired.
        let ring = RotatingSealer::new("master-2026", new).with_retired("master-2025", old);

        assert_eq!(
            ring.open(&legacy).unwrap(),
            secret,
            "an envelope sealed BEFORE the rotation still opens"
        );

        // New envelopes are written under the new key.
        let fresh = ring.seal("ignored", &secret).unwrap();
        assert_eq!(
            fresh.key_id, "master-2026",
            "the ring decides which key seals"
        );
        assert_eq!(ring.open(&fresh).unwrap(), secret);
        assert_eq!(ring.current_key_id(), "master-2026");
        assert_eq!(ring.retired_key_ids(), vec!["master-2025"]);
    }

    /// Fail closed: an envelope whose key identity is in no ring entry is
    /// REFUSED — never opened with some other key.
    #[test]
    fn an_unknown_key_identity_is_refused() {
        let ring = RotatingSealer::new("master-2026", AesGcmSealer::new([2u8; KEY_LEN]));
        let foreign = AesGcmSealer::new([9u8; KEY_LEN])
            .seal("master-2024", &Secret::new("x"))
            .unwrap();
        let err = ring.open(&foreign).unwrap_err();
        assert_eq!(err.code, codes::ELEVATION);
        assert!(
            err.public_message.contains("no key in the ring"),
            "{}",
            err.public_message
        );
    }

    /// A retired key still authenticates its own envelopes (the ciphertext
    /// check is the sealer's, not the ring's) — and a TAMPERED envelope under a
    /// retired key is still refused.
    #[test]
    fn a_retired_key_still_authenticates_its_own_envelopes() {
        let old = AesGcmSealer::new([1u8; KEY_LEN]);
        let mut env = old.seal("master-2025", &Secret::new("v")).unwrap();
        let ring = RotatingSealer::new("master-2026", AesGcmSealer::new([2u8; KEY_LEN]))
            .with_retired("master-2025", old);
        env.ciphertext[0] ^= 0x01;
        let err = ring.open(&env).unwrap_err();
        assert_eq!(
            err.code,
            codes::ELEVATION,
            "a tampered envelope under a retired key is still refused"
        );
    }

    #[test]
    fn seal_open_roundtrip() {
        let s = sealer();
        let secret = Secret::new("db-password-xyz");
        let env = s.seal("master-2026", &secret).unwrap();
        assert_eq!(env.alg, ALG_AES256_GCM);
        assert_eq!(env.key_id, "master-2026");
        assert_eq!(env.nonce.len(), NONCE_LEN);
        assert_ne!(env.ciphertext.as_slice(), secret.expose().as_bytes());
        assert_eq!(s.open(&env).unwrap(), secret);
    }

    #[test]
    fn fresh_nonce_per_seal() {
        let s = sealer();
        let secret = Secret::new("same-input");
        let a = s.seal("k", &secret).unwrap();
        let b = s.seal("k", &secret).unwrap();
        assert_ne!(a.nonce, b.nonce);
        assert_ne!(a.ciphertext, b.ciphertext);
    }

    #[test]
    fn tampered_ciphertext_rejected() {
        let s = sealer();
        let mut env = s.seal("k", &Secret::new("val")).unwrap();
        env.ciphertext[0] ^= 0x01;
        let err = s.open(&env).unwrap_err();
        assert_eq!(err.code, codes::ELEVATION);
    }

    #[test]
    fn wrong_key_rejected() {
        let a = sealer();
        let b = AesGcmSealer::new([9u8; KEY_LEN]);
        let env = a.seal("k", &Secret::new("val")).unwrap();
        assert!(b.open(&env).is_err());
    }

    #[test]
    fn key_len_validation() {
        assert!(AesGcmSealer::from_secret(&Secret::new("tooshort")).is_err());
        assert!(
            AesGcmSealer::from_secret(&Secret::new("01234567890123456789012345678901")).is_ok()
        );
    }

    #[test]
    fn bad_nonce_and_alg_rejected() {
        let s = sealer();
        let mut env = s.seal("k", &Secret::new("v")).unwrap();
        env.nonce.pop();
        assert!(s.open(&env).is_err());
        env.nonce.push(0);
        env.alg = "OTHER".into();
        assert!(s.open(&env).is_err());
    }

    #[test]
    fn unicode_roundtrip() {
        let s = sealer();
        let secret = Secret::new("multi-script-value-ключ-رمز");
        let env = s.seal("k", &secret).unwrap();
        assert_eq!(s.open(&env).unwrap(), secret);
    }

    /// MNC-019: the PHI key is a PURPOSE-DERIVED child of the app key, not the
    /// app key itself. Same secret, different label → different key; same label,
    /// same secret → the same key (a restart must open yesterday's envelopes).
    #[test]
    fn mnc_019_the_phi_key_is_derived_and_purpose_bound() {
        let app_key = b"base64:twenty-eight-byte-app-key!!";
        let v1 = derive_phi_key(app_key, "phi.v1");
        assert_eq!(v1, derive_phi_key(app_key, "phi.v1"), "stable across boots");
        assert_ne!(v1, derive_phi_key(app_key, "phi.v2"), "the label binds");
        assert_ne!(
            v1.as_slice(),
            app_key.as_slice(),
            "never the app key itself"
        );
        assert_ne!(
            v1,
            derive_phi_key(b"base64:another-app-key-entirely!!!", "phi.v1"),
            "a rotated app key rotates the PHI key"
        );
    }

    /// The derived key is a working 256-bit AES-GCM master key.
    #[test]
    fn mnc_019_the_derived_phi_key_seals_and_opens() {
        let sealer = phi_sealer(b"app-key-material", "phi.v1");
        let secret = Secret::new("Ada Lovelace");
        let env = sealer.seal("phi.v1", &secret).unwrap();
        assert_eq!(env.key_id, "phi.v1");
        assert_ne!(
            std::str::from_utf8(&env.ciphertext)
                .unwrap_or_default()
                .to_string(),
            String::from("Ada Lovelace"),
            "the name never appears in the ciphertext"
        );
        assert_eq!(sealer.open(&env).unwrap(), secret);
    }
}
