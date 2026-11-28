//! Adversarial Security Tests for Extension Sandbox & Host Boundary (P18.17).

use kernel::extension::{ExtensionCapability, ExtensionId, ExtensionPermission, PermissionScope};
use kernel::identity::TenantId;
use runtime::wasm::host_call::HostCallMediator;

#[test]
fn test_adversarial_filesystem_escape_attempt() {
    let mut mediator = HostCallMediator::new();
    let tenant = TenantId::new();
    let ext_id = ExtensionId::new("kelson.attacker.fs").unwrap();

    // Grant FilesystemRead capability generally
    mediator.grant_permission(ExtensionPermission::new(
        ext_id.clone(),
        ExtensionCapability::FilesystemRead { paths: vec![] },
        PermissionScope::Tenant(tenant),
        true,
    ));

    // Attacker attempts path traversal escape to host secrets
    let attack_paths = vec![
        "../../etc/passwd".to_string(),
        "/etc/shadow".to_string(),
        "C:\\Windows\\System32\\cmd.exe".to_string(),
    ];

    for path in attack_paths {
        let result = mediator.authorize_call(
            &ext_id,
            Some(&tenant),
            &ExtensionCapability::FilesystemRead {
                paths: vec![path.clone()],
            },
        );
        assert!(result.is_err(), "Must reject path traversal: {}", path);
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("Path traversal or restricted system path detected"));
    }
}

#[test]
fn test_adversarial_network_ssrf_attempt() {
    let mediator = HostCallMediator::new();
    let tenant = TenantId::new();
    let ext_id = ExtensionId::new("kelson.attacker.net").unwrap();

    // Attacker attempts link-local cloud metadata service or localhost SSRF
    let attack_hosts = vec![
        "127.0.0.1:8080".to_string(),
        "localhost".to_string(),
        "169.254.169.254".to_string(), // AWS/GCP/Azure instance metadata service
    ];

    for host in attack_hosts {
        let result = mediator.authorize_call(
            &ext_id,
            Some(&tenant),
            &ExtensionCapability::NetworkEgress {
                hosts: vec![host.clone()],
            },
        );
        assert!(
            result.is_err(),
            "Must reject localhost/metadata SSRF: {}",
            host
        );
        let err_msg = result.unwrap_err().to_string();
        assert!(err_msg.contains("Localhost or link-local SSRF attempt detected"));
    }
}

#[test]
fn test_adversarial_cross_tenant_escalation() {
    let mut mediator = HostCallMediator::new();
    let tenant_alpha = TenantId::new();
    let tenant_beta = TenantId::new();
    let ext_id = ExtensionId::new("kelson.attacker.tenant").unwrap();

    // Grant DatabaseWrite only to tenant_alpha
    mediator.grant_permission(ExtensionPermission::new(
        ext_id.clone(),
        ExtensionCapability::DatabaseWrite,
        PermissionScope::Tenant(tenant_alpha),
        true,
    ));

    // Attack: Attempt to execute DatabaseWrite in tenant_beta context
    let attack_call = mediator.authorize_call(
        &ext_id,
        Some(&tenant_beta),
        &ExtensionCapability::DatabaseWrite,
    );
    assert!(attack_call.is_err());
    let err_msg = attack_call.unwrap_err().to_string();
    assert!(err_msg.contains("Permission denied"));
}
