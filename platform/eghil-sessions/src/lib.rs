//! # kelson-session
//! Opt-in server sessions (blueprint L25, D-66, S3). Sessions are OFF by
//! default; the runtime enables them explicitly (stateless JWT covers most
//! API traffic). When enabled they back browser flows that need revocable,
//! server-side state: the REQUEST service lifetime (STAGE-0-SPEC §6) hangs a
//! `Session` off each HTTP request.
//!
//! Semantics (Laravel-shaped, spec-hardened):
//! - Idle timeout: session dies if unseen for `idle_secs` (sliding).
//! - Absolute timeout: session dies `absolute_secs` after creation, no matter
//!   how active (limits stolen-cookie lifetime).
//! - Regenerate id on privilege change (login/privilege escalation) to kill
//!   session-fixation; the data carries over, the id does not.
//! - CSRF token is derived from the session id + a server secret (HMAC-style
//!   sha256 mix), so issuing it needs no storage and forgery needs the secret.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use eghil_foundation::{AppError, PrincipalId, TenantId};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};

/// Opaque session key. 256 bits of CSPRNG, hex-encoded on the wire. NOT a
/// uuid — session ids must be unguessable, not just unique.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(String);

impl SessionId {
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut bytes);
        Self(hex(&bytes))
    }

    pub fn parse(raw: &str) -> Result<Self, AppError> {
        if raw.len() == 64
            && raw
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            Ok(Self(raw.to_string()))
        } else {
            Err(AppError::validation("malformed session id"))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn hex(bytes: &[u8]) -> String {
    const NIBBLES: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(NIBBLES[(b >> 4) as usize] as char);
        out.push(NIBBLES[(b & 0xf) as usize] as char);
    }
    out
}

/// Session timeout policy (seconds). Zero disables that bound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionPolicy {
    /// Sliding idle window; default 30 minutes.
    pub idle_secs: u64,
    /// Absolute lifetime from creation; default 8 hours.
    pub absolute_secs: u64,
    /// Wave 4 Phase 7 remember-me (docs/19 L220): cookie `Max-Age` for a
    /// `remember: true` login; default 30 days (vs the 8 hour default
    /// cookie). Server-side idle/absolute bounds stay as configured.
    #[serde(default = "default_remember_ttl")]
    pub remember_ttl: u64,
}

fn default_remember_ttl() -> u64 {
    2_592_000 // 30 days
}

impl Default for SessionPolicy {
    fn default() -> Self {
        Self {
            idle_secs: 1_800,
            absolute_secs: 28_800,
            remember_ttl: default_remember_ttl(),
        }
    }
}

/// One server-side session. `data` is small, PHI-free metadata only (cart id,
/// locale override) — never secrets or health data.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: SessionId,
    pub principal: PrincipalId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tenant: Option<TenantId>,
    #[serde(default)]
    pub data: BTreeMap<String, serde_json::Value>,
    #[serde(with = "time::serde::iso8601")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::iso8601")]
    pub last_seen: OffsetDateTime,
}

impl Session {
    pub fn new(principal: PrincipalId, tenant: Option<TenantId>, now: OffsetDateTime) -> Self {
        Self {
            id: SessionId::generate(),
            principal,
            tenant,
            data: BTreeMap::new(),
            created_at: now,
            last_seen: now,
        }
    }

    pub fn expired(&self, now: OffsetDateTime, policy: &SessionPolicy) -> bool {
        // Stored timestamps must be monotonic and cannot be in the future. A
        // corrupt/future-dated session is rejected rather than extended.
        if self.created_at > now || self.last_seen > now || self.last_seen < self.created_at {
            return true;
        }
        if policy.idle_secs > 0
            && (now - self.last_seen) >= duration_from_secs_saturating(policy.idle_secs)
        {
            return true;
        }
        if policy.absolute_secs > 0
            && (now - self.created_at) >= duration_from_secs_saturating(policy.absolute_secs)
        {
            return true;
        }
        false
    }

    /// HMAC-SHA-256 CSRF token bound to the opaque session, principal and
    /// tenant. The message uses fixed-width IDs and explicit domain separation.
    pub fn csrf_token(&self, secret: &[u8]) -> String {
        let mut message = Vec::with_capacity(96);
        message.extend_from_slice(b"KELSON-CSRF-V1\0");
        message.extend_from_slice(self.id.as_str().as_bytes());
        message.extend_from_slice(self.principal.as_uuid().as_bytes());
        match self.tenant {
            Some(tenant) => {
                message.push(1);
                message.extend_from_slice(tenant.as_uuid().as_bytes());
            }
            None => message.push(0),
        }
        hex(&hmac_sha256(secret, &message))
    }

    /// Wave 4 Phase 7: did this session log in with `remember: true`? The
    /// flag lives in the bag (so id regeneration preserves it) and drives the
    /// issued cookie's `Max-Age` (`SessionPolicy::remember_ttl`).
    pub fn remembered(&self) -> bool {
        self.data.get("remember") == Some(&serde_json::json!(true))
    }
}

fn duration_from_secs_saturating(seconds: u64) -> Duration {
    Duration::seconds(i64::try_from(seconds).unwrap_or(i64::MAX))
}

fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    const BLOCK: usize = 64;
    let mut key_block = [0u8; BLOCK];
    if key.len() > BLOCK {
        let digest = Sha256::digest(key);
        key_block[..digest.len()].copy_from_slice(&digest);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }
    let mut inner_pad = [0x36u8; BLOCK];
    let mut outer_pad = [0x5cu8; BLOCK];
    for index in 0..BLOCK {
        inner_pad[index] ^= key_block[index];
        outer_pad[index] ^= key_block[index];
    }
    let mut inner = Sha256::new();
    inner.update(inner_pad);
    inner.update(message);
    let inner_digest = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(outer_pad);
    outer.update(inner_digest);
    let digest = outer.finalize();
    let mut result = [0u8; 32];
    result.copy_from_slice(&digest);
    result
}

/// Session storage port. `kelson-cache-memory`-style in-memory ships here;
/// redis/postgres adapters later share the same trait.
pub trait SessionStore: Send + Sync {
    fn load(&self, id: &SessionId) -> Result<Option<Session>, AppError>;
    /// Insert-only creation. A collision must fail; this must never become an upsert.
    fn create(&self, session: &Session) -> Result<(), AppError>;
    /// Update an existing session only. Missing sessions must never be recreated.
    fn save(&self, session: &Session) -> Result<(), AppError>;
    fn delete(&self, id: &SessionId) -> Result<(), AppError>;
    /// Atomically load, validate expiry and touch under one store-level lock/transaction.
    fn touch(
        &self,
        id: &SessionId,
        now: OffsetDateTime,
        policy: &SessionPolicy,
    ) -> Result<Option<Session>, AppError>;
    /// Atomically replace the session identifier while preserving the session payload.
    fn rotate(
        &self,
        id: &SessionId,
        new_id: SessionId,
        now: OffsetDateTime,
        policy: &SessionPolicy,
    ) -> Result<Option<Session>, AppError>;
    /// Atomically mutate one data key on a live session.
    fn put_data(
        &self,
        id: &SessionId,
        key: String,
        value: serde_json::Value,
        now: OffsetDateTime,
        policy: &SessionPolicy,
    ) -> Result<(), AppError>;
    /// Atomically remove and return a one-time value (used by flash messages).
    fn take_data(
        &self,
        id: &SessionId,
        key: &str,
        now: OffsetDateTime,
        policy: &SessionPolicy,
    ) -> Result<Option<serde_json::Value>, AppError>;
    /// Return the live session count. Database failures are surfaced; they
    /// must never masquerade as an empty session store.
    fn count(&self) -> Result<usize, AppError>;
    fn sweep(&self, now: OffsetDateTime, policy: &SessionPolicy) -> Result<usize, AppError>;
    fn delete_principal_sessions(&self, principal: PrincipalId) -> Result<usize, AppError>;
}

/// Default in-memory store (single-node dev/test).
#[derive(Debug, Default)]
pub struct InMemorySessionStore {
    inner: RwLock<BTreeMap<SessionId, Session>>,
}

impl InMemorySessionStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn shared() -> Arc<Self> {
        Arc::new(Self::new())
    }
}

impl SessionStore for InMemorySessionStore {
    fn load(&self, id: &SessionId) -> Result<Option<Session>, AppError> {
        Ok(self.inner.read().unwrap().get(id).cloned())
    }

    fn create(&self, session: &Session) -> Result<(), AppError> {
        let mut map = self.inner.write().unwrap();
        if map.contains_key(&session.id) {
            return Err(AppError::validation("session identifier collision"));
        }
        map.insert(session.id.clone(), session.clone());
        Ok(())
    }

    fn save(&self, session: &Session) -> Result<(), AppError> {
        let mut map = self.inner.write().unwrap();
        let current = map
            .get_mut(&session.id)
            .ok_or_else(|| AppError::validation("session no longer exists"))?;
        if current.principal != session.principal || current.tenant != session.tenant {
            return Err(AppError::validation(
                "session identity binding is immutable",
            ));
        }
        current.data = session.data.clone();
        if session.last_seen > current.last_seen {
            current.last_seen = session.last_seen;
        }
        Ok(())
    }

    fn delete(&self, id: &SessionId) -> Result<(), AppError> {
        self.inner.write().unwrap().remove(id);
        Ok(())
    }

    fn touch(
        &self,
        id: &SessionId,
        now: OffsetDateTime,
        policy: &SessionPolicy,
    ) -> Result<Option<Session>, AppError> {
        let mut map = self.inner.write().unwrap();
        let Some(session) = map.get_mut(id) else {
            return Ok(None);
        };
        if session.expired(now, policy) {
            map.remove(id);
            return Ok(None);
        }
        if now > session.last_seen {
            session.last_seen = now;
        }
        Ok(Some(session.clone()))
    }

    fn rotate(
        &self,
        id: &SessionId,
        new_id: SessionId,
        now: OffsetDateTime,
        policy: &SessionPolicy,
    ) -> Result<Option<Session>, AppError> {
        let mut map = self.inner.write().unwrap();
        let Some(mut session) = map.get(id).cloned() else {
            return Ok(None);
        };
        if session.expired(now, policy) {
            map.remove(id);
            return Ok(None);
        }
        if map.contains_key(&new_id) {
            return Err(AppError::validation("rotated session identifier collision"));
        }
        session.id = new_id.clone();
        if now > session.last_seen {
            session.last_seen = now;
        }
        map.remove(id);
        map.insert(new_id, session.clone());
        Ok(Some(session))
    }

    fn put_data(
        &self,
        id: &SessionId,
        key: String,
        value: serde_json::Value,
        now: OffsetDateTime,
        policy: &SessionPolicy,
    ) -> Result<(), AppError> {
        let mut map = self.inner.write().unwrap();
        let Some(session) = map.get_mut(id) else {
            return Err(AppError::validation("put on unknown session"));
        };
        if session.expired(now, policy) {
            map.remove(id);
            return Err(AppError::validation("put on expired session"));
        }
        session.data.insert(key, value);
        Ok(())
    }

    fn take_data(
        &self,
        id: &SessionId,
        key: &str,
        now: OffsetDateTime,
        policy: &SessionPolicy,
    ) -> Result<Option<serde_json::Value>, AppError> {
        let mut map = self.inner.write().unwrap();
        let Some(session) = map.get_mut(id) else {
            return Ok(None);
        };
        if session.expired(now, policy) {
            map.remove(id);
            return Ok(None);
        }
        Ok(session.data.remove(key))
    }

    fn count(&self) -> Result<usize, AppError> {
        Ok(self.inner.read().unwrap().len())
    }

    fn delete_principal_sessions(&self, principal: PrincipalId) -> Result<usize, AppError> {
        let mut map = self.inner.write().unwrap();
        let doomed: Vec<SessionId> = map
            .iter()
            .filter(|(_, session)| session.principal == principal)
            .map(|(id, _)| id.clone())
            .collect();
        for id in &doomed {
            map.remove(id);
        }
        Ok(doomed.len())
    }

    fn sweep(&self, now: OffsetDateTime, policy: &SessionPolicy) -> Result<usize, AppError> {
        let mut map = self.inner.write().unwrap();
        let dead: Vec<SessionId> = map
            .iter()
            .filter(|(_, session)| session.expired(now, policy))
            .map(|(id, _)| id.clone())
            .collect();
        let count = dead.len();
        for id in dead {
            map.remove(&id);
        }
        Ok(count)
    }
}

/// Manager: owns store + policy + CSRF secret; exposes the request-lifetime
/// surface. `clock` is injected so expiry is testable and deterministic.
pub struct SessionManager {
    store: Arc<dyn SessionStore>,
    policy: SessionPolicy,
    secret: Vec<u8>,
}

impl SessionManager {
    /// Construct a manager with a cryptographically adequate CSRF key.
    /// Production boot paths should use `try_new` so invalid configuration is
    /// returned as a boot error rather than panicking.
    pub fn new(
        store: Arc<dyn SessionStore>,
        policy: SessionPolicy,
        secret: impl AsRef<[u8]>,
    ) -> Self {
        Self::try_new(store, policy, secret)
            .expect("session CSRF secret must contain at least 32 bytes")
    }

    pub fn try_new(
        store: Arc<dyn SessionStore>,
        policy: SessionPolicy,
        secret: impl AsRef<[u8]>,
    ) -> Result<Self, AppError> {
        let secret = secret.as_ref();
        if secret.len() < 32 {
            return Err(AppError::validation(
                "session CSRF secret must contain at least 32 bytes",
            ));
        }
        if policy.idle_secs == 0 && policy.absolute_secs == 0 {
            return Err(AppError::validation(
                "session policy must enforce an idle or absolute lifetime",
            ));
        }
        if policy.remember_ttl == 0 {
            return Err(AppError::validation(
                "remember-me cookie TTL must be positive",
            ));
        }
        Ok(Self {
            store,
            policy,
            secret: secret.to_vec(),
        })
    }

    pub fn policy(&self) -> &SessionPolicy {
        &self.policy
    }

    pub fn store(&self) -> &Arc<dyn SessionStore> {
        &self.store
    }

    /// Start a new session (login). Caller persists the returned id in the
    /// response cookie.
    pub fn start(
        &self,
        principal: PrincipalId,
        tenant: Option<TenantId>,
        now: OffsetDateTime,
    ) -> Result<Session, AppError> {
        let session = Session::new(principal, tenant, now);
        self.store.create(&session)?;
        Ok(session)
    }

    /// Load + validate + touch. Expired/unknown = `None` (caller treats as
    /// anonymous and clears the cookie), never an error.
    pub fn touch(&self, id: &SessionId, now: OffsetDateTime) -> Result<Option<Session>, AppError> {
        self.store.touch(id, now, &self.policy)
    }

    /// Rotate the session id (post-login / privilege change) while keeping
    /// data. Returns the new session; the old id is deleted.
    pub fn regenerate(
        &self,
        id: &SessionId,
        now: OffsetDateTime,
    ) -> Result<Option<Session>, AppError> {
        self.store
            .rotate(id, SessionId::generate(), now, &self.policy)
    }

    /// Write session data (small, PHI-free).
    pub fn put(
        &self,
        id: &SessionId,
        key: impl Into<String>,
        value: serde_json::Value,
    ) -> Result<(), AppError> {
        self.store.put_data(
            id,
            key.into(),
            value,
            OffsetDateTime::now_utc(),
            &self.policy,
        )
    }

    /// Atomically consume one-time session data.
    pub fn take(
        &self,
        id: &SessionId,
        key: &str,
        now: OffsetDateTime,
    ) -> Result<Option<serde_json::Value>, AppError> {
        self.store.take_data(id, key, now, &self.policy)
    }

    /// Logout / revoke.
    pub fn destroy(&self, id: &SessionId) -> Result<(), AppError> {
        self.store.delete(id)
    }

    /// Verify a CSRF token against a live session. Constant-time compare
    /// (MNC-003): the byte comparison folds every position (up to the longer
    /// side) into one accumulator, so neither the content nor a shared prefix
    /// leaks through response timing — the previous `==` short-circuited at
    /// the first differing byte, a classic timing oracle on the token.
    pub fn verify_csrf(&self, session: &Session, token: &str) -> bool {
        let expected = session.csrf_token(&self.secret);
        constant_time_eq(expected.as_bytes(), token.as_bytes())
    }

    /// Garbage-collect expired sessions; wire into a schedule (item 39).
    /// Returns how many sessions were reaped.
    pub fn sweep(&self, now: OffsetDateTime) -> Result<usize, AppError> {
        self.store.sweep(now, &self.policy)
    }
}

/// MNC-003: content- and length-oblivious byte comparison. Every position is
/// folded into one XOR accumulator (padding the shorter side with zeros), so
/// the work and the observable result do not depend on where — or whether —
/// the inputs differ. The same pattern as `kelson-identity`'s `otp_matches`
/// (each security crate carries its own copy; they cannot share without a
/// layering violation).
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = 0u8;
    let len = a.len().max(b.len());
    for i in 0..len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mgr(store: Arc<dyn SessionStore>) -> SessionManager {
        SessionManager::new(
            store,
            SessionPolicy {
                idle_secs: 60,
                absolute_secs: 3600,
                ..SessionPolicy::default()
            },
            b"unit-secret-32-bytes-minimum-for-kelson",
        )
    }

    fn principal() -> PrincipalId {
        PrincipalId::new()
    }

    #[test]
    fn hmac_sha256_matches_rfc_4231_test_case() {
        assert_eq!(
            hex(&hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843",
        );
    }

    #[test]
    fn constructor_rejects_weak_secret_and_unbounded_policy() {
        assert!(SessionManager::try_new(
            InMemorySessionStore::shared(),
            SessionPolicy::default(),
            b"short",
        )
        .is_err());
        assert!(SessionManager::try_new(
            InMemorySessionStore::shared(),
            SessionPolicy {
                idle_secs: 0,
                absolute_secs: 0,
                ..SessionPolicy::default()
            },
            b"a-sufficiently-long-session-secret-value",
        )
        .is_err());
    }

    #[test]
    fn session_id_is_256bit_hex() {
        let id = SessionId::generate();
        assert_eq!(id.as_str().len(), 64);
        assert!(id.as_str().chars().all(|c| c.is_ascii_hexdigit()));
        assert!(SessionId::parse("zz").is_err());
        assert!(SessionId::parse(&format!(" {}", id.as_str())).is_err());
        assert!(SessionId::parse(&id.as_str().to_ascii_uppercase()).is_err());
        assert_eq!(SessionId::parse(id.as_str()).unwrap(), id);
        assert_ne!(SessionId::generate(), SessionId::generate());
    }

    #[test]
    fn start_touch_destroy_lifecycle() {
        let mgr = mgr(InMemorySessionStore::shared());
        let now = OffsetDateTime::now_utc();
        let s = mgr.start(principal(), None, now).unwrap();
        assert_eq!(mgr.store().count().unwrap(), 1);

        let loaded = mgr.touch(&s.id, now + Duration::seconds(30)).unwrap();
        assert!(loaded.is_some());
        let loaded = loaded.unwrap();
        assert!(loaded.last_seen > s.last_seen);

        mgr.destroy(&s.id).unwrap();
        assert_eq!(mgr.store().count().unwrap(), 0);
        assert!(mgr.touch(&s.id, now).unwrap().is_none());
    }

    #[test]
    fn idle_and_absolute_expiry() {
        let mgr = mgr(InMemorySessionStore::shared());
        let now = OffsetDateTime::now_utc();
        let s = mgr.start(principal(), None, now).unwrap();

        // Inside idle window -> alive.
        assert!(mgr
            .touch(&s.id, now + Duration::seconds(59))
            .unwrap()
            .is_some());
        // Idle expiry: 61s since last touch (which reset last_seen).
        let refreshed = mgr.store().load(&s.id).unwrap().unwrap();
        assert!(mgr
            .touch(&s.id, refreshed.last_seen + Duration::seconds(61))
            .unwrap()
            .is_none());

        // Absolute expiry even when recently active.
        let s2 = mgr.start(principal(), None, now).unwrap();
        let far = now + Duration::seconds(3601);
        assert!(mgr.touch(&s2.id, far).unwrap().is_none());
    }

    #[test]
    fn regenerate_rotates_id_and_keeps_data() {
        let mgr = mgr(InMemorySessionStore::shared());
        let now = OffsetDateTime::now_utc();
        let s = mgr.start(principal(), None, now).unwrap();
        mgr.put(&s.id, "locale", serde_json::json!("hi-IN"))
            .unwrap();

        let rotated = mgr.regenerate(&s.id, now).unwrap().unwrap();
        assert_ne!(rotated.id, s.id, "id must rotate");
        assert_eq!(
            rotated.data.get("locale"),
            Some(&serde_json::json!("hi-IN"))
        );
        assert!(mgr.touch(&s.id, now).unwrap().is_none(), "old id is dead");
    }

    /// Wave 4 Phase 7 (docs/19 L220): the remember-me bag flag survives
    /// regeneration, and the default policy carries the 30 day window.
    #[test]
    fn remember_flag_survives_regeneration_and_policy_defaults_to_30d() {
        let policy = SessionPolicy::default();
        assert_eq!(policy.remember_ttl, 2_592_000, "30 days");
        assert_eq!(policy.absolute_secs, 28_800, "8h default stays");
        // Older stored sessions without the field still deserialize.
        let back: SessionPolicy =
            serde_json::from_str(r#"{"idle_secs":60,"absolute_secs":3600}"#).unwrap();
        assert_eq!(back.remember_ttl, 2_592_000);

        let mgr = mgr(InMemorySessionStore::shared());
        let now = OffsetDateTime::now_utc();
        let s = mgr.start(principal(), None, now).unwrap();
        assert!(!s.remembered(), "plain login is not remembered");
        mgr.put(&s.id, "remember", serde_json::json!(true)).unwrap();

        let rotated = mgr.regenerate(&s.id, now).unwrap().unwrap();
        assert!(rotated.remembered(), "remember survives regeneration");
        assert!(
            mgr.touch(&rotated.id, now).unwrap().unwrap().remembered(),
            "and reads back from the store"
        );
    }

    #[test]
    fn csrf_token_verifies_and_rejects() {
        let mgr = mgr(InMemorySessionStore::shared());
        let now = OffsetDateTime::now_utc();
        let s = mgr.start(principal(), None, now).unwrap();
        let token = s.csrf_token(mgr.secret.as_slice());
        assert!(mgr.verify_csrf(&s, &token));
        assert!(!mgr.verify_csrf(&s, "deadbeef"));
        // Different principal -> different token even with same id/secret.
        let mut other = s.clone();
        other.principal = principal();
        assert!(!mgr.verify_csrf(&other, &token));
    }

    // --- MNC-003: the constant-time compare behind verify_csrf ---

    #[test]
    fn verify_csrf_rejects_a_single_flipped_bit_anywhere_in_the_token() {
        let mgr = mgr(InMemorySessionStore::shared());
        let now = OffsetDateTime::now_utc();
        let s = mgr.start(principal(), None, now).unwrap();
        let token = s.csrf_token(mgr.secret.as_slice());
        let bytes = token.clone().into_bytes();
        // Flip one bit at the first, middle and last position: every mutant
        // must be rejected, so no position is skipped or short-circuited.
        for pos in [0, bytes.len() / 2, bytes.len() - 1] {
            let mut mutant = bytes.clone();
            mutant[pos] ^= 0x01;
            let mutant = String::from_utf8(mutant).expect("ascii hex token");
            assert!(!mgr.verify_csrf(&s, &mutant), "flip at {pos} accepted");
        }
    }

    #[test]
    fn constant_time_eq_folds_every_position() {
        assert!(constant_time_eq(b"kelson-csrf-token", b"kelson-csrf-token"));
        assert!(constant_time_eq(b"", b""));
        // Prefix/suffix differences at both extremes.
        assert!(!constant_time_eq(b"abc", b"xyz"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
        assert!(!constant_time_eq(b"abcd", b"abc"));
        assert!(!constant_time_eq(b"", b"x"));
        // A single-bit flip anywhere in a long input.
        let base = [b'a'; 64];
        for i in 0..base.len() {
            let mut flipped = base;
            flipped[i] ^= 0x01;
            assert!(!constant_time_eq(&base, &flipped), "diff at {i} accepted");
        }
    }

    #[test]
    fn sweep_reaps_expired_sessions() {
        let mgr = mgr(InMemorySessionStore::shared());
        let now = OffsetDateTime::now_utc();
        let alive = mgr.start(principal(), None, now).unwrap();
        let stale = mgr
            .start(principal(), None, now - Duration::seconds(3600))
            .unwrap();
        assert_eq!(mgr.store().count().unwrap(), 2);
        let reaped = mgr.sweep(now).unwrap();
        assert_eq!(reaped, 1, "only the absolute-expired session is reaped");
        assert!(mgr.touch(&alive.id, now).unwrap().is_some());
        assert!(mgr.touch(&stale.id, now).unwrap().is_none());
    }

    #[test]
    fn put_on_unknown_session_errors() {
        let mgr = mgr(InMemorySessionStore::shared());
        let err = mgr
            .put(&SessionId::generate(), "k", serde_json::json!(1))
            .unwrap_err();
        assert_eq!(err.code, eghil_foundation::codes::VALIDATION);
    }

    #[test]
    fn csrf_is_tenant_bound_and_uses_hmac_domain_separation() {
        let mgr = mgr(InMemorySessionStore::shared());
        let now = OffsetDateTime::now_utc();
        let mut session = mgr.start(principal(), Some(TenantId::new()), now).unwrap();
        let token = session.csrf_token(mgr.secret.as_slice());
        assert!(mgr.verify_csrf(&session, &token));
        session.tenant = Some(TenantId::new());
        assert!(!mgr.verify_csrf(&session, &token));
    }

    #[test]
    fn save_never_recreates_a_destroyed_session() {
        let store = InMemorySessionStore::shared();
        let manager = mgr(store.clone());
        let now = OffsetDateTime::now_utc();
        let session = manager.start(principal(), None, now).unwrap();
        manager.destroy(&session.id).unwrap();
        assert!(store.save(&session).is_err());
        assert_eq!(store.count().unwrap(), 0);
    }

    #[test]
    fn rotation_is_atomic_and_old_id_stays_dead() {
        let manager = mgr(InMemorySessionStore::shared());
        let now = OffsetDateTime::now_utc();
        let session = manager.start(principal(), None, now).unwrap();
        manager.put(&session.id, "x", serde_json::json!(1)).unwrap();
        let rotated = manager.regenerate(&session.id, now).unwrap().unwrap();
        assert!(manager.touch(&session.id, now).unwrap().is_none());
        assert_eq!(
            manager.take(&rotated.id, "x", now).unwrap(),
            Some(serde_json::json!(1))
        );
    }

    #[test]
    fn idle_and_absolute_expiry_are_inclusive_at_the_deadline() {
        let now = OffsetDateTime::now_utc();
        let idle_policy = SessionPolicy {
            idle_secs: 60,
            absolute_secs: 0,
            ..SessionPolicy::default()
        };
        let idle_session = Session::new(principal(), None, now);
        assert!(!idle_session.expired(now + Duration::seconds(59), &idle_policy));
        assert!(idle_session.expired(now + Duration::seconds(60), &idle_policy));

        let absolute_policy = SessionPolicy {
            idle_secs: 0,
            absolute_secs: 3_600,
            ..SessionPolicy::default()
        };
        let absolute_session = Session::new(principal(), None, now);
        assert!(!absolute_session.expired(now + Duration::seconds(3_599), &absolute_policy));
        assert!(absolute_session.expired(now + Duration::seconds(3_600), &absolute_policy));
    }

    #[test]
    fn oversized_session_ttl_does_not_wrap_negative() {
        let policy = SessionPolicy {
            idle_secs: u64::MAX,
            absolute_secs: u64::MAX,
            ..SessionPolicy::default()
        };
        let now = OffsetDateTime::now_utc();
        let session = Session::new(principal(), None, now);
        assert!(!session.expired(now + Duration::seconds(60), &policy));
    }
}
