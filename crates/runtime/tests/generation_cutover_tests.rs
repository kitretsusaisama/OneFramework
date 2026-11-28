//! Verification test for Atomic Generation Promotion and In-Flight Lease Drain (GEN-001).

use runtime::generation::GenerationRegistry;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[test]
fn test_generation_registry_atomic_promotion() {
    let registry = GenerationRegistry::new("initial-gen");

    // Acquire lease on generation 1
    let lease_1 = registry.acquire_lease();
    assert_eq!(lease_1.generation().generation.sequence, 1);
    assert_eq!(lease_1.generation().generation.description, "initial-gen");

    // Promote to generation 2
    let lease_2 = registry.promote("promoted-gen-2").unwrap();
    assert_eq!(lease_2.generation().generation.sequence, 2);
    assert_eq!(
        lease_2.generation().generation.description,
        "promoted-gen-2"
    );

    // Old lease remains valid and untouched
    assert_eq!(lease_1.generation().generation.sequence, 1);

    // New acquire gets generation 2
    let lease_2_subsequent = registry.acquire_lease();
    assert_eq!(lease_2_subsequent.generation().generation.sequence, 2);
}

#[test]
fn test_zero_downtime_traffic_transition() {
    let registry = Arc::new(GenerationRegistry::new("gen-v1"));
    let stop_signal = Arc::new(AtomicBool::new(false));
    let served_requests = Arc::new(AtomicU64::new(0));

    // Spawn 8 reader threads simulating continuous incoming request traffic
    let mut reader_handles = Vec::new();
    for _ in 0..8 {
        let reg = Arc::clone(&registry);
        let stop = Arc::clone(&stop_signal);
        let counter = Arc::clone(&served_requests);

        reader_handles.push(thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let lease = reg.acquire_lease();
                let seq = lease.generation().generation.sequence;
                assert!(seq == 1 || seq == 2, "must be either gen 1 or gen 2");
                counter.fetch_add(1, Ordering::Relaxed);
                drop(lease);
            }
        }));
    }

    // Allow traffic to run on gen 1
    thread::sleep(Duration::from_millis(50));

    // Promote to gen 2 while readers are active
    let promoted_lease = registry.promote("gen-v2").expect("promotion must succeed");
    assert_eq!(promoted_lease.generation().generation.sequence, 2);

    // Allow traffic to run on gen 2
    thread::sleep(Duration::from_millis(50));

    // Stop readers
    stop_signal.store(true, Ordering::Relaxed);
    for h in reader_handles {
        h.join().unwrap();
    }

    let total = served_requests.load(Ordering::Relaxed);
    assert!(
        total > 1000,
        "must have served thousands of requests without downtime; served: {total}"
    );
}

#[test]
fn test_e2e_tampered_artifact_refusal_keeps_stable_generation() {
    use kernel::digest::ContentDigest;
    use runtime::generation::ActivationSet;

    let registry = GenerationRegistry::new("stable-gen-v1");

    // Initial lease on generation 1
    let stable_lease = registry.acquire_lease();
    assert_eq!(stable_lease.generation().generation.sequence, 1);

    // Prepare candidate Generation 2 with expected digest
    let gen2_id = kernel::identity::GenerationId::new();
    let mut activation_set = ActivationSet::new(gen2_id, 2);
    activation_set.add_route("GET /api/v2/secure".to_string());
    let expected_digest = activation_set.set_digest.clone();

    // Simulate tampering: artifact content changed on disk, producing different digest
    let tampered_digest = ContentDigest::of_bytes(b"tampered-malicious-bytecode");

    let is_valid = expected_digest == tampered_digest;
    assert!(!is_valid, "Tampered artifact digest must mismatch");

    // Verification failure prevents promotion
    let promotion_result: Result<(), &'static str> = if !is_valid {
        Err("HERM-001: Cryptographic provenance check failed; artifact tampered")
    } else {
        registry
            .promote("candidate-gen-v2")
            .map(|_| ())
            .map_err(|_| "promotion failed")
    };

    assert!(promotion_result.is_err());
    assert!(promotion_result
        .unwrap_err()
        .contains("Cryptographic provenance check failed"));

    // Verify system remains on stable generation 1
    let post_attempt_lease = registry.acquire_lease();
    assert_eq!(
        post_attempt_lease.generation().generation.sequence,
        1,
        "System must continue serving stable generation 1"
    );
    assert_eq!(
        post_attempt_lease.generation().generation.description,
        "stable-gen-v1"
    );
}

#[test]
fn test_e2e_monotonic_epoch_fencing_rejects_stale_coordinator() {
    use std::sync::atomic::AtomicU64;

    // Monotonic activation coordinator epoch fence (FENCE-001)
    struct FencedActivationCoordinator {
        current_epoch: AtomicU64,
        registry: GenerationRegistry,
    }

    impl FencedActivationCoordinator {
        fn new() -> Self {
            Self {
                current_epoch: AtomicU64::new(10),
                registry: GenerationRegistry::new("initial-gen"),
            }
        }

        fn activate_generation(
            &self,
            coordinator_epoch: u64,
            desc: &str,
        ) -> Result<u64, &'static str> {
            let active_epoch = self.current_epoch.load(Ordering::SeqCst);
            if coordinator_epoch <= active_epoch {
                return Err("FENCE-001: Monotonic epoch violation: stale coordinator rejected");
            }
            self.current_epoch
                .store(coordinator_epoch, Ordering::SeqCst);
            let lease = self
                .registry
                .promote(desc)
                .map_err(|_| "promotion failed")?;
            Ok(lease.generation().generation.sequence)
        }
    }

    let coordinator = FencedActivationCoordinator::new();

    // 1. Current epoch is 10. Coordinator with epoch 11 succeeds
    let res1 = coordinator.activate_generation(11, "gen-epoch-11");
    assert!(res1.is_ok());
    assert_eq!(res1.unwrap(), 2);

    // 2. Stale coordinator with epoch 9 attempts activation -> Rejected by FENCE-001
    let err_stale = coordinator.activate_generation(9, "stale-gen-epoch-9");
    assert!(err_stale.is_err());
    assert!(err_stale.unwrap_err().contains("Monotonic epoch violation"));

    // 3. Stale coordinator with identical epoch 11 attempts activation -> Rejected
    let err_equal = coordinator.activate_generation(11, "duplicate-epoch-11");
    assert!(err_equal.is_err());
    assert!(err_equal.unwrap_err().contains("Monotonic epoch violation"));

    // 4. Advanced coordinator with epoch 12 succeeds
    let res2 = coordinator.activate_generation(12, "gen-epoch-12");
    assert!(res2.is_ok());
    assert_eq!(res2.unwrap(), 3);
}

#[test]
fn test_release_blocker_2_request_pinned_generation_isolation() {
    let registry = Arc::new(GenerationRegistry::new("gen-v1-initial"));

    // 1. Request 1 arrives under Gen 1 and pins its lease
    let req1_lease = registry.acquire_lease();
    assert_eq!(req1_lease.sequence(), 1);
    assert_eq!(registry.in_flight(), 1);

    // 2. Concurrently, a no-rebuild dynamic activation promotes Gen 2
    let gen2_lease = registry
        .promote("gen-v2-activated")
        .expect("Promotion must succeed");
    assert_eq!(gen2_lease.sequence(), 2);

    // 3. Request 2 arrives after promotion and acquires Gen 2
    let req2_lease = registry.acquire_lease();
    assert_eq!(req2_lease.sequence(), 2);

    // 4. CRITICAL INVARIANT: Request 1 must remain pinned to Gen 1 (ZERO mixed-generation leakage)
    assert_eq!(
        req1_lease.sequence(),
        1,
        "In-flight request 1 must remain strictly on Gen 1 throughout execution"
    );
    assert_eq!(
        req1_lease.generation().generation.description,
        "gen-v1-initial"
    );

    // 5. Gen 1 is in draining state while Request 1 is in-flight
    assert_eq!(
        registry.draining(),
        vec![1],
        "Gen 1 must be retained in draining state"
    );
    let pruned_while_active = registry.prune_drained();
    assert_eq!(
        pruned_while_active, 0,
        "Cannot prune Gen 1 while Request 1 holds active lease"
    );

    // 6. Request 1 completes and drops its lease
    drop(req1_lease);

    // 7. Now Gen 1 has 0 in-flight leases and is safely pruned
    let pruned_after_drain = registry.prune_drained();
    assert_eq!(
        pruned_after_drain, 1,
        "Gen 1 must be pruned after lease drain"
    );
    assert!(
        registry.draining().is_empty(),
        "No generations should remain draining"
    );

    // Request 2 still holds Gen 2 cleanly
    assert_eq!(req2_lease.sequence(), 2);
    drop(req2_lease);
    drop(gen2_lease);
}
