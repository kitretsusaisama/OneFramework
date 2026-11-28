use kernel::infra::{
    ClusterId, ComputeKind, ConsistencyModel, HardwareArchitecture, HardwareSecurityLevel, HostId,
    InfrastructureAccountId, InfrastructureError, Jurisdiction, NetworkId,
    PlacementHardConstraints, PlacementSoftPreferences, ProviderCapabilityProfile, ProviderId,
    StorageVolumeId, WorkloadId, WorkloadPlacementRequest,
};

#[test]
fn test_infrastructure_identities_and_urns() {
    let p_k8s = ProviderId::kubernetes();
    assert_eq!(p_k8s.as_str(), "kubernetes");
    assert_eq!(p_k8s.to_string(), "kubernetes");

    let p_aws = ProviderId::aws();
    assert_eq!(p_aws.as_str(), "aws");

    let p_metal = ProviderId::bare_metal();
    assert_eq!(p_metal.as_str(), "bare-metal");

    let p_edge = ProviderId::linux_edge();
    assert_eq!(p_edge.as_str(), "linux-edge");

    let account = InfrastructureAccountId::new("acc-corp-001");
    assert_eq!(account.to_string(), "acc-corp-001");

    let cluster = ClusterId::new("k8s-prod-eu-1");
    assert_eq!(cluster.to_string(), "k8s-prod-eu-1");

    let host = HostId::new("node-baremetal-08");
    assert_eq!(host.to_string(), "node-baremetal-08");

    let workload_id = WorkloadId::new();
    assert!(!workload_id.to_string().is_empty());

    let vol = StorageVolumeId::new("vol-nvme-01");
    assert_eq!(vol.to_string(), "vol-nvme-01");

    let net = NetworkId::new("vpc-sovereign-01");
    assert_eq!(net.to_string(), "vpc-sovereign-01");
}

#[test]
fn test_provider_capability_profile_inspection() {
    let profile = ProviderCapabilityProfile {
        provider_id: ProviderId::kubernetes(),
        supported_architectures: vec![HardwareArchitecture::X86_64, HardwareArchitecture::Aarch64],
        supported_compute_kinds: vec![ComputeKind::Container, ComputeKind::WasmModule],
        supported_operations: vec![
            "provision".to_string(),
            "drain".to_string(),
            "scale".to_string(),
        ],
        consistency: ConsistencyModel::ReadAfterWrite,
        offline_tolerant: false,
        hardware_security: HardwareSecurityLevel::Tpm2,
    };

    assert!(profile.supports_architecture(HardwareArchitecture::X86_64));
    assert!(profile.supports_architecture(HardwareArchitecture::Aarch64));
    assert!(!profile.supports_architecture(HardwareArchitecture::Armv7));

    assert!(profile.supports_compute_kind(ComputeKind::Container));
    assert!(profile.supports_compute_kind(ComputeKind::WasmModule));
    assert!(!profile.supports_compute_kind(ComputeKind::MicroVM));

    assert!(profile.supports_operation("provision"));
    assert!(profile.supports_operation("drain"));
    assert!(!profile.supports_operation("live_migrate"));
}

#[test]
fn test_placement_request_and_hard_constraints() {
    let req = WorkloadPlacementRequest {
        workload_id: WorkloadId::new(),
        application_name: "billing-service".to_string(),
        generation_id: "gen-v16-01".to_string(),
        hard_constraints: PlacementHardConstraints {
            required_jurisdiction: Some(Jurisdiction::EuGdpr),
            required_architecture: Some(HardwareArchitecture::X86_64),
            required_compute_kind: Some(ComputeKind::Container),
            min_cpu_cores: 4,
            min_memory_mb: 8192,
            required_rollback_headroom_mb: 2048,
        },
        soft_preferences: PlacementSoftPreferences {
            cost_weight: 0.5,
            latency_weight: 0.3,
            provider_diversity_weight: 0.2,
        },
    };

    assert_eq!(
        req.hard_constraints.required_jurisdiction,
        Some(Jurisdiction::EuGdpr)
    );
    assert_eq!(req.hard_constraints.min_cpu_cores, 4);
    assert_eq!(req.hard_constraints.min_memory_mb, 8192);
    assert_eq!(req.hard_constraints.required_rollback_headroom_mb, 2048);
}

#[test]
fn test_infrastructure_error_display_and_serialization() {
    let err = InfrastructureError::ResidencyViolation {
        workload_id: "w-001".to_string(),
        required: Jurisdiction::EuGdpr,
        attempted: Jurisdiction::UsFedramp,
    };

    let msg = err.to_string();
    assert!(msg.contains("KSN_INFRA_RESIDENCY_VIOLATION"));
    assert!(msg.contains("EuGdpr"));
    assert!(msg.contains("UsFedramp"));

    let edge_err = InfrastructureError::StaleEdgeAuthority {
        edge_node_id: "edge-node-77".to_string(),
        lease_expired_at: 1700000000,
    };
    assert!(edge_err
        .to_string()
        .contains("KSN_INFRA_STALE_EDGE_AUTHORITY"));
}
