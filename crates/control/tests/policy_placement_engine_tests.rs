use control::infrastructure::{PlacementCandidateHost, PlacementDecision, PolicyPlacementEngine};
use kernel::infra::{
    ClusterId, ComputeKind, HardwareArchitecture, HostId, Jurisdiction, PlacementHardConstraints,
    PlacementSoftPreferences, ProviderId, WorkloadId, WorkloadPlacementRequest,
};

#[test]
fn test_placement_hard_constraint_gating_fail_closed() {
    let req = WorkloadPlacementRequest {
        workload_id: WorkloadId::new(),
        application_name: "eu-banking-service".to_string(),
        generation_id: "gen-v16-01".to_string(),
        hard_constraints: PlacementHardConstraints {
            required_jurisdiction: Some(Jurisdiction::EuGdpr),
            required_architecture: Some(HardwareArchitecture::X86_64),
            required_compute_kind: Some(ComputeKind::Container),
            min_cpu_cores: 4,
            min_memory_mb: 8192,
            required_rollback_headroom_mb: 2048, // Total memory required = 10,240 MB
        },
        soft_preferences: PlacementSoftPreferences::default(),
    };

    // Candidate 1: US FedRAMP (Residency mismatch)
    let host_us = PlacementCandidateHost {
        host_id: HostId::new("us-node-01"),
        cluster_id: ClusterId::new("us-east-cluster"),
        provider_id: ProviderId::aws(),
        jurisdiction: Jurisdiction::UsFedramp,
        architecture: HardwareArchitecture::X86_64,
        compute_kind: ComputeKind::Container,
        available_cpu_cores: 16,
        available_memory_mb: 32768,
        cost_per_hour_micros: 20000,
        network_latency_ms: 20,
    };

    // Candidate 2: Incompatible architecture (Aarch64)
    let host_arm = PlacementCandidateHost {
        host_id: HostId::new("eu-arm-01"),
        cluster_id: ClusterId::new("eu-cluster-arm"),
        provider_id: ProviderId::kubernetes(),
        jurisdiction: Jurisdiction::EuGdpr,
        architecture: HardwareArchitecture::Aarch64,
        compute_kind: ComputeKind::Container,
        available_cpu_cores: 8,
        available_memory_mb: 16384,
        cost_per_hour_micros: 10000,
        network_latency_ms: 10,
    };

    // Candidate 3: Insufficient memory with rollback headroom (has 9000 MB < 10,240 MB)
    let host_tight = PlacementCandidateHost {
        host_id: HostId::new("eu-tight-01"),
        cluster_id: ClusterId::new("eu-cluster-k8s"),
        provider_id: ProviderId::kubernetes(),
        jurisdiction: Jurisdiction::EuGdpr,
        architecture: HardwareArchitecture::X86_64,
        compute_kind: ComputeKind::Container,
        available_cpu_cores: 8,
        available_memory_mb: 9000,
        cost_per_hour_micros: 15000,
        network_latency_ms: 15,
    };

    // All fail hard constraints
    let decision_none = PolicyPlacementEngine::evaluate_placement(
        &req,
        &[host_us.clone(), host_arm.clone(), host_tight.clone()],
    );
    match decision_none {
        PlacementDecision::Rejected {
            reason,
            violated_constraint,
        } => {
            assert_eq!(violated_constraint, "hard_constraints_unsatisfied");
            assert!(reason.contains("hard constraints"));
        }
        other => panic!("Expected Rejected, got {:?}", other),
    }

    // Candidate 4: Fully compliant EU host with sufficient capacity
    let host_valid = PlacementCandidateHost {
        host_id: HostId::new("eu-compliant-01"),
        cluster_id: ClusterId::new("eu-cluster-k8s"),
        provider_id: ProviderId::kubernetes(),
        jurisdiction: Jurisdiction::EuGdpr,
        architecture: HardwareArchitecture::X86_64,
        compute_kind: ComputeKind::Container,
        available_cpu_cores: 8,
        available_memory_mb: 16384, // 16,384 > 10,240
        cost_per_hour_micros: 25000,
        network_latency_ms: 12,
    };

    let decision_ok = PolicyPlacementEngine::evaluate_placement(
        &req,
        &[host_us, host_arm, host_tight, host_valid.clone()],
    );
    match decision_ok {
        PlacementDecision::Admitted {
            host_id,
            cluster_id,
            explanation,
            reserved_headroom_mb,
            ..
        } => {
            assert_eq!(host_id, host_valid.host_id);
            assert_eq!(cluster_id, host_valid.cluster_id);
            assert_eq!(reserved_headroom_mb, 2048);
            assert!(explanation.contains("Selected host 'eu-compliant-01'"));
        }
        other => panic!("Expected Admitted, got {:?}", other),
    }
}

#[test]
fn test_placement_explainable_scoring_optimization() {
    let mut req = WorkloadPlacementRequest {
        workload_id: WorkloadId::new(),
        application_name: "latency-sensitive-service".to_string(),
        generation_id: "gen-v16-01".to_string(),
        hard_constraints: PlacementHardConstraints::default(),
        soft_preferences: PlacementSoftPreferences {
            cost_weight: 0.1,
            latency_weight: 0.8, // Heavily prioritize ultra-low latency
            provider_diversity_weight: 0.1,
        },
    };

    let low_latency_host = PlacementCandidateHost {
        host_id: HostId::new("host-fast-edge"),
        cluster_id: ClusterId::new("cluster-edge-01"),
        provider_id: ProviderId::linux_edge(),
        jurisdiction: Jurisdiction::GlobalUnrestricted,
        architecture: HardwareArchitecture::X86_64,
        compute_kind: ComputeKind::Container,
        available_cpu_cores: 4,
        available_memory_mb: 8192,
        cost_per_hour_micros: 80000, // Higher cost
        network_latency_ms: 2,       // 2ms latency
    };

    let cheap_host = PlacementCandidateHost {
        host_id: HostId::new("host-cheap-cloud"),
        cluster_id: ClusterId::new("cluster-cloud-01"),
        provider_id: ProviderId::aws(),
        jurisdiction: Jurisdiction::GlobalUnrestricted,
        architecture: HardwareArchitecture::X86_64,
        compute_kind: ComputeKind::Container,
        available_cpu_cores: 4,
        available_memory_mb: 8192,
        cost_per_hour_micros: 10000, // Very cheap
        network_latency_ms: 75,      // 75ms latency
    };

    // With latency_weight = 0.8, low_latency_host wins
    let res_fast = PolicyPlacementEngine::evaluate_placement(
        &req,
        &[low_latency_host.clone(), cheap_host.clone()],
    );
    match res_fast {
        PlacementDecision::Admitted {
            host_id,
            explanation,
            ..
        } => {
            assert_eq!(host_id, low_latency_host.host_id);
            assert!(explanation.contains("host-fast-edge"));
        }
        other => panic!("Expected Admitted, got {:?}", other),
    }

    // Now shift weights: cost_weight = 0.9, latency_weight = 0.05
    req.soft_preferences.cost_weight = 0.9;
    req.soft_preferences.latency_weight = 0.05;

    let res_cheap =
        PolicyPlacementEngine::evaluate_placement(&req, &[low_latency_host, cheap_host.clone()]);
    match res_cheap {
        PlacementDecision::Admitted {
            host_id,
            explanation,
            ..
        } => {
            assert_eq!(host_id, cheap_host.host_id);
            assert!(explanation.contains("host-cheap-cloud"));
        }
        other => panic!("Expected Admitted, got {:?}", other),
    }
}
