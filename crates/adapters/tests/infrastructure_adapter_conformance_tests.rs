use adapters::{
    AwsCloudAdapter, BareMetalPrivateAdapter, InfrastructureAdapter, InfrastructureResourceSpec,
    KubernetesAdapter, LinuxEdgeAdapter,
};
use kernel::infra::{ComputeKind, HardwareArchitecture, InfrastructureError, ProviderId};
use std::collections::HashMap;

#[test]
fn test_kubernetes_adapter_conformance() {
    let adapter = KubernetesAdapter::new("production");
    assert_eq!(adapter.provider_id(), ProviderId::kubernetes());

    let mut spec = InfrastructureResourceSpec {
        resource_id: "order-worker-01".to_string(),
        compute_kind: ComputeKind::Container,
        architecture: HardwareArchitecture::X86_64,
        cpu_cores: 2,
        memory_mb: 4096,
        network_isolated: true,
        tags: HashMap::new(),
    };

    // 1. Valid provision
    let receipt = adapter
        .provision(&spec)
        .expect("K8s provision should succeed");
    assert_eq!(receipt.resource_id, "order-worker-01");
    assert!(receipt
        .provider_native_id
        .contains("k8s:production:pod-order-worker-01"));
    assert!(receipt.endpoint.unwrap().contains(".svc.cluster.local"));

    // 2. Discover observed resources
    let discovered = adapter.discover_resources().unwrap();
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].status, "Running");
    assert_eq!(discovered[0].allocated_cpu, 2);

    // 3. Rejection of unsupported architecture (Armv7 on K8s cluster profile)
    spec.architecture = HardwareArchitecture::Armv7;
    let unsupported_res = adapter.provision(&spec);
    assert!(matches!(
        unsupported_res,
        Err(InfrastructureError::UnsupportedCapability { .. })
    ));

    // 4. Drain & decommission
    let drain_res = adapter.drain_and_decommission("order-worker-01");
    assert!(drain_res.is_ok());
    let after_drain = adapter.discover_resources().unwrap();
    assert_eq!(after_drain[0].status, "Drained");
}

#[test]
fn test_aws_adapter_conformance_and_vpc_isolation() {
    let adapter = AwsCloudAdapter::new("us-east-1");
    assert_eq!(adapter.provider_id(), ProviderId::aws());

    let mut spec = InfrastructureResourceSpec {
        resource_id: "payment-gateway".to_string(),
        compute_kind: ComputeKind::MicroVM,
        architecture: HardwareArchitecture::Aarch64, // Graviton supported
        cpu_cores: 4,
        memory_mb: 8192,
        network_isolated: false, // Disallow un-isolated
        tags: HashMap::new(),
    };

    // Fails without network isolation
    let err = adapter.provision(&spec).unwrap_err();
    assert!(matches!(err, InfrastructureError::PermissionDenied { .. }));

    // Passes with network isolation
    spec.network_isolated = true;
    let receipt = adapter
        .provision(&spec)
        .expect("AWS provision should succeed");
    assert!(receipt
        .provider_native_id
        .starts_with("arn:aws:ecs:us-east-1:task/"));
}

#[test]
fn test_bare_metal_adapter_conformance() {
    let adapter = BareMetalPrivateAdapter::new("rack-dc-frankfurt-01");
    assert_eq!(adapter.provider_id(), ProviderId::bare_metal());

    let mut spec = InfrastructureResourceSpec {
        resource_id: "hft-matching-engine".to_string(),
        compute_kind: ComputeKind::BareMetalProcess,
        architecture: HardwareArchitecture::X86_64,
        cpu_cores: 16,
        memory_mb: 65536,
        network_isolated: true,
        tags: HashMap::new(),
    };

    let receipt = adapter
        .provision(&spec)
        .expect("Bare metal provision should succeed");
    assert!(receipt
        .provider_native_id
        .contains("baremetal:rack-dc-frankfurt-01:slot-"));
    assert!(receipt.endpoint.unwrap().starts_with("ipc:///"));

    // Rejects non-x86 architecture
    spec.architecture = HardwareArchitecture::Aarch64;
    let err = adapter.provision(&spec).unwrap_err();
    assert!(matches!(
        err,
        InfrastructureError::UnsupportedCapability { .. }
    ));
}

#[test]
fn test_linux_edge_adapter_conformance_and_offline_lease() {
    let lease_limit = 1700005000;
    let adapter = LinuxEdgeAdapter::new("edge-gateway-turbine-09", lease_limit);
    assert_eq!(adapter.provider_id(), ProviderId::linux_edge());

    // 1. Supports Armv7 edge architecture
    let mut spec = InfrastructureResourceSpec {
        resource_id: "telemetry-collector".to_string(),
        compute_kind: ComputeKind::WasmModule,
        architecture: HardwareArchitecture::Armv7,
        cpu_cores: 1,
        memory_mb: 512,
        network_isolated: false,
        tags: HashMap::new(),
    };

    let receipt = adapter
        .provision(&spec)
        .expect("Edge provision should succeed");
    assert!(receipt
        .provider_native_id
        .contains("edge:edge-gateway-turbine-09:proc-"));

    // 2. Memory limit safeguard (> 4096 MB rejected)
    spec.memory_mb = 8192;
    let quota_err = adapter.provision(&spec).unwrap_err();
    assert!(matches!(
        quota_err,
        InfrastructureError::QuotaExceeded { .. }
    ));

    // 3. Offline authorization lease validity
    assert!(adapter.assert_lease_validity(1700004000).is_ok());

    // Expired lease fails closed with StaleEdgeAuthority
    let stale_err = adapter.assert_lease_validity(1700006000).unwrap_err();
    assert!(matches!(
        stale_err,
        InfrastructureError::StaleEdgeAuthority { .. }
    ));
}
