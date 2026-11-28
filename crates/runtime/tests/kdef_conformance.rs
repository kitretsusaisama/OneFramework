//! Verification tests for KDEF Dynamic Execution Fabric (Wave 1).

use kernel::digest::ContentDigest;
use kernel::identity::{ActorId, GenerationId, TenantId};
use kernel::lifecycle::{
    DynamicResourceEnvelope, DynamicResourceKind, ResourceDependency, ResourceScope, TrustTier,
};
use kernel::version::{AuthorizationRevision, ConfigRevision, FeatureRevision, SemVer};
use runtime::generation::{ActivationSet, Generation, GenerationRegistry, ResourceGraph};
use std::sync::Arc;
use std::thread;

#[test]
fn test_dynamic_resource_envelope_creation() {
    let digest = ContentDigest::of_bytes(b"{\"timeout\": 2500}");
    let owner = ActorId::new();
    let tenant = TenantId::new();
    let envelope = DynamicResourceEnvelope::new(
        "config.database.primary",
        DynamicResourceKind::Configuration,
        TrustTier::D0TypedData,
        ResourceScope::Tenant(tenant),
        SemVer::new(1, 2, 0),
        42,
        digest,
        owner,
    )
    .with_dependency(ResourceDependency {
        name: "policy.database.access".to_string(),
        kind: DynamicResourceKind::PolicyBundle,
        version_req: "^1.0.0".to_string(),
        required: true,
    });

    assert_eq!(envelope.resource_id, "config.database.primary");
    assert_eq!(envelope.trust_tier, TrustTier::D0TypedData);
    assert_eq!(envelope.revision, 42);
    assert_eq!(envelope.dependencies.len(), 1);
    assert!(envelope.active);
}

#[test]
fn test_activation_set_digest_determinism() {
    let gen_id = GenerationId::new();
    let mut set_a = ActivationSet::new(gen_id, 10).with_revisions(
        ConfigRevision::new(2),
        FeatureRevision::new(3),
        AuthorizationRevision::new(4),
    );
    set_a.add_component("module-billing");
    set_a.add_route("POST /api/v1/invoices");

    let mut set_b = ActivationSet::new(gen_id, 10).with_revisions(
        ConfigRevision::new(2),
        FeatureRevision::new(3),
        AuthorizationRevision::new(4),
    );
    set_b.add_component("module-billing");
    set_b.add_route("POST /api/v1/invoices");

    assert_eq!(set_a.set_digest, set_b.set_digest);
    assert!(set_a.contains_route("POST /api/v1/invoices"));
}

#[test]
fn test_partitioned_leases_under_concurrency() {
    let _gen = Generation::new(100, "concurrency test");
    let registry = Arc::new(GenerationRegistry::new("initial"));

    // Spawn 16 threads acquiring leases across partitions
    let mut handles = Vec::new();
    for _thread_idx in 0..16 {
        let reg = Arc::clone(&registry);
        handles.push(thread::spawn(move || {
            for _ in 0..1_000 {
                let lease = reg.acquire_lease();
                assert_eq!(lease.activation_set().sequence, 1);
                drop(lease);
            }
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    // Promote new generation
    let new_lease = registry.promote("epoch 2").unwrap();
    assert_eq!(new_lease.generation().generation.sequence, 2);
}

#[test]
fn test_kdef_resource_envelope_hash_determinism() {
    let digest = ContentDigest::of_bytes(b"data-payload-123");
    let owner = ActorId::new();
    let tenant = TenantId::new();
    let env_1 = DynamicResourceEnvelope::new(
        "res.billing.config",
        DynamicResourceKind::Configuration,
        TrustTier::D0TypedData,
        ResourceScope::Tenant(tenant),
        SemVer::new(1, 0, 0),
        1,
        digest.clone(),
        owner,
    );
    let env_2 = DynamicResourceEnvelope::new(
        "res.billing.config",
        DynamicResourceKind::Configuration,
        TrustTier::D0TypedData,
        ResourceScope::Tenant(tenant),
        SemVer::new(1, 0, 0),
        1,
        digest,
        owner,
    );

    assert_eq!(env_1, env_2);
    assert_eq!(env_1.content_digest, env_2.content_digest);
}

#[test]
fn test_activation_set_cycle_detection() {
    let owner = ActorId::new();
    let mut graph = ResourceGraph::new();

    // res_a depends on res_b
    let env_a = DynamicResourceEnvelope::new(
        "res_a",
        DynamicResourceKind::Configuration,
        TrustTier::D0TypedData,
        ResourceScope::Platform,
        SemVer::new(1, 0, 0),
        1,
        ContentDigest::of_bytes(b"a"),
        owner,
    )
    .with_dependency(ResourceDependency {
        name: "res_b".to_string(),
        kind: DynamicResourceKind::Configuration,
        version_req: "1.0".to_string(),
        required: true,
    });

    // res_b depends on res_a (cycle!)
    let env_b = DynamicResourceEnvelope::new(
        "res_b",
        DynamicResourceKind::Configuration,
        TrustTier::D0TypedData,
        ResourceScope::Platform,
        SemVer::new(1, 0, 0),
        1,
        ContentDigest::of_bytes(b"b"),
        owner,
    )
    .with_dependency(ResourceDependency {
        name: "res_a".to_string(),
        kind: DynamicResourceKind::Configuration,
        version_req: "1.0".to_string(),
        required: true,
    });

    graph.add_resource(env_a).unwrap();
    graph.add_resource(env_b).unwrap();

    let err = graph.validate_acyclic().unwrap_err();
    assert!(err.to_string().contains("Cyclic dependency detected"));

    // Attempting to enrich ActivationSet with cyclic graph must fail
    let act_set = ActivationSet::new(GenerationId::new(), 1);
    let res = act_set.with_resource_graph(&graph);
    assert!(res.is_err());
}

#[test]
fn test_activation_set_subsystem_revisions() {
    let gen_id = GenerationId::new();
    let set_orig = ActivationSet::new(gen_id, 1).with_revisions(
        ConfigRevision::new(1),
        FeatureRevision::new(1),
        AuthorizationRevision::new(1),
    );

    let set_updated = ActivationSet::new(gen_id, 1).with_revisions(
        ConfigRevision::new(2),
        FeatureRevision::new(1),
        AuthorizationRevision::new(1),
    );

    assert_ne!(set_orig.set_digest, set_updated.set_digest);
    assert_eq!(set_updated.config_revision, ConfigRevision::new(2));
}
