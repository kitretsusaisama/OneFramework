//! Canonical fencing contracts shared by coordination adapters.
//!
//! Fencing generations are issued by an authoritative durable store. A lock
//! backend's local counter is useful for diagnostics/admission only; callers
//! protecting durable state must use an authority-issued `FencingToken` and
//! compare it in the same transaction as the protected mutation.

use std::future::Future;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CoordinationScope {
    Platform,
    Tenant(String),
}

impl CoordinationScope {
    pub fn namespace(&self) -> Result<String, String> {
        match self {
            Self::Platform => Ok("p".to_string()),
            Self::Tenant(tenant) => {
                validate_component("tenant scope", tenant, 240)?;
                // Length-prefixing makes scope composition unambiguous even
                // when identifiers themselves contain ':' separators.
                Ok(format!("t:{}:{tenant}", tenant.len()))
            }
        }
    }

    /// Derive the one authority namespace for a scope/resource lock pair.
    /// `scope` must come from the authenticated execution context, never a
    /// client-controlled request field.
    pub fn authority_namespace(&self, lock_id: &str) -> Result<String, String> {
        validate_component("coordination lock id", lock_id, 240)?;
        let namespace = format!("{}:{lock_id}", self.namespace()?);
        validate_component("fencing authority namespace", &namespace, 512)?;
        Ok(namespace)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FencingToken(u64);

impl FencingToken {
    pub fn new(epoch: u64) -> Result<Self, String> {
        if epoch == 0 {
            return Err("fencing epoch must be greater than zero".to_string());
        }
        Ok(Self(epoch))
    }

    pub const fn epoch(self) -> u64 {
        self.0
    }
}

impl std::fmt::Debug for FencingToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("FencingToken").field(&self.0).finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FenceDecision {
    Accepted {
        current: FencingToken,
    },
    RejectedStale {
        current: FencingToken,
        offered: FencingToken,
    },
}

pub trait FencingTokenAuthority: Send + Sync {
    /// Acquire the durable authority lease and allocate its next generation.
    /// `None` means another unexpired lease owns this scope/lock pair.
    fn allocate(
        &self,
        scope: &CoordinationScope,
        lock_id: &str,
        ttl: std::time::Duration,
    ) -> impl Future<Output = Result<Option<FencingToken>, String>> + Send;

    /// Extend only the exact currently-live fencing generation.
    fn renew(
        &self,
        scope: &CoordinationScope,
        lock_id: &str,
        token: FencingToken,
        ttl: std::time::Duration,
    ) -> impl Future<Output = Result<bool, String>> + Send;

    /// Revoke only the exact generation; stale owners cannot revoke successors.
    fn release(
        &self,
        scope: &CoordinationScope,
        lock_id: &str,
        token: FencingToken,
    ) -> impl Future<Output = Result<bool, String>> + Send;
}

pub fn validate_component(name: &str, value: &str, max_bytes: usize) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err(format!("{name} must not be empty"));
    }
    if value.len() > max_bytes {
        return Err(format!("{name} exceeds {max_bytes} bytes"));
    }
    if value.bytes().any(|b| b == 0 || b.is_ascii_control()) {
        return Err(format!("{name} contains control characters"));
    }
    Ok(())
}

/// Wraps a backend lease with a generation allocated by a durable authority.
/// The Redis lease's own counter is intentionally not used as the resource
/// fencing token because async replica promotion can roll it back.
pub struct FencedLockLease {
    lease: super::distributed_lock::LockLease,
    // Preserve the unscoped caller key so resource-side checks can derive
    // precisely the same authority namespace without double-prefixing it.
    lock_id: String,
    fencing_token: FencingToken,
    scope: CoordinationScope,
}

impl FencedLockLease {
    pub fn fencing_token(&self) -> FencingToken {
        self.fencing_token
    }
    pub fn scope(&self) -> &CoordinationScope {
        &self.scope
    }
    pub fn lock_id(&self) -> &str {
        &self.lock_id
    }
    pub fn backend_lock_id(&self) -> &str {
        &self.lease.lock_id
    }
    pub fn holder_id(&self) -> &str {
        &self.lease.holder_id
    }
}

impl std::fmt::Debug for FencedLockLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FencedLockLease")
            .field("lease", &self.lease)
            .field("lock_id", &self.lock_id)
            .field("fencing_token", &self.fencing_token)
            .field("scope", &self.scope)
            .finish()
    }
}

/// Composes an admission lock with a durable fence issuer. A failed fence
/// allocation triggers best-effort exact-token release; the caller still gets
/// an error and must not proceed with protected work.
pub struct FencedLockCoordinator<L, A> {
    lock: L,
    authority: A,
}

impl<L, A> FencedLockCoordinator<L, A>
where
    L: super::distributed_lock::DistributedLock,
    A: FencingTokenAuthority,
{
    pub fn new(lock: L, authority: A) -> Self {
        Self { lock, authority }
    }

    pub async fn acquire(
        &self,
        scope: CoordinationScope,
        lock_id: &str,
        holder_id: &str,
        ttl: std::time::Duration,
    ) -> Result<Option<FencedLockLease>, String> {
        validate_component("coordination lock id", lock_id, 240)?;
        validate_component("coordination holder id", holder_id, 256)?;
        let scoped_lock_id = scope.authority_namespace(lock_id)?;
        let Some(lease) = self.lock.acquire(&scoped_lock_id, holder_id, ttl).await? else {
            return Ok(None);
        };
        match self.authority.allocate(&scope, lock_id, ttl).await {
            Ok(Some(fencing_token)) => {
                // Revalidate the exact admission lease after the DB round-trip.
                // Then renew the authoritative DB lease again so its expiry is
                // measured from the end of acquisition, not before the Redis
                // round-trip. A lease that expired during setup is never given
                // to the caller.
                match self.lock.renew(&lease).await {
                    Ok(true) => match self
                        .authority
                        .renew(&scope, lock_id, fencing_token, ttl)
                        .await
                    {
                        Ok(true) => Ok(Some(FencedLockLease {
                            lease,
                            lock_id: lock_id.to_string(),
                            fencing_token,
                            scope,
                        })),
                        Ok(false) => {
                            let _ = self.lock.release(&lease).await;
                            Err("durable fencing lease expired or was superseded during acquisition; protected work denied".to_string())
                        }
                        Err(error) => {
                            // The renew may have committed before its reply was
                            // lost. Revoke by exact generation where possible;
                            // otherwise the durable TTL remains the recovery
                            // boundary. Never return the ambiguous lease.
                            let _ = self.authority.release(&scope, lock_id, fencing_token).await;
                            let _ = self.lock.release(&lease).await;
                            Err(format!("durable fencing lease revalidation outcome is unknown; protected work denied: {error}"))
                        }
                    },
                    Ok(false) => {
                        let _ = self.authority.release(&scope, lock_id, fencing_token).await;
                        let _ = self.lock.release(&lease).await;
                        Err("admission lease expired during durable fencing allocation; protected work denied".to_string())
                    }
                    Err(error) => {
                        let _ = self.authority.release(&scope, lock_id, fencing_token).await;
                        let _ = self.lock.release(&lease).await;
                        Err(format!("admission lease revalidation outcome is unknown; protected work denied: {error}"))
                    }
                }
            }
            Ok(None) => {
                let _ = self.lock.release(&lease).await;
                Ok(None)
            }
            Err(error) => {
                // Release only the exact just-acquired admission lease. If
                // its outcome is ambiguous, TTL remains the crash valve.
                let _ = self.lock.release(&lease).await;
                Err(format!(
                    "durable fencing allocation failed; protected work denied: {error}"
                ))
            }
        }
    }

    pub async fn renew(&self, lease: &FencedLockLease) -> Result<bool, String> {
        match self
            .authority
            .renew(
                &lease.scope,
                &lease.lock_id,
                lease.fencing_token,
                lease.lease.ttl,
            )
            .await
        {
            Ok(true) => {}
            Ok(false) => {
                let _ = self.lock.release(&lease.lease).await;
                return Ok(false);
            }
            Err(error) => {
                // A timed-out renew may have committed. Revoke the exact
                // generation best-effort and drop the admission lease; any
                // uncertain DB lease expires by its own authoritative TTL.
                let _ = self
                    .authority
                    .release(&lease.scope, &lease.lock_id, lease.fencing_token)
                    .await;
                let _ = self.lock.release(&lease.lease).await;
                return Err(format!("durable fencing renewal outcome is unknown; lease invalidated locally: {error}"));
            }
        }
        match self.lock.renew(&lease.lease).await {
            Ok(true) => Ok(true),
            Ok(false) => {
                let _ = self
                    .authority
                    .release(&lease.scope, &lease.lock_id, lease.fencing_token)
                    .await;
                Ok(false)
            }
            Err(error) => {
                // Fail closed: revoke DB write authority even if the admission
                // backend's renewal outcome is ambiguous.
                let _ = self
                    .authority
                    .release(&lease.scope, &lease.lock_id, lease.fencing_token)
                    .await;
                Err(error)
            }
        }
    }

    pub async fn release(&self, lease: &FencedLockLease) -> Result<bool, String> {
        // Revoke protected-resource authority before releasing the admission
        // key, so no new holder can overlap an old DB-authorized writer. Even
        // if the DB result is ambiguous, release the admission lease and let
        // the authoritative DB TTL remain the final safety boundary.
        let authority_result = self
            .authority
            .release(&lease.scope, &lease.lock_id, lease.fencing_token)
            .await;
        let admission_result = self.lock.release(&lease.lease).await;
        match (authority_result, admission_result) {
            (Ok(authority_released), Ok(admission_released)) => Ok(authority_released && admission_released),
            (Err(authority_error), Ok(_)) => Err(format!("durable fencing release failed; admission lease released and DB TTL remains authoritative: {authority_error}")),
            (Ok(_), Err(admission_error)) => Err(format!("admission lease release failed; durable fencing authority was revoked or expired: {admission_error}")),
            (Err(authority_error), Err(admission_error)) => Err(format!("fencing release failed (authority: {authority_error}; admission: {admission_error})")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct MemoryFenceLease {
        epoch: u64,
        expires_at: std::time::Instant,
    }

    #[derive(Clone, Default)]
    struct MemoryFencingAuthority(Arc<Mutex<HashMap<String, MemoryFenceLease>>>);

    impl FencingTokenAuthority for MemoryFencingAuthority {
        async fn allocate(
            &self,
            scope: &CoordinationScope,
            lock_id: &str,
            ttl: std::time::Duration,
        ) -> Result<Option<FencingToken>, String> {
            if ttl.is_zero() {
                return Err("fencing lease TTL must be positive".into());
            }
            let namespace = scope.authority_namespace(lock_id)?;
            let now = std::time::Instant::now();
            let expires_at = now
                .checked_add(ttl)
                .ok_or_else(|| "fencing TTL overflow".to_string())?;
            let mut leases = self
                .0
                .lock()
                .map_err(|_| "fence state poisoned".to_string())?;
            if leases
                .get(&namespace)
                .is_some_and(|lease| lease.expires_at > now)
            {
                return Ok(None);
            }
            let next = leases
                .get(&namespace)
                .map(|lease| lease.epoch)
                .unwrap_or(0)
                .checked_add(1)
                .ok_or_else(|| "fence epoch exhausted".to_string())?;
            leases.insert(
                namespace,
                MemoryFenceLease {
                    epoch: next,
                    expires_at,
                },
            );
            Ok(Some(FencingToken::new(next)?))
        }

        async fn renew(
            &self,
            scope: &CoordinationScope,
            lock_id: &str,
            token: FencingToken,
            ttl: std::time::Duration,
        ) -> Result<bool, String> {
            if ttl.is_zero() {
                return Err("fencing lease TTL must be positive".into());
            }
            let namespace = scope.authority_namespace(lock_id)?;
            let now = std::time::Instant::now();
            let expires_at = now
                .checked_add(ttl)
                .ok_or_else(|| "fencing TTL overflow".to_string())?;
            let mut leases = self
                .0
                .lock()
                .map_err(|_| "fence state poisoned".to_string())?;
            match leases.get_mut(&namespace) {
                Some(lease) if lease.epoch == token.epoch() && lease.expires_at > now => {
                    lease.expires_at = expires_at;
                    Ok(true)
                }
                _ => Ok(false),
            }
        }

        async fn release(
            &self,
            scope: &CoordinationScope,
            lock_id: &str,
            token: FencingToken,
        ) -> Result<bool, String> {
            let namespace = scope.authority_namespace(lock_id)?;
            let now = std::time::Instant::now();
            let mut leases = self
                .0
                .lock()
                .map_err(|_| "fence state poisoned".to_string())?;
            match leases.get_mut(&namespace) {
                Some(lease) if lease.epoch == token.epoch() && lease.expires_at > now => {
                    lease.expires_at = now;
                    Ok(true)
                }
                _ => Ok(false),
            }
        }
    }

    #[tokio::test]
    async fn in_memory_authority_is_monotonic_per_namespace() {
        let authority = MemoryFencingAuthority::default();
        let scope_one = CoordinationScope::Tenant("tenant-one".into());
        let scope_two = CoordinationScope::Tenant("tenant-two".into());
        let a = authority
            .allocate(&scope_one, "order:7", std::time::Duration::from_millis(10))
            .await
            .unwrap()
            .unwrap();
        assert!(authority
            .allocate(&scope_one, "order:7", std::time::Duration::from_secs(1))
            .await
            .unwrap()
            .is_none());
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        let b = authority
            .allocate(&scope_one, "order:7", std::time::Duration::from_secs(1))
            .await
            .unwrap()
            .unwrap();
        let other = authority
            .allocate(&scope_two, "order:7", std::time::Duration::from_secs(1))
            .await
            .unwrap()
            .unwrap();
        assert!(b > a);
        assert_eq!(other.epoch(), 1);
    }

    #[tokio::test]
    async fn exact_generation_renew_and_release_cannot_affect_successor() {
        let authority = MemoryFencingAuthority::default();
        let scope = CoordinationScope::Tenant("tenant-fence-lifecycle".into());
        let first = authority
            .allocate(&scope, "resource:1", std::time::Duration::from_secs(1))
            .await
            .unwrap()
            .unwrap();
        assert!(authority
            .renew(
                &scope,
                "resource:1",
                first,
                std::time::Duration::from_secs(2)
            )
            .await
            .unwrap());
        assert!(authority
            .release(&scope, "resource:1", first)
            .await
            .unwrap());
        assert!(!authority
            .renew(
                &scope,
                "resource:1",
                first,
                std::time::Duration::from_secs(2)
            )
            .await
            .unwrap());

        let second = authority
            .allocate(&scope, "resource:1", std::time::Duration::from_secs(2))
            .await
            .unwrap()
            .unwrap();
        assert!(second > first);
        assert!(!authority
            .release(&scope, "resource:1", first)
            .await
            .unwrap());
        assert!(authority
            .allocate(&scope, "resource:1", std::time::Duration::from_secs(2))
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn expired_generation_cannot_be_renewed_or_released() {
        let authority = MemoryFencingAuthority::default();
        let scope = CoordinationScope::Tenant("tenant-fence-expiry".into());
        let first = authority
            .allocate(&scope, "resource:2", std::time::Duration::from_millis(10))
            .await
            .unwrap()
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
        assert!(!authority
            .renew(
                &scope,
                "resource:2",
                first,
                std::time::Duration::from_secs(1)
            )
            .await
            .unwrap());
        assert!(!authority
            .release(&scope, "resource:2", first)
            .await
            .unwrap());
        let second = authority
            .allocate(&scope, "resource:2", std::time::Duration::from_secs(1))
            .await
            .unwrap()
            .unwrap();
        assert!(second > first);
    }

    #[tokio::test]
    async fn composed_lock_uses_authority_fence_not_redis_local_generation() {
        let locks = super::super::distributed_lock::InMemoryDistributedLock::new();
        let authority = MemoryFencingAuthority::default();
        let coordinator = FencedLockCoordinator::new(locks, authority);
        let scope = CoordinationScope::Tenant("tenant:a:b".into());
        let first = coordinator
            .acquire(
                scope.clone(),
                "invoice:7",
                "worker-a",
                std::time::Duration::from_secs(1),
            )
            .await
            .unwrap()
            .unwrap();
        let first_epoch = first.fencing_token().epoch();
        assert_eq!(first.scope(), &scope);
        assert_eq!(first.lock_id(), "invoice:7");
        assert!(first.backend_lock_id().starts_with("t:"));
        assert!(coordinator.release(&first).await.unwrap());
        let second = coordinator
            .acquire(
                scope,
                "invoice:7",
                "worker-b",
                std::time::Duration::from_secs(1),
            )
            .await
            .unwrap()
            .unwrap();
        assert!(second.fencing_token().epoch() > first_epoch);
    }

    #[test]
    fn scope_and_token_validation_fail_closed() {
        assert!(CoordinationScope::Tenant(" ".into()).namespace().is_err());
        assert_ne!(
            CoordinationScope::Tenant("a:b".into()).namespace().unwrap(),
            "t:1:a:b"
        );
        assert!(CoordinationScope::Tenant("tenant".into())
            .authority_namespace(&"x".repeat(241))
            .is_err());
        assert!(FencingToken::new(0).is_err());
        assert!(validate_component("resource", "contains\nnewline", 512).is_err());
    }
}
