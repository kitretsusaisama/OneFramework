//! Executable safety and liveness invariant proofs for infrastructure state machines (P16.16).

use control::infrastructure::{
    EdgeCoordinator, EdgeOfflineLease, PlacementCandidateHost, PlacementDecision,
    PolicyPlacementEngine, SovereigntyGovernor, SovereigntyPolicy,
};
use kernel::infra::{
    ClusterId, ComputeKind, HardwareArchitecture, HostId, Jurisdiction, PlacementHardConstraints,
    PlacementSoftPreferences, ProviderId, WorkloadId, WorkloadPlacementRequest,
};

/// Proof of Safety Invariant 1: Strict Jurisdiction Locality Invariant.
/// For all workloads with mandated jurisdiction J_req != GlobalUnrestricted,
/// placement is mathematically impossible on any host where J_host != J_req.
#[test]
fn prove_safety_invariant_1_strict_jurisdiction_locality() {
    let all_jurisdictions = [
        Jurisdiction::EuGdpr,
        Jurisdiction::UsFedramp,
        Jurisdiction::ChFinma,
        Jurisdiction::ApacSovereign,
    ];

    for &mandated in &all_jurisdictions {
        let req = WorkloadPlacementRequest {
            workload_id: WorkloadId::new(),
            application_name: "sovereign-app".to_string(),
            generation_id: "gen-v1".to_string(),
            hard_constraints: PlacementHardConstraints {
                required_jurisdiction: Some(mandated),
                required_architecture: None,
                required_compute_kind: None,
                min_cpu_cores: 1,
                min_memory_mb: 512,
                required_rollback_headroom_mb: 256,
            },
            soft_preferences: PlacementSoftPreferences::default(),
        };

        // Create candidates in every jurisdiction
        let candidates: Vec<PlacementCandidateHost> = all_jurisdictions
            .iter()
            .enumerate()
            .map(|(i, &j)| PlacementCandidateHost {
                host_id: HostId::new(format!("host-{}", i)),
                cluster_id: ClusterId::new(format!("cluster-{}", i)),
                provider_id: ProviderId::kubernetes(),
                jurisdiction: j,
                architecture: HardwareArchitecture::X86_64,
                compute_kind: ComputeKind::Container,
                available_cpu_cores: 8,
                available_memory_mb: 16384,
                cost_per_hour_micros: 10000,
                network_latency_ms: 10,
            })
            .collect();

        let decision = PolicyPlacementEngine::evaluate_placement(&req, &candidates);

        match decision {
            PlacementDecision::Admitted { host_id, .. } => {
                let selected_host = candidates.iter().find(|h| h.host_id == host_id).unwrap();
                // INVARIANT: Selected host jurisdiction MUST match mandated jurisdiction
                assert_eq!(selected_host.jurisdiction, mandated);
            }
            PlacementDecision::Rejected { .. } => {
                panic!("Candidate with matching jurisdiction existed but was rejected");
            }
        }
    }
}

/// Proof of Safety Invariant 2: Rollback Capacity Safety Margin Invariant.
/// No placement decision can admit a workload if available memory < (min_memory + headroom).
#[test]
fn prove_safety_invariant_2_rollback_capacity_margin() {
    let req = WorkloadPlacementRequest {
        workload_id: WorkloadId::new(),
        application_name: "app".to_string(),
        generation_id: "gen-v1".to_string(),
        hard_constraints: PlacementHardConstraints {
            required_jurisdiction: None,
            required_architecture: None,
            required_compute_kind: None,
            min_cpu_cores: 2,
            min_memory_mb: 4096,
            required_rollback_headroom_mb: 2048, // Total required = 6144 MB
        },
        soft_preferences: PlacementSoftPreferences::default(),
    };

    // Candidate has 6143 MB (1 MB short of required 6144 MB)
    let tight_candidate = PlacementCandidateHost {
        host_id: HostId::new("host-short-1mb"),
        cluster_id: ClusterId::new("cluster-01"),
        provider_id: ProviderId::kubernetes(),
        jurisdiction: Jurisdiction::GlobalUnrestricted,
        architecture: HardwareArchitecture::X86_64,
        compute_kind: ComputeKind::Container,
        available_cpu_cores: 4,
        available_memory_mb: 6143,
        cost_per_hour_micros: 10000,
        network_latency_ms: 10,
    };

    let decision = PolicyPlacementEngine::evaluate_placement(&req, &[tight_candidate]);
    assert!(matches!(decision, PlacementDecision::Rejected { .. }));
}

/// Proof of Safety Invariant 3: Bounded Offline Authority Expiration.
/// No operation can execute on an edge node once current_epoch_ms > lease.expires_at_epoch_ms.
#[test]
fn prove_safety_invariant_3_bounded_offline_authority() {
    let coordinator = EdgeCoordinator::new();
    let expiry = 1_700_000_100;
    let node_id = "edge-bounded-node";

    coordinator.register_node(EdgeOfflineLease {
        node_id: node_id.to_string(),
        granted_at_epoch_ms: 1_700_000_000,
        expires_at_epoch_ms: expiry,
        allowed_offline_operations: vec!["log_telemetry".to_string()],
    });

    // Valid at exactly expiry
    assert!(coordinator.validate_offline_execution(node_id, "log_telemetry", expiry).is_ok());

    // Fails closed at expiry + 1ms
    assert!(coordinator.validate_offline_execution(node_id, "log_telemetry", expiry + 1).is_err());
}
