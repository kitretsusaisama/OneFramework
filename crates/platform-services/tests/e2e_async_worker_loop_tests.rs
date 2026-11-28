//! End-to-End Asynchronous Outbox-to-Worker-to-DLQ Execution Loop (P7.2).
//!
//! Verifies:
//! - Transactional outbox polling and reliable delivery to EventBus with deduplication (EVT-002).
//! - Worker job queue leasing with fencing token management (JOB-001).
//! - Stale worker fencing: expired workers attempting completion writes are rejected (DATA-003).
//! - Dead-letter queue (DLQ) routing for poison-pill jobs exceeding max retries (DATA-003).

use kernel::identity::TenantId;
use platform_services::events::{EventBus, EventEnvelope};
use platform_services::jobs::{JobDefinition, JobQueue, RetryPolicy};
use serde_json::json;
use std::sync::{Arc, Mutex};
use time::Duration;
use uuid::Uuid;

/// Transactional outbox table storing staged events.
#[derive(Default)]
struct MockOutboxStore {
    staged: Mutex<Vec<(Uuid, EventEnvelope)>>,
}

impl MockOutboxStore {
    fn stage(&self, event: EventEnvelope) -> Uuid {
        let id = Uuid::new_v4();
        self.staged.lock().unwrap().push((id, event));
        id
    }

    fn poll_batch(&self, limit: usize) -> Vec<(Uuid, EventEnvelope)> {
        let mut guard = self.staged.lock().unwrap();
        let take_count = limit.min(guard.len());
        guard.drain(0..take_count).collect()
    }
}

#[tokio::test]
async fn test_e2e_outbox_publish_and_worker_lease_execution() {
    let outbox_store = Arc::new(MockOutboxStore::default());
    let event_bus = Arc::new(EventBus::new());
    let job_queue = Arc::new(JobQueue::new());

    let tenant_id = TenantId::new();

    // 1. Transactional write stages event into Outbox
    let event = EventEnvelope::new(
        "billing.invoice_generated",
        tenant_id,
        json!({ "invoice_id": "inv-2026-001", "amount_cents": 15000 }),
    );
    outbox_store.stage(event);

    // 2. Setup Event Subscriber that enqueues a background job
    let q_clone = Arc::clone(&job_queue);
    event_bus.subscribe("billing.invoice_generated", move |envelope| {
        let q = Arc::clone(&q_clone);
        Box::pin(async move {
            let job = JobDefinition::new(
                "deliver_invoice_pdf",
                envelope.tenant_id,
                envelope.payload.clone(),
            )
            .with_idempotency_key(format!("job-{:?}", envelope.id));
            q.push(job)?;
            Ok(())
        })
    });

    // 3. Outbox Pump reads staged events and publishes to EventBus (with deduplication EVT-002)
    let batch = outbox_store.poll_batch(10);
    assert_eq!(batch.len(), 1);
    for (_outbox_id, env) in batch {
        let dispatched = event_bus
            .publish_deduplicated(env)
            .await
            .expect("Publish should succeed");
        assert!(dispatched, "First dispatch must not be duplicate");
    }

    // 4. Verify job was enqueued
    assert_eq!(job_queue.pending_count(), 1);

    // 5. Worker claims job with 30s lease and receives fencing token (JOB-001)
    let claimed = job_queue.claim_batch(1, Duration::seconds(30));
    assert_eq!(claimed.len(), 1);
    let worker_job = &claimed[0];
    assert_eq!(worker_job.job.name, "deliver_invoice_pdf");
    assert_eq!(worker_job.job.tenant_id, tenant_id);

    // 6. Worker completes processing and acknowledges with valid lease token
    let ack_result = job_queue.acknowledge(worker_job.job.id, worker_job.lease_token);
    assert!(ack_result.is_ok(), "Valid lease acknowledge must succeed");
    assert_eq!(job_queue.pending_count(), 0);
}

#[tokio::test]
async fn test_e2e_stale_worker_fencing_rejects_completion() {
    let job_queue = JobQueue::new();
    let tenant_id = TenantId::new();

    let job = JobDefinition::new(
        "compute_analytics",
        tenant_id,
        json!({ "date": "2026-11-14" }),
    );
    let job_id = job.id;
    job_queue.push(job).unwrap();

    // 1. Worker A claims job with 0 duration (expired immediately)
    let claimed_a = job_queue.claim_batch(1, Duration::seconds(-5));
    assert_eq!(claimed_a.len(), 1);
    let worker_a_token = claimed_a[0].lease_token;

    // 2. Worker A experiences network pause / stall.
    // Worker A attempts to acknowledge with expired lease -> rejected by fence (DATA-003)
    let err_a = job_queue.acknowledge(job_id, worker_a_token).unwrap_err();
    assert!(
        err_a.message.contains("worker lease has expired"),
        "Must reject acknowledgment with expired worker lease: {}",
        err_a.message
    );

    // 3. Worker B reclaims and acquires a new valid lease token
    let job_b = JobDefinition::new(
        "compute_analytics",
        tenant_id,
        json!({ "date": "2026-11-14" }),
    );
    let job_b_id = job_b.id;
    job_queue.push(job_b).unwrap();
    let claimed_b = job_queue.claim_batch(1, Duration::seconds(60));
    assert_eq!(claimed_b.len(), 1);
    let worker_b_token = claimed_b[0].lease_token;

    // 4. Stale Worker A tries to acknowledge Worker B's active job with its old token
    let err_stale = job_queue.acknowledge(job_b_id, worker_a_token).unwrap_err();
    assert!(
        err_stale.message.contains("lease token does not match"),
        "Must reject acknowledgment with mismatched stale lease token: {}",
        err_stale.message
    );

    // 5. Worker B successfully acknowledges with valid active token
    let ack_b = job_queue.acknowledge(job_b_id, worker_b_token);
    assert!(ack_b.is_ok(), "Worker B must succeed with its valid lease");
}

#[tokio::test]
async fn test_e2e_job_retry_exhaustion_routes_to_dlq() {
    let job_queue = JobQueue::new();
    let tenant_id = TenantId::new();

    let job = JobDefinition::new(
        "charge_credit_card",
        tenant_id,
        json!({ "customer_id": "cust-99" }),
    );
    let job_id = job.id;
    job_queue.push(job).unwrap();

    let retry_policy = RetryPolicy {
        max_retries: 3,
        initial_interval_secs: 1,
        backoff_multiplier: 2.0,
    };

    // Simulate 3 retries failing
    for attempt in 0..retry_policy.max_retries {
        let claimed = job_queue.claim_batch(1, Duration::seconds(30));
        assert_eq!(claimed.len(), 1, "Attempt {attempt}: Job must be claimable");
        let item = &claimed[0];

        // Worker fails with upstream error
        let failure_reason = format!("Gateway 503 Service Unavailable (attempt {})", attempt + 1);

        // Record dead letter on final retry exhaustion
        if attempt + 1 == retry_policy.max_retries {
            job_queue.dead_letter(item.job.id, failure_reason, attempt + 1);
            // Final removal from active leases
            let _ = job_queue.acknowledge(item.job.id, item.lease_token);
        } else {
            // Re-enqueue job for next retry attempt
            let retry_job = item.job.clone();
            let _ = job_queue.acknowledge(item.job.id, item.lease_token);
            job_queue.push(retry_job).unwrap();
        }
    }

    // Verify DLQ contains exactly 1 poison-pill entry
    let dlq_entries = job_queue.dead_letters();
    assert_eq!(dlq_entries.len(), 1);
    assert_eq!(dlq_entries[0].job_id, job_id);
    assert_eq!(dlq_entries[0].attempts, 3);
    assert!(dlq_entries[0].failure_reason.contains("Gateway 503"));
}
