//! Lease- and fence-aware leader election reference implementation.
//!
//! `current_leader` is an observation, not an authorization token. Only a
//! live `LeaderLease` may renew or resign; protected writes must independently
//! enforce its fencing generation in their resource transaction.

use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeadershipRole {
    Leader,
    Follower,
}

#[derive(Clone, PartialEq, Eq)]
pub struct LeaderLease {
    pub candidate_id: String,
    pub fencing_epoch: u64,
    lease_token: String,
    expires_at: Instant,
}

impl LeaderLease {
    pub fn expires_at(&self) -> Instant {
        self.expires_at
    }
}

impl std::fmt::Debug for LeaderLease {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LeaderLease")
            .field("candidate_id", &self.candidate_id)
            .field("fencing_epoch", &self.fencing_epoch)
            .field("lease_token", &"[REDACTED]")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct LeaderObservation {
    pub candidate_id: String,
    pub fencing_epoch: u64,
    pub observed_at: Instant,
    pub expires_at: Instant,
}

impl LeaderObservation {
    /// An observation is usable only while both its observation age and the
    /// underlying lease deadline remain within the caller's freshness budget.
    pub fn is_fresh(&self, max_age: Duration) -> bool {
        let now = Instant::now();
        now.duration_since(self.observed_at) <= max_age && self.expires_at > now
    }
}

#[derive(Clone)]
struct CurrentLeader {
    candidate_id: String,
    fencing_epoch: u64,
    lease_token: String,
    expires_at: Instant,
}

#[derive(Default)]
struct LeaderState {
    current: Option<CurrentLeader>,
    last_epoch: u64,
}

/// Election port. `None` campaign result means another live candidate owns
/// leadership. All release/renew operations require the exact lease handle.
pub trait LeaderElection: Send + Sync {
    fn campaign(
        &self,
        candidate_id: &str,
        lease_duration: Duration,
    ) -> impl std::future::Future<Output = Result<Option<LeaderLease>, String>> + Send;
    fn renew(
        &self,
        lease: &LeaderLease,
        lease_duration: Duration,
    ) -> impl std::future::Future<Output = Result<bool, String>> + Send;
    fn resign(
        &self,
        lease: &LeaderLease,
    ) -> impl std::future::Future<Output = Result<bool, String>> + Send;
    fn current_leader(
        &self,
    ) -> impl std::future::Future<Output = Result<Option<LeaderObservation>, String>> + Send;
}

/// In-memory election for tests and single-process development only. It is
/// intentionally not advertised as a cluster-safe leader authority.
#[derive(Clone, Default)]
pub struct InMemoryLeaderElection {
    state: Arc<Mutex<LeaderState>>,
}

impl InMemoryLeaderElection {
    pub fn new() -> Self {
        Self::default()
    }
}

impl LeaderElection for InMemoryLeaderElection {
    async fn campaign(
        &self,
        candidate_id: &str,
        lease_duration: Duration,
    ) -> Result<Option<LeaderLease>, String> {
        super::fencing::validate_component("leader candidate identity", candidate_id, 256)?;
        if lease_duration.is_zero() {
            return Err("leader lease duration must be positive".to_string());
        }
        let now = Instant::now();
        let expires_at = now
            .checked_add(lease_duration)
            .ok_or_else(|| "leader lease duration exceeds monotonic clock range".to_string())?;
        let mut state = self.state.lock().await;
        if state
            .current
            .as_ref()
            .is_some_and(|current| current.expires_at > now)
        {
            // A candidate cannot renew itself by campaigning again; renewal
            // must present the exact current lease handle.
            return Ok(None);
        }
        let epoch = state
            .last_epoch
            .checked_add(1)
            .ok_or_else(|| "leader fencing epoch exhausted".to_string())?;
        let token = uuid::Uuid::new_v4().to_string();
        state.last_epoch = epoch;
        state.current = Some(CurrentLeader {
            candidate_id: candidate_id.to_string(),
            fencing_epoch: epoch,
            lease_token: token.clone(),
            expires_at,
        });
        Ok(Some(LeaderLease {
            candidate_id: candidate_id.to_string(),
            fencing_epoch: epoch,
            lease_token: token,
            expires_at,
        }))
    }

    async fn renew(&self, lease: &LeaderLease, lease_duration: Duration) -> Result<bool, String> {
        if lease_duration.is_zero() {
            return Err("leader lease duration must be positive".to_string());
        }
        let now = Instant::now();
        let expires_at = now
            .checked_add(lease_duration)
            .ok_or_else(|| "leader lease duration exceeds monotonic clock range".to_string())?;
        let mut state = self.state.lock().await;
        match state.current.as_mut() {
            Some(current)
                if current.expires_at > now
                    && current.candidate_id == lease.candidate_id
                    && current.fencing_epoch == lease.fencing_epoch
                    && current.lease_token == lease.lease_token =>
            {
                current.expires_at = expires_at;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    async fn resign(&self, lease: &LeaderLease) -> Result<bool, String> {
        let now = Instant::now();
        let mut state = self.state.lock().await;
        let matches = state.current.as_ref().is_some_and(|current| {
            current.expires_at > now
                && current.candidate_id == lease.candidate_id
                && current.fencing_epoch == lease.fencing_epoch
                && current.lease_token == lease.lease_token
        });
        if matches {
            state.current = None;
        }
        Ok(matches)
    }

    async fn current_leader(&self) -> Result<Option<LeaderObservation>, String> {
        let now = Instant::now();
        let state = self.state.lock().await;
        Ok(state
            .current
            .as_ref()
            .filter(|current| current.expires_at > now)
            .map(|current| LeaderObservation {
                candidate_id: current.candidate_id.clone(),
                fencing_epoch: current.fencing_epoch,
                observed_at: now,
                expires_at: current.expires_at,
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn stale_resign_and_renew_cannot_mutate_successor() {
        let election = InMemoryLeaderElection::new();
        let first = election
            .campaign("node-a", Duration::from_millis(25))
            .await
            .unwrap()
            .unwrap();
        assert!(election
            .campaign("node-a", Duration::from_secs(1))
            .await
            .unwrap()
            .is_none());
        tokio::time::sleep(Duration::from_millis(45)).await;
        let second = election
            .campaign("node-b", Duration::from_secs(2))
            .await
            .unwrap()
            .unwrap();
        assert!(second.fencing_epoch > first.fencing_epoch);
        assert!(!election.resign(&first).await.unwrap());
        assert!(!election
            .renew(&first, Duration::from_secs(2))
            .await
            .unwrap());
        assert!(election.resign(&second).await.unwrap());
    }

    #[tokio::test]
    async fn observations_expire_and_renew_requires_exact_handle() {
        let election = InMemoryLeaderElection::new();
        let lease = election
            .campaign("node", Duration::from_secs(1))
            .await
            .unwrap()
            .unwrap();
        assert!(election.current_leader().await.unwrap().is_some());
        let forged = LeaderLease {
            candidate_id: lease.candidate_id.clone(),
            fencing_epoch: lease.fencing_epoch,
            lease_token: "wrong".into(),
            expires_at: lease.expires_at,
        };
        assert!(!election
            .renew(&forged, Duration::from_secs(1))
            .await
            .unwrap());
        assert!(election
            .renew(&lease, Duration::from_secs(2))
            .await
            .unwrap());
        assert!(election.current_leader().await.unwrap().is_some());
    }

    #[tokio::test]
    async fn invalid_campaign_inputs_fail_closed() {
        let election = InMemoryLeaderElection::new();
        assert!(election
            .campaign(" ", Duration::from_secs(1))
            .await
            .is_err());
        assert!(election.campaign("node", Duration::ZERO).await.is_err());
    }
}

/// Production composition point for distributed leadership. It combines the
/// Redis/other shared admission lock with the durable authority; the returned
/// `FencedLockLease` is the only evidence that this process may act as leader.
/// There is intentionally no token-free `current_leader` authorization API:
/// observing a cached candidate name is not authority to execute work.
pub struct FencedLeaderCoordinator<L, A> {
    locks: super::fencing::FencedLockCoordinator<L, A>,
    scope: super::fencing::CoordinationScope,
    cluster_id: String,
}

impl<L, A> FencedLeaderCoordinator<L, A>
where
    L: super::distributed_lock::DistributedLock,
    A: super::fencing::FencingTokenAuthority,
{
    pub fn new(
        locks: super::fencing::FencedLockCoordinator<L, A>,
        scope: super::fencing::CoordinationScope,
        cluster_id: impl Into<String>,
    ) -> Result<Self, String> {
        let cluster_id = cluster_id.into();
        if cluster_id.trim().is_empty() || cluster_id.len() > 256 {
            return Err("invalid leader-election cluster identity".to_string());
        }
        Ok(Self {
            locks,
            scope,
            cluster_id,
        })
    }

    pub async fn campaign(
        &self,
        candidate_id: &str,
        lease_duration: Duration,
    ) -> Result<Option<super::fencing::FencedLockLease>, String> {
        self.locks
            .acquire(
                self.scope.clone(),
                &format!("leader:{}", self.cluster_id),
                candidate_id,
                lease_duration,
            )
            .await
    }

    pub async fn renew(&self, lease: &super::fencing::FencedLockLease) -> Result<bool, String> {
        self.locks.renew(lease).await
    }

    pub async fn resign(&self, lease: &super::fencing::FencedLockLease) -> Result<bool, String> {
        self.locks.release(lease).await
    }
}
