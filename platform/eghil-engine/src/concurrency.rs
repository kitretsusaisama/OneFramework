//! Concurrency guards (S1 extraction): engine module + port.
//!
//! - Optimistic → CAS/version checks live in the data layer (nothing to acquire).
//! - Pessimistic → row locks (`FOR UPDATE`) live in the data layer.
//! - Serialized → centralized sequencing: the engine acquires an exclusive lease
//!   on an expanded key before the unit runs and holds it until completion.
//!
//! **MNC-033**: the port is ASYNC and the kernel reference is built on a
//! per-key tokio semaphore ✓ — a contended `Serialized` operation QUEUES
//! cooperatively ✓, it never parks a runtime worker on a condvar ✓ (the
//! old std `Condvar` wait blocked one tokio worker per waiter ✓, so enough
//! contended ops stalled the whole runtime ✓ ✓). The semaphore is FIFO-fair ✓:
//! an earlier acquirer is never outranked by a later one ✓.
//!
//! Production durability still comes from `kelson-transaction` locks
//! (postgres advisory locks) wired by the data layer ✓ — the engine accepts
//! any [`ConcurrencyPort`] via [`Engine::with_concurrency`](crate::Engine).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

pub use eghil_foundation::futures::BoxFuture;
use eghil_foundation::{AppError, OperationId, TenantId};

/// Exclusive, RAII lease over one serialization key. Releasing (drop) wakes
/// the next queued waiter ✓ — permit drop is the release ✓, no wake-up call
/// is needed and none can be missed ✓.
pub struct ConcurrencyLease {
    _permit: tokio::sync::OwnedSemaphorePermit,
}

/// Port for centralized sequencing (Serialized strategy). `acquire` RESOLVES
/// only once the key is exclusively held ✓ — the caller awaits, the runtime
/// keeps serving everything else ✓ (MNC-033).
pub trait ConcurrencyPort: Send + Sync {
    fn acquire(&self, key: &str) -> BoxFuture<'_, Result<ConcurrencyLease, AppError>>;
}

/// Kernel reference implementation: per-key single-permit semaphores ✓
/// (in-memory ✓ — dev/test and single-node; production Serialized ops
/// should use durable locks). Waiters queue cooperatively ✓: holding the
/// lease never blocks a runtime worker ✓.
#[derive(Default)]
pub struct InMemoryConcurrency {
    slots: Mutex<HashMap<String, Arc<tokio::sync::Semaphore>>>,
}

impl InMemoryConcurrency {
    pub fn new() -> Self {
        Self::default()
    }

    fn gate(&self, key: &str) -> Arc<tokio::sync::Semaphore> {
        self.slots
            .lock()
            .unwrap()
            .entry(key.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Semaphore::new(1)))
            .clone()
    }
}

impl ConcurrencyPort for InMemoryConcurrency {
    fn acquire(&self, key: &str) -> BoxFuture<'_, Result<ConcurrencyLease, AppError>> {
        let gate = self.gate(key);
        let name = key.to_string();
        Box::pin(async move {
            let permit = gate.acquire_owned().await.map_err(|_| {
                AppError::internal(format!("concurrency gate for {name} was closed"))
            })?;
            Ok(ConcurrencyLease { _permit: permit })
        })
    }
}

/// Expand a plan key template: `{tenant}` and `{operation}` placeholders.
pub fn expand_key(template: &str, tenant: Option<TenantId>, operation: &OperationId) -> String {
    template
        .replace(
            "{tenant}",
            &tenant
                .map(|t| t.to_string())
                .unwrap_or_else(|| "platform".into()),
        )
        .replace("{operation}", &operation.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **MNC-033** — serialization holds ✓ AND the waiting caller never
    /// blocks the runtime: this test runs on a CURRENT-THREAD runtime ✓,
    /// where the old condvar port would have DEADLOCKED the single worker ✓
    /// (the waiter parks the thread, the lease can never be dropped). Here
    /// the ticker keeps ticking while the key is contended ✓ and the second
    /// acquirer proceeds exactly on release ✓.
    #[tokio::test(flavor = "current_thread")]
    async fn mnc_033_leases_serialize_without_stalling_the_runtime() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        let port = Arc::new(InMemoryConcurrency::new());
        let first = port.acquire("close:fin.close").await.unwrap();

        let granted = Arc::new(AtomicBool::new(false));
        let granted_w = granted.clone();
        let port2 = port.clone();
        let waiter = tokio::spawn(async move {
            let _lease = port2.acquire("close:fin.close").await.unwrap();
            granted_w.store(true, Ordering::SeqCst);
        });

        let ticks = Arc::new(AtomicUsize::new(0));
        let ticks_w = ticks.clone();
        tokio::spawn(async move {
            for _ in 0..4 {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                ticks_w.fetch_add(1, Ordering::SeqCst);
            }
        });

        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        assert!(!granted.load(Ordering::SeqCst), "second acquirer must wait");
        assert!(
            ticks.load(Ordering::SeqCst) >= 2,
            "the runtime keeps serving other tasks while the gate queues (MNC-033)"
        );

        drop(first);
        waiter.await.unwrap();
        assert!(
            granted.load(Ordering::SeqCst),
            "second acquirer proceeds after release"
        );
    }

    /// Different keys never contend ✓ — the gate is per expanded key ✓.
    /// While the first lease is still held ✓, acquiring a second key
    /// resolves immediately ✓ (a same-key second acquire would queue ✓ and
    /// hang this test ✓ — proof by liveness ✓).
    #[tokio::test(flavor = "current_thread")]
    async fn distinct_keys_do_not_contend() {
        let port = InMemoryConcurrency::new();
        let a = port.acquire("close:fin.close|t1").await.unwrap();
        let b = port.acquire("close:fin.close|t2").await.unwrap();
        drop(a);
        drop(b);
    }

    #[tokio::test(flavor = "current_thread")]
    async fn key_template_expansion() {
        let tenant = TenantId::new();
        let op = OperationId::from_static("finance.close");
        assert_eq!(
            expand_key("close:{operation}|{tenant}", Some(tenant), &op),
            format!("close:finance.close|{tenant}")
        );
        assert_eq!(expand_key("{operation}", None, &op), "finance.close");
    }
}
