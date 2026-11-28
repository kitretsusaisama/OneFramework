use platform_services::governance::{
    CapacityAdmissionController, CapacityAdmissionDecision, ClusterCapacity,
    GenerationResourceDemand,
};

#[test]
fn test_capacity_admission_admitted_and_reservation_lifecycle() {
    let controller = CapacityAdmissionController::new();

    let cluster = ClusterCapacity {
        total_cpu_cores: 16,
        total_memory_mb: 32_768,
        allocated_cpu_cores: 6,
        allocated_memory_mb: 12_288,
    }; // Available: 10 cores, 20,480 MB

    let baseline = GenerationResourceDemand {
        cpu_cores: 4,
        memory_mb: 8_192,
    }; // Headroom needed: max(1, 4 * 0.25) = 1 core, max(512, 8192 * 0.25) = 2,048 MB

    let candidate = GenerationResourceDemand {
        cpu_cores: 4,
        memory_mb: 8_192,
    }; // Total needed: 4 + 1 = 5 cores, 8192 + 2048 = 10,240 MB

    let decision = controller.evaluate_and_reserve(&cluster, &baseline, &candidate, "gen-v15-01");

    let reservation_id = match decision {
        CapacityAdmissionDecision::Admitted {
            reservation_id,
            reserved_headroom_cpu,
            reserved_headroom_memory_mb,
        } => {
            assert_eq!(reserved_headroom_cpu, 1);
            assert_eq!(reserved_headroom_memory_mb, 2_048);
            reservation_id
        }
        other => panic!("Expected Admitted, got {:?}", other),
    };

    assert!(controller.has_reservation(&reservation_id));

    // Release reservation
    let released = controller.release_reservation(&reservation_id);
    assert!(released);
    assert!(!controller.has_reservation(&reservation_id));
}

#[test]
fn test_capacity_admission_rejected_insufficient_headroom() {
    let controller = CapacityAdmissionController::new();

    // Cluster with only 2 cores available
    let tight_cluster = ClusterCapacity {
        total_cpu_cores: 8,
        total_memory_mb: 16_384,
        allocated_cpu_cores: 6,
        allocated_memory_mb: 12_288,
    }; // Available: 2 cores, 4,096 MB

    let baseline = GenerationResourceDemand {
        cpu_cores: 4,
        memory_mb: 8_192,
    }; // Headroom required: 1 core, 2048 MB

    let heavy_candidate = GenerationResourceDemand {
        cpu_cores: 2,
        memory_mb: 4_096,
    }; // Total needed: 2 + 1 = 3 cores, 4096 + 2048 = 6144 MB

    let decision = controller.evaluate_and_reserve(
        &tight_cluster,
        &baseline,
        &heavy_candidate,
        "gen-v15-heavy",
    );

    match decision {
        CapacityAdmissionDecision::RejectedInsufficientHeadroom {
            reason,
            available_cpu,
            required_cpu,
            ..
        } => {
            assert_eq!(available_cpu, 2);
            assert_eq!(required_cpu, 3);
            assert!(reason.contains("mandatory rollback buffer"));
        }
        other => panic!("Expected RejectedInsufficientHeadroom, got {:?}", other),
    }
}
