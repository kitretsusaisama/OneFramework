//! Cancellation-safe process-local SingleFlight.
//!
//! This is request coalescing within one process, not a distributed lock.
//! The registry uses a synchronous mutex only for short map mutations; no
//! lock is held across await. A dropped or panicked leader publishes a
//! cancellation outcome and removes its registry entry so followers can
//! compete to become the next leader rather than wait forever.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CompositeCacheKey {
    pub epoch: u64,
    pub tenant_id: String,
    pub scope_id: String,
    pub user_key: String,
}

impl CompositeCacheKey {
    pub fn new(
        epoch: u64,
        tenant_id: impl Into<String>,
        scope_id: impl Into<String>,
        user_key: impl Into<String>,
    ) -> Self {
        Self {
            epoch,
            tenant_id: tenant_id.into(),
            scope_id: scope_id.into(),
            user_key: user_key.into(),
        }
    }

    pub fn to_storage_key(&self) -> String {
        // Length-prefix every UTF-8 component; raw delimiter concatenation
        // lets tenant/scope/user keys containing ':' collide.
        format!(
            "kdef:e{}:t{}:{}:s{}:{}:u{}:{}",
            self.epoch,
            self.tenant_id.len(),
            self.tenant_id,
            self.scope_id.len(),
            self.scope_id,
            self.user_key.len(),
            self.user_key,
        )
    }
}

#[derive(Debug, Clone)]
enum FlightResult<V> {
    Completed(Result<V, String>),
    Cancelled,
}

struct FlightEntry<V> {
    sender: watch::Sender<Option<FlightResult<V>>>,
}

/// Shared process-local registry. Results are cloned to followers, matching
/// the previous API contract, but cancellation no longer strands map entries.
#[derive(Clone)]
pub struct SingleFlight<V: Clone + Send + Sync + 'static> {
    in_flight: Arc<Mutex<HashMap<String, FlightEntry<V>>>>,
}

impl<V: Clone + Send + Sync + 'static> Default for SingleFlight<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V: Clone + Send + Sync + 'static> SingleFlight<V> {
    pub fn new() -> Self {
        Self {
            in_flight: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn execute<F, Fut>(&self, key: &str, loader: F) -> Result<V, String>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<V, String>>,
    {
        self.execute_inner(key, None, loader).await
    }

    /// Execute with a bounded wait for an existing leader. The elected
    /// leader's loader is not timed out by this setting; only followers stop
    /// waiting and receive an explicit timeout error. A follower timeout does
    /// not promote itself while the original leader may still be running.
    pub async fn execute_with_follower_timeout<F, Fut>(
        &self,
        key: &str,
        follower_wait_timeout: std::time::Duration,
        loader: F,
    ) -> Result<V, String>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<V, String>>,
    {
        if follower_wait_timeout.is_zero() {
            return Err("singleflight follower wait timeout must be positive".into());
        }
        self.execute_inner(key, Some(follower_wait_timeout), loader)
            .await
    }

    async fn execute_inner<F, Fut>(
        &self,
        key: &str,
        follower_wait_timeout: Option<std::time::Duration>,
        loader: F,
    ) -> Result<V, String>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<V, String>>,
    {
        if key.trim().is_empty() || key.len() > 1024 {
            return Err("singleflight key must be non-empty and at most 1024 bytes".to_string());
        }
        let mut loader = Some(loader);
        loop {
            let (mut receiver, leader, sender) = {
                let mut map = self
                    .in_flight
                    .lock()
                    .map_err(|_| "singleflight registry poisoned".to_string())?;
                if let Some(existing) = map.get(key) {
                    (existing.sender.subscribe(), false, None)
                } else {
                    let (tx, rx) = watch::channel(None);
                    map.insert(key.to_string(), FlightEntry { sender: tx.clone() });
                    (rx, true, Some(tx))
                }
            };

            if leader {
                let tx = sender.expect("leader always owns a sender");
                let mut guard =
                    LeaderGuard::new(self.in_flight.clone(), key.to_string(), tx.clone());
                let run = loader
                    .take()
                    .expect("FnOnce loader is consumed only by elected leader");
                let result = run().await;
                tx.send_replace(Some(FlightResult::Completed(result.clone())));
                guard.complete();
                return result;
            }

            let wait_for_result = async {
                loop {
                    if let Some(result) = receiver.borrow().clone() {
                        match result {
                            FlightResult::Completed(result) => return Some(result),
                            FlightResult::Cancelled => return None,
                        }
                    }
                    if receiver.changed().await.is_err() {
                        // Defensive: if a future implementation closes without a
                        // value, treat it as cancellation and re-elect locally.
                        return None;
                    }
                }
            };
            let outcome = match follower_wait_timeout {
                Some(timeout) => tokio::time::timeout(timeout, wait_for_result)
                    .await
                    .map_err(|_| "singleflight follower wait timed out".to_string())?,
                None => wait_for_result.await,
            };
            if let Some(result) = outcome {
                return result;
            }
            // The previous leader was cancelled/panicked. Retry acquisition;
            // one follower wins and invokes its still-unused loader closure.
        }
    }
}

struct LeaderGuard<V: Clone + Send + Sync + 'static> {
    registry: Arc<Mutex<HashMap<String, FlightEntry<V>>>>,
    key: String,
    sender: watch::Sender<Option<FlightResult<V>>>,
    completed: bool,
}

impl<V: Clone + Send + Sync + 'static> LeaderGuard<V> {
    fn new(
        registry: Arc<Mutex<HashMap<String, FlightEntry<V>>>>,
        key: String,
        sender: watch::Sender<Option<FlightResult<V>>>,
    ) -> Self {
        Self {
            registry,
            key,
            sender,
            completed: false,
        }
    }

    fn complete(&mut self) {
        self.completed = true;
        if let Ok(mut map) = self.registry.lock() {
            if map
                .get(&self.key)
                .is_some_and(|entry| entry.sender.same_channel(&self.sender))
            {
                map.remove(&self.key);
            }
        }
    }
}

impl<V: Clone + Send + Sync + 'static> Drop for LeaderGuard<V> {
    fn drop(&mut self) {
        if self.completed {
            return;
        }
        self.sender.send_replace(Some(FlightResult::Cancelled));
        if let Ok(mut map) = self.registry.lock() {
            if map
                .get(&self.key)
                .is_some_and(|entry| entry.sender.same_channel(&self.sender))
            {
                map.remove(&self.key);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[test]
    fn composite_cache_key_components_are_unambiguous() {
        let left = CompositeCacheKey::new(1, "a:b", "c", "d").to_storage_key();
        let right = CompositeCacheKey::new(1, "a", "b:c", "d").to_storage_key();
        assert_ne!(left, right);
    }

    #[tokio::test]
    async fn concurrent_followers_share_one_successful_loader() {
        let flight = SingleFlight::<usize>::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let mut tasks = Vec::new();
        for _ in 0..12 {
            let f = flight.clone();
            let c = calls.clone();
            tasks.push(tokio::spawn(async move {
                f.execute("tenant-a:report", || async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(25)).await;
                    Ok(42)
                })
                .await
            }));
        }
        for task in tasks {
            assert_eq!(task.await.unwrap().unwrap(), 42);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn cancelled_leader_releases_followers_to_retry() {
        let flight = SingleFlight::<usize>::new();
        let f = flight.clone();
        let leader = tokio::spawn(async move {
            f.execute("cancelled", || async {
                tokio::time::sleep(Duration::from_secs(30)).await;
                Ok(1)
            })
            .await
        });
        tokio::task::yield_now().await;
        let f = flight.clone();
        let follower =
            tokio::spawn(async move { f.execute("cancelled", || async { Ok(7) }).await });
        tokio::time::sleep(Duration::from_millis(10)).await;
        leader.abort();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(1), follower)
                .await
                .unwrap()
                .unwrap()
                .unwrap(),
            7
        );
        assert!(flight.in_flight.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn follower_wait_timeout_does_not_cancel_or_duplicate_leader() {
        let flight = SingleFlight::<usize>::new();
        let leader_flight = flight.clone();
        let leader = tokio::spawn(async move {
            leader_flight
                .execute("bounded", || async {
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    Ok(9)
                })
                .await
        });
        tokio::task::yield_now().await;
        let follower = flight
            .execute_with_follower_timeout("bounded", Duration::from_millis(5), || async { Ok(10) })
            .await;
        assert_eq!(
            follower.unwrap_err(),
            "singleflight follower wait timed out"
        );
        assert_eq!(leader.await.unwrap().unwrap(), 9);
    }

    #[tokio::test]
    async fn loader_error_is_shared_and_key_is_validated() {
        let flight = SingleFlight::<usize>::new();
        assert!(flight.execute(" ", || async { Ok(1) }).await.is_err());
        assert_eq!(
            flight
                .execute("bad", || async { Err("load failed".into()) })
                .await
                .unwrap_err(),
            "load failed"
        );
    }
}
