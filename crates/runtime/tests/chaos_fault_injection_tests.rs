//! Chaos Engineering, Fault Injection & Partition Tolerance Suite (FAULT-001, FAULT-002, DATA-005).

use kernel::error::{code, AppError, ErrorCategory};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

/// Simulated connection pool for FAULT-001 starvation testing.
struct StarvationTestPool {
    semaphore: Arc<Semaphore>,
}

impl StarvationTestPool {
    fn new(max_connections: usize) -> Self {
        Self {
            semaphore: Arc::new(Semaphore::new(max_connections)),
        }
    }

    async fn acquire_with_timeout(
        &self,
        timeout: Duration,
    ) -> Result<tokio::sync::OwnedSemaphorePermit, AppError> {
        let sem = Arc::clone(&self.semaphore);
        match tokio::time::timeout(timeout, sem.acquire_owned()).await {
            Ok(Ok(permit)) => Ok(permit),
            Ok(Err(_)) => Err(AppError::internal("Connection pool closed")),
            Err(_) => Err(AppError::new(
                code::DEADLINE_EXCEEDED,
                "Connection pool acquisition timed out under starvation",
                ErrorCategory::ResourceExhausted,
            )),
        }
    }
}

#[tokio::test]
async fn test_chaos_connection_pool_starvation_fault_001() {
    // 1. Create a tight pool of 2 connections
    let pool = Arc::new(StarvationTestPool::new(2));

    // 2. Saturate the pool with 2 long-running tasks
    let p1 = Arc::clone(&pool);
    let permit1 = p1
        .acquire_with_timeout(Duration::from_millis(50))
        .await
        .unwrap();

    let p2 = Arc::clone(&pool);
    let permit2 = p2
        .acquire_with_timeout(Duration::from_millis(50))
        .await
        .unwrap();

    // 3. 3rd task attempts to acquire under saturation with short timeout -> fails deterministically
    let p3 = Arc::clone(&pool);
    let timeout_err = p3
        .acquire_with_timeout(Duration::from_millis(20))
        .await
        .expect_err("3rd connection must time out under 100% pool saturation");

    assert_eq!(timeout_err.code, code::DEADLINE_EXCEEDED);

    // 4. Release permit 1 in the background after 30ms
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        drop(permit1);
    });

    // 5. 4th task waiting with 100ms timeout successfully acquires as soon as permit 1 is returned
    let p4 = Arc::clone(&pool);
    let permit4 = p4
        .acquire_with_timeout(Duration::from_millis(150))
        .await
        .expect("Should gracefully acquire once connection is returned");

    drop(permit2);
    drop(permit4);
}

#[tokio::test]
async fn test_chaos_partition_fencing_token_split_brain_fault_002() {
    // FAULT-002: Fencing token validation prevents split-brain writes during partition/lease expiry
    struct FencedStorage {
        current_generation: AtomicU32,
        value: tokio::sync::RwLock<String>,
    }

    impl FencedStorage {
        fn new(initial_gen: u32, initial_val: &str) -> Self {
            Self {
                current_generation: AtomicU32::new(initial_gen),
                value: tokio::sync::RwLock::new(initial_val.to_string()),
            }
        }

        async fn write(&self, fencing_token: u32, new_val: &str) -> Result<(), AppError> {
            let active_gen = self.current_generation.load(Ordering::SeqCst);
            if fencing_token < active_gen {
                return Err(AppError::new(
                    "STALE_FENCING_TOKEN",
                    format!("Write rejected: fencing token {fencing_token} is older than active generation {active_gen}"),
                    ErrorCategory::Conflict,
                ));
            }

            let mut lock = self.value.write().await;
            *lock = new_val.to_string();
            Ok(())
        }

        fn bump_generation(&self) -> u32 {
            self.current_generation.fetch_add(1, Ordering::SeqCst) + 1
        }
    }

    let storage = Arc::new(FencedStorage::new(10, "init"));

    // Node A holds lease with token 10
    let node_a_token = 10;
    storage
        .write(node_a_token, "write_from_node_a")
        .await
        .unwrap();

    // Partition happens: Node A stalls, coordinator assumes Node A dead and elects Node B with generation 11
    let node_b_token = storage.bump_generation();
    assert_eq!(node_b_token, 11);

    storage
        .write(node_b_token, "write_from_node_b")
        .await
        .unwrap();

    // Node A wakes up from partition lag and attempts to write with stale token 10 -> rejected!
    let err = storage
        .write(node_a_token, "stale_write_from_node_a")
        .await
        .expect_err("Stale fencing token write must be rejected to prevent split-brain");

    assert_eq!(err.code, "STALE_FENCING_TOKEN");

    // Value remains uncontaminated from Node B
    assert_eq!(*storage.value.read().await, "write_from_node_b");
}

#[tokio::test]
async fn test_chaos_sql_deadlock_automatic_retry_data_005() {
    // DATA-005: Automatic retry with exponential backoff for transient deadlock conflicts
    let attempts = Arc::new(AtomicUsize::new(0));

    let run_transaction_with_retry = |max_retries: usize| {
        let attempts = Arc::clone(&attempts);
        async move {
            let mut current_attempt = 0;
            loop {
                current_attempt += 1;
                attempts.fetch_add(1, Ordering::SeqCst);

                // Simulate deadlock on attempts 1 and 2, success on attempt 3
                if current_attempt < 3 {
                    if current_attempt > max_retries {
                        return Err(AppError::new(
                            "DEADLOCK_DETECTED",
                            "Deadlock detected in transaction",
                            ErrorCategory::Conflict,
                        ));
                    }
                    // Exponential backoff simulation
                    tokio::time::sleep(Duration::from_millis(5 * (1 << current_attempt))).await;
                    continue;
                }

                return Ok("TRANSACTION_COMMITTED");
            }
        }
    };

    let result = run_transaction_with_retry(3)
        .await
        .expect("Transaction should succeed on 3rd attempt after transient deadlocks");

    assert_eq!(result, "TRANSACTION_COMMITTED");
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
}
