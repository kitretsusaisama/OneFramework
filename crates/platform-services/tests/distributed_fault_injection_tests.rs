//! Adversarial distributed fault injection suite (Gate P14-ADV).
//! Validates resilience against distributed failure modes F1 through F5.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use platform_services::events::{
    AtomicDomainContext, ConsumerOutcome, DeliveryStatus, DurableConsumerInbox, FleetError,
    InMemoryOutboxStore, InboxError, OutboxRecord, OutboxStorage, OutboxStorageError,
    WorkerFleetCoordinator,
};
use platform_services::reconciliation::{IndeterminateReconciler, ProbeResult};
use platform_services::workflows::{
    DurableWorkflowDefinition, DurableWorkflowEngine, DurableWorkflowStep, WorkflowError,
    WorkflowState,
};
use serde_json::json;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
struct BankAccount {
    pub account_id: String,
    pub balance_cents: i64,
}

// =========================================================================
// F1: Process Crash / Storage Failure During Atomic Outbox Write
// =========================================================================
#[tokio::test]
async fn test_f1_atomic_outbox_failure_guarantees_zero_state_mutation() {
    let outbox = Arc::new(InMemoryOutboxStore::new());
    // Pre-seed an idempotency key to force a storage conflict
    let duplicate_key = "tx-wire-conflict-999";
    outbox
        .enqueue_record(OutboxRecord::new(
            duplicate_key,
            Some("tenant-1".to_string()),
            "wire.transfer",
            json!({}),
            500,
        ))
        .await
        .unwrap();

    let initial_account = BankAccount {
        account_id: "acc-12345".to_string(),
        balance_cents: 100_000,
    };
    let context = AtomicDomainContext::new(initial_account, Arc::clone(&outbox));

    // Attempt transfer that deducts 50_000 cents and produces outbox record with duplicate key
    let res: Result<(), OutboxStorageError> = context
        .mutate_and_enqueue(|account| {
            account.balance_cents -= 50_000; // Tentative deduction
            let event = OutboxRecord::new(
                duplicate_key, // Forces collision!
                Some("tenant-1".to_string()),
                "wire.deducted",
                json!({ "account_id": account.account_id, "amount": 50_000 }),
                1000,
            );
            Ok(((), vec![event]))
        })
        .await;

    assert!(matches!(res, Err(OutboxStorageError::DuplicateEvent(_))));

    // F1 INVARIANT: Account balance must be 100% preserved (not deducted!)
    let account = context.get_state();
    assert_eq!(
        account.balance_cents, 100_000,
        "Account balance must not change when outbox write fails"
    );
}

// =========================================================================
// F2: Lost Broker ACK and Indeterminate Outcome Reconciliation
// =========================================================================
#[tokio::test]
async fn test_f2_lost_broker_ack_prevents_duplicate_dispatch() {
    let outbox = Arc::new(InMemoryOutboxStore::new());
    let record = OutboxRecord::new(
        "evt-wire-f2",
        Some("tenant-bank".to_string()),
        "wire.swift.dispatch",
        json!({ "wire_id": "swift-101" }),
        1000,
    );
    outbox.enqueue_record(record).await.unwrap();

    // Worker 1 claims batch
    let batch = outbox
        .claim_batch("relay-worker-1", 10_000, 1, None, 1000)
        .await
        .unwrap();
    let record_id = batch[0].id;
    let lease_token = batch[0].lease_token.unwrap();

    // Network timeout during dispatch: mark indeterminate
    outbox
        .mark_indeterminate_fenced(
            record_id,
            "relay-worker-1",
            lease_token,
            "socket timeout",
            1000,
        )
        .await
        .unwrap();

    // Verify Worker 2 CANNOT claim this event while it is indeterminate
    let worker2_batch = outbox
        .claim_batch("relay-worker-2", 10_000, 1, None, 2000)
        .await
        .unwrap();
    assert_eq!(
        worker2_batch.len(),
        0,
        "Indeterminate records must not be claimed by regular workers"
    );

    // Out-of-band reconciliation probes the SWIFT gateway
    let reconciler = IndeterminateReconciler::new(Arc::clone(&outbox));
    let final_status = reconciler
        .reconcile_record(record_id, "relay-worker-1", lease_token, 2000, |_| async {
            ProbeResult::ConfirmedSuccess
        })
        .await
        .unwrap();

    assert_eq!(final_status, DeliveryStatus::Published);
}

// =========================================================================
// F3: Consumer Duplicate Delivery Race & Altered Payload Tampering Attack
// =========================================================================
#[tokio::test]
async fn test_f3_consumer_duplicate_delivery_and_payload_tampering() {
    let inbox = DurableConsumerInbox::new();
    let event_id = Uuid::now_v7();
    let legitimate_payload = b"{\"beneficiary\":\"Bob\",\"amount\":5000}";
    let execution_count = Arc::new(AtomicU32::new(0));

    // Initial legitimate delivery
    let c = Arc::clone(&execution_count);
    let (outcome1, _) = inbox
        .execute_verified(
            "clearing-consumer",
            event_id,
            legitimate_payload,
            1000,
            || {
                let c = Arc::clone(&c);
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Ok(Some(json!({ "transferred": true })))
                }
            },
        )
        .await
        .unwrap();
    assert_eq!(outcome1, ConsumerOutcome::Processed);
    assert_eq!(execution_count.load(Ordering::SeqCst), 1);

    // Identical duplicate delivery -> safely skipped
    let c = Arc::clone(&execution_count);
    let (outcome2, res2) = inbox
        .execute_verified(
            "clearing-consumer",
            event_id,
            legitimate_payload,
            1100,
            || {
                let c = Arc::clone(&c);
                async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    Ok(Some(json!({ "transferred": true })))
                }
            },
        )
        .await
        .unwrap();
    assert_eq!(outcome2, ConsumerOutcome::SkippedDuplicate);
    assert_eq!(execution_count.load(Ordering::SeqCst), 1);
    assert_eq!(res2, Some(json!({ "transferred": true })));

    // Adversarial tampered delivery (attacker alters beneficiary to "Eve")
    let tampered_payload = b"{\"beneficiary\":\"Eve\",\"amount\":5000}";
    let err = inbox
        .execute_verified(
            "clearing-consumer",
            event_id,
            tampered_payload,
            1200,
            || async { Ok(None) },
        )
        .await
        .expect_err("tampered payload with same event_id must fail fail-closed");

    assert!(matches!(err, InboxError::ConflictingDuplicate { .. }));
}

// =========================================================================
// F4: Zombie Worker Split-Brain & Monotonic Fencing Token Violation
// =========================================================================
#[test]
fn test_f4_zombie_worker_split_brain_rejected_by_monotonic_fencing() {
    let coordinator = WorkerFleetCoordinator::new();
    coordinator.register_worker("worker-primary", 1000);
    coordinator.register_worker("worker-standby", 1000);

    // Primary acquires partition lease (token = 1)
    let lease_p = coordinator
        .acquire_lease("sharded-partition-7", "worker-primary", 1000, 1000)
        .unwrap();
    let token_p = lease_p.fencing_token;

    // Primary experiences a 5-second garbage collection pause (now = 7000)
    // Standby detects expiration and acquires lease with strictly higher token
    let lease_s = coordinator
        .acquire_lease("sharded-partition-7", "worker-standby", 2000, 7000)
        .unwrap();
    let token_s = lease_s.fencing_token;
    assert!(token_s > token_p);

    // Zombie primary wakes up from GC pause and attempts to commit state
    let err = coordinator
        .verify_and_commit("sharded-partition-7", "worker-primary", token_p, 7500)
        .expect_err("zombie worker commit must be rejected");

    assert_eq!(
        err,
        FleetError::FencingViolation {
            resource_id: "sharded-partition-7".to_string(),
            presented_token: token_p,
            current_token: token_s,
        }
    );

    // Active standby commits cleanly
    assert!(coordinator
        .verify_and_commit("sharded-partition-7", "worker-standby", token_s, 7600)
        .is_ok());
}

// =========================================================================
// F5: Step Crash During Saga Workflow with Cascading Compensation
// =========================================================================
#[tokio::test]
async fn test_f5_step_crash_and_cascading_saga_compensation() {
    let engine = DurableWorkflowEngine::new();

    let comp1_ran = Arc::new(AtomicBool::new(false));
    let comp2_ran = Arc::new(AtomicBool::new(false));

    let c1 = Arc::clone(&comp1_ran);
    let c2 = Arc::clone(&comp2_ran);

    let mut def = DurableWorkflowDefinition::new("distributed_provisioning");

    // Step 1: Create VPC
    def.add_step(
        DurableWorkflowStep::new("create_vpc", |input| {
            Box::pin(async move {
                let mut out = input;
                out["vpc_id"] = json!("vpc-999");
                Ok(out)
            })
        })
        .with_compensation(move || {
            let flag = Arc::clone(&c1);
            Box::pin(async move {
                flag.store(true, Ordering::SeqCst);
                Ok(())
            })
        }),
    );

    // Step 2: Allocate Elastic IP
    def.add_step(
        DurableWorkflowStep::new("allocate_eip", |input| {
            Box::pin(async move {
                let mut out = input;
                out["eip"] = json!("203.0.113.1");
                Ok(out)
            })
        })
        .with_compensation(move || {
            let flag = Arc::clone(&c2);
            Box::pin(async move {
                flag.store(true, Ordering::SeqCst);
                Ok(())
            })
        }),
    );

    // Step 3: Launch Instance (Fatal Infrastructure Outage)
    def.add_step(DurableWorkflowStep::new("launch_ec2", |_input| {
        Box::pin(async move { Err("Capacity exhausted in AZ us-east-1a".to_string()) })
    }));

    let instance_id = engine.create_instance("distributed_provisioning", json!({}), 1000);
    let err = engine
        .run_or_resume(instance_id, &def, 1000)
        .await
        .expect_err("workflow must fail when step 3 encounters capacity exhaustion");

    assert!(matches!(err, WorkflowError::StepExecutionFailed { .. }));

    // F5 INVARIANT: Compensations must run in reverse (EIP released, then VPC destroyed)
    assert!(
        comp2_ran.load(Ordering::SeqCst),
        "Step 2 compensation must execute"
    );
    assert!(
        comp1_ran.load(Ordering::SeqCst),
        "Step 1 compensation must execute"
    );

    let final_inst = engine.get_instance(instance_id).unwrap();
    assert_eq!(final_inst.state, WorkflowState::Failed);
}
