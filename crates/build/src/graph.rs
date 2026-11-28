//! Dynamic resource topology used by the runtime delta planner.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use kernel::lifecycle::{DynamicResourceEnvelope, DynamicResourceKind, ResourceScope, TrustTier};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const MAX_RESOURCES: usize = 100_000;
const MAX_DEPENDENCIES_PER_RESOURCE: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ResourceTopologySnapshot {
    resources: BTreeMap<String, DynamicResourceEnvelope>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TopologyError {
    #[error("resource id is empty")]
    EmptyResourceId,
    #[error("resource map key `{key}` does not match envelope id `{declared}`")]
    MapKeyMismatch { key: String, declared: String },
    #[error("resource `{resource}` has too many dependencies ({actual}; maximum {maximum})")]
    TooManyDependencies {
        resource: String,
        actual: usize,
        maximum: usize,
    },
    #[error("resource `{resource}` declares duplicate dependency `{dependency}`")]
    DuplicateDependency {
        resource: String,
        dependency: String,
    },
    #[error("resource `{resource}` already exists with a different revision or digest")]
    ConflictingResource { resource: String },
    #[error("resource `{resource}` has missing dependency `{dependency}`")]
    MissingDependency {
        resource: String,
        dependency: String,
    },
    #[error("resource `{resource}` requires inactive dependency `{dependency}`")]
    InactiveDependency {
        resource: String,
        dependency: String,
    },
    #[error("resource id `{resource}` is not canonical")]
    NonCanonicalResourceId { resource: String },
    #[error("resource `{resource}` dependency `{dependency}` has an incompatible kind")]
    DependencyKindMismatch {
        resource: String,
        dependency: String,
    },
    #[error("resource `{resource}` dependency `{dependency}` has an invalid version requirement `{requirement}`")]
    InvalidVersionRequirement {
        resource: String,
        dependency: String,
        requirement: String,
    },
    #[error(
        "resource `{resource}` dependency `{dependency}` requires {requirement}, but found {found}"
    )]
    DependencyVersionMismatch {
        resource: String,
        dependency: String,
        requirement: String,
        found: String,
    },
    #[error("resource `{resource}` cannot depend on itself")]
    SelfDependency { resource: String },
    #[error("resource `{resource}` cannot depend on `{dependency}` because its scope would cross a tenant or scope boundary")]
    DependencyScopeViolation {
        resource: String,
        dependency: String,
    },
    #[error("resource dependency graph contains a cycle involving: {resources:?}")]
    DependencyCycle { resources: Vec<String> },
    #[error("resource topology exceeds the maximum of {maximum} resources")]
    TooManyResources { maximum: usize },
    #[error("resource `{resource}` trust tier {declared:?} is below the minimum {required:?} for {kind:?}")]
    InsufficientTrustTier {
        resource: String,
        kind: DynamicResourceKind,
        declared: TrustTier,
        required: TrustTier,
    },
}

impl ResourceTopologySnapshot {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add or replace a resource after validating its stable identity and
    /// bounded dependency list. Full closure, version, scope and cycle checks
    /// run again at `validate`, the publication boundary.
    pub fn add_resource(&mut self, resource: DynamicResourceEnvelope) -> Result<(), TopologyError> {
        if resource.resource_id.trim().is_empty() {
            return Err(TopologyError::EmptyResourceId);
        }
        if !is_canonical_resource_id(&resource.resource_id) {
            return Err(TopologyError::NonCanonicalResourceId {
                resource: resource.resource_id.clone(),
            });
        }
        if resource.dependencies.len() > MAX_DEPENDENCIES_PER_RESOURCE {
            return Err(TopologyError::TooManyDependencies {
                resource: resource.resource_id.clone(),
                actual: resource.dependencies.len(),
                maximum: MAX_DEPENDENCIES_PER_RESOURCE,
            });
        }
        if self.resources.len() >= MAX_RESOURCES
            && !self.resources.contains_key(&resource.resource_id)
        {
            return Err(TopologyError::TooManyResources {
                maximum: MAX_RESOURCES,
            });
        }
        if let Some(existing) = self.resources.get(&resource.resource_id) {
            // Resource identity and kind are stable. A same-revision write is
            // accepted only when it is byte-for-byte the same envelope; higher
            // revisions replace the prior snapshot, never roll it backwards.
            if resource.resource_kind != existing.resource_kind
                || resource.scope != existing.scope
                || resource.revision < existing.revision
                || (resource.revision == existing.revision && resource != *existing)
            {
                return Err(TopologyError::ConflictingResource {
                    resource: resource.resource_id.clone(),
                });
            }
            if resource.revision == existing.revision {
                return Ok(());
            }
        }
        self.resources
            .insert(resource.resource_id.clone(), resource);
        Ok(())
    }

    pub fn get(&self, resource_id: &str) -> Option<&DynamicResourceEnvelope> {
        self.resources.get(resource_id)
    }

    pub fn resources(&self) -> &BTreeMap<String, DynamicResourceEnvelope> {
        &self.resources
    }

    pub fn validate(&self) -> Result<(), TopologyError> {
        if self.resources.len() > MAX_RESOURCES {
            return Err(TopologyError::TooManyResources {
                maximum: MAX_RESOURCES,
            });
        }

        let mut adjacency: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut indegree: BTreeMap<String, usize> =
            self.resources.keys().cloned().map(|id| (id, 0)).collect();

        for (key, resource) in &self.resources {
            if key != &resource.resource_id {
                return Err(TopologyError::MapKeyMismatch {
                    key: key.clone(),
                    declared: resource.resource_id.clone(),
                });
            }
            if resource.resource_id.trim().is_empty() {
                return Err(TopologyError::EmptyResourceId);
            }
            if !is_canonical_resource_id(&resource.resource_id) {
                return Err(TopologyError::NonCanonicalResourceId {
                    resource: resource.resource_id.clone(),
                });
            }
            if resource.dependencies.len() > MAX_DEPENDENCIES_PER_RESOURCE {
                return Err(TopologyError::TooManyDependencies {
                    resource: resource.resource_id.clone(),
                    actual: resource.dependencies.len(),
                    maximum: MAX_DEPENDENCIES_PER_RESOURCE,
                });
            }

            let minimum_tier = minimum_trust_tier(resource.resource_kind);
            if resource.trust_tier < minimum_tier {
                return Err(TopologyError::InsufficientTrustTier {
                    resource: resource.resource_id.clone(),
                    kind: resource.resource_kind,
                    declared: resource.trust_tier,
                    required: minimum_tier,
                });
            }

            let mut dependency_ids = BTreeSet::new();
            for dependency in &resource.dependencies {
                if !dependency_ids.insert(dependency.name.clone()) {
                    return Err(TopologyError::DuplicateDependency {
                        resource: resource.resource_id.clone(),
                        dependency: dependency.name.clone(),
                    });
                }
                if dependency.name == resource.resource_id {
                    return Err(TopologyError::SelfDependency {
                        resource: resource.resource_id.clone(),
                    });
                }

                let Some(existing) = self.resources.get(&dependency.name) else {
                    if dependency.required {
                        return Err(TopologyError::MissingDependency {
                            resource: resource.resource_id.clone(),
                            dependency: dependency.name.clone(),
                        });
                    }
                    continue;
                };
                if !existing.active {
                    if dependency.required {
                        return Err(TopologyError::InactiveDependency {
                            resource: resource.resource_id.clone(),
                            dependency: dependency.name.clone(),
                        });
                    }
                    continue;
                }
                if existing.resource_kind != dependency.kind {
                    return Err(TopologyError::DependencyKindMismatch {
                        resource: resource.resource_id.clone(),
                        dependency: dependency.name.clone(),
                    });
                }
                let requirement =
                    semver::VersionReq::parse(&dependency.version_req).map_err(|_| {
                        TopologyError::InvalidVersionRequirement {
                            resource: resource.resource_id.clone(),
                            dependency: dependency.name.clone(),
                            requirement: dependency.version_req.clone(),
                        }
                    })?;
                let found = semver::Version::new(
                    existing.schema_version.major,
                    existing.schema_version.minor,
                    existing.schema_version.patch,
                );
                if !requirement.matches(&found) {
                    return Err(TopologyError::DependencyVersionMismatch {
                        resource: resource.resource_id.clone(),
                        dependency: dependency.name.clone(),
                        requirement: dependency.version_req.clone(),
                        found: found.to_string(),
                    });
                }
                if !scope_can_depend_on(&resource.scope, &existing.scope) {
                    return Err(TopologyError::DependencyScopeViolation {
                        resource: resource.resource_id.clone(),
                        dependency: dependency.name.clone(),
                    });
                }

                // Edge is dependency -> dependent; Kahn's algorithm below is
                // iterative so a malicious long chain cannot overflow the stack.
                adjacency
                    .entry(dependency.name.clone())
                    .or_default()
                    .push(resource.resource_id.clone());
                *indegree.entry(resource.resource_id.clone()).or_default() += 1;
            }
        }

        let mut ready: VecDeque<String> = indegree
            .iter()
            .filter_map(|(id, degree)| (*degree == 0).then_some(id.clone()))
            .collect();
        let mut visited = 0usize;
        while let Some(id) = ready.pop_front() {
            visited += 1;
            if let Some(dependents) = adjacency.get(&id) {
                for dependent in dependents {
                    if let Some(degree) = indegree.get_mut(dependent) {
                        *degree -= 1;
                        if *degree == 0 {
                            ready.push_back(dependent.clone());
                        }
                    }
                }
            }
        }
        if visited != indegree.len() {
            let cycle_members = indegree
                .into_iter()
                .filter_map(|(id, degree)| (degree > 0).then_some(id))
                .collect();
            return Err(TopologyError::DependencyCycle {
                resources: cycle_members,
            });
        }
        Ok(())
    }
}

/// Resource identifiers are logical keys, never free-form display names.
/// Reject whitespace/control characters and leading/trailing whitespace so
/// normalization cannot produce aliases at lookup or signature boundaries.
fn is_canonical_resource_id(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && !value
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
}

fn minimum_trust_tier(kind: DynamicResourceKind) -> TrustTier {
    match kind {
        DynamicResourceKind::Configuration
        | DynamicResourceKind::FeatureFlag
        | DynamicResourceKind::RouteManifest
        | DynamicResourceKind::TenantOverlay => TrustTier::D0TypedData,
        DynamicResourceKind::PolicyBundle | DynamicResourceKind::WorkflowDefinition => {
            TrustTier::D1ConstrainedPlan
        }
        DynamicResourceKind::WasmExtension => TrustTier::D2SandboxedComponent,
    }
}

/// A dependency may be global (Platform), in the same exact scope, or a
/// tenant-scoped resource may consume the corresponding tenant parent. A
/// dependency from a broader scope into a narrower scope is forbidden.
fn scope_can_depend_on(owner: &ResourceScope, dependency: &ResourceScope) -> bool {
    if matches!(dependency, ResourceScope::Platform) {
        return true;
    }
    match (owner, dependency) {
        (ResourceScope::Deployment(a), ResourceScope::Deployment(b)) => a == b,
        (ResourceScope::Region(a), ResourceScope::Region(b)) => a == b,
        (ResourceScope::Environment(a), ResourceScope::Environment(b)) => a == b,
        (ResourceScope::Application(a), ResourceScope::Application(b)) => a == b,
        (ResourceScope::Tenant(a), ResourceScope::Tenant(b)) => a == b,
        (ResourceScope::LegalEntity { tenant: a, .. }, ResourceScope::Tenant(b)) => a == b,
        (
            ResourceScope::LegalEntity {
                tenant: a,
                entity_id: ae,
                ..
            },
            ResourceScope::LegalEntity {
                tenant: b,
                entity_id: be,
                ..
            },
        ) => a == b && ae == be,
        (ResourceScope::Branch { tenant: a, .. }, ResourceScope::Tenant(b)) => a == b,
        (
            ResourceScope::Branch {
                tenant: a,
                branch_id: ab,
                ..
            },
            ResourceScope::Branch {
                tenant: b,
                branch_id: bb,
                ..
            },
        ) => a == b && ab == bb,
        (owner, dependency) => owner == dependency,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::{
        digest::ContentDigest,
        identity::{ActorId, TenantId},
        lifecycle::{
            DynamicResourceEnvelope, DynamicResourceKind, ResourceDependency, ResourceScope,
            TrustTier,
        },
        version::SemVer,
    };

    fn resource(id: &str, dependencies: Vec<ResourceDependency>) -> DynamicResourceEnvelope {
        let mut envelope = DynamicResourceEnvelope::new(
            id,
            DynamicResourceKind::Configuration,
            TrustTier::D0TypedData,
            ResourceScope::Platform,
            SemVer::new(1, 0, 0),
            1,
            ContentDigest::of_bytes(id.as_bytes()),
            ActorId::new(),
        );
        envelope.dependencies = dependencies;
        envelope
    }

    fn dependency(name: &str, kind: DynamicResourceKind, version_req: &str) -> ResourceDependency {
        ResourceDependency {
            name: name.into(),
            kind,
            version_req: version_req.into(),
            required: true,
        }
    }

    #[test]
    fn resource_identity_cannot_be_rewritten_or_rolled_back() {
        let mut topology = ResourceTopologySnapshot::new();
        let first = resource("config", vec![]);
        topology.add_resource(first.clone()).unwrap();
        topology.add_resource(first.clone()).unwrap();

        let mut same_revision_changed = first.clone();
        same_revision_changed.content_digest = ContentDigest::of_bytes(b"different");
        assert!(matches!(
            topology.add_resource(same_revision_changed),
            Err(TopologyError::ConflictingResource { .. })
        ));

        let mut rollback = first.clone();
        rollback.revision = 0;
        assert!(matches!(
            topology.add_resource(rollback),
            Err(TopologyError::ConflictingResource { .. })
        ));

        let mut next = first;
        next.revision = 2;
        next.content_digest = ContentDigest::of_bytes(b"revision-2");
        topology.add_resource(next.clone()).unwrap();
        assert_eq!(topology.get("config"), Some(&next));
    }

    #[test]
    fn dependency_closure_is_checked_at_publish_boundary() {
        let mut topology = ResourceTopologySnapshot::new();
        topology
            .add_resource(resource(
                "route",
                vec![dependency(
                    "config",
                    DynamicResourceKind::Configuration,
                    ">=1.0.0",
                )],
            ))
            .unwrap();
        assert!(matches!(
            topology.validate(),
            Err(TopologyError::MissingDependency { .. })
        ));
        topology.add_resource(resource("config", vec![])).unwrap();
        assert!(topology.validate().is_ok());
    }

    #[test]
    fn dependency_version_constraints_are_enforced() {
        let mut topology = ResourceTopologySnapshot::new();
        let mut owner = resource(
            "policy",
            vec![dependency(
                "config",
                DynamicResourceKind::Configuration,
                ">=2.0.0",
            )],
        );
        owner.resource_kind = DynamicResourceKind::PolicyBundle;
        owner.trust_tier = TrustTier::D1ConstrainedPlan;
        topology.add_resource(owner).unwrap();
        let mut config = resource("config", vec![]);
        config.schema_version = SemVer::new(1, 2, 0);
        topology.add_resource(config).unwrap();
        assert!(matches!(
            topology.validate(),
            Err(TopologyError::DependencyVersionMismatch { .. })
        ));
    }

    #[test]
    fn cycles_are_rejected_without_recursive_traversal() {
        let mut topology = ResourceTopologySnapshot::new();
        topology
            .add_resource(resource(
                "a",
                vec![dependency("b", DynamicResourceKind::Configuration, "*")],
            ))
            .unwrap();
        topology
            .add_resource(resource(
                "b",
                vec![dependency("a", DynamicResourceKind::Configuration, "*")],
            ))
            .unwrap();
        assert!(matches!(
            topology.validate(),
            Err(TopologyError::DependencyCycle { .. })
        ));
    }

    #[test]
    fn tenant_dependency_cannot_cross_tenant_boundary() {
        let tenant_a = TenantId::new();
        let tenant_b = TenantId::new();
        let mut owner = resource(
            "tenant-a-config",
            vec![dependency(
                "tenant-b-config",
                DynamicResourceKind::Configuration,
                "*",
            )],
        );
        owner.scope = ResourceScope::Tenant(tenant_a);
        let mut target = resource("tenant-b-config", vec![]);
        target.scope = ResourceScope::Tenant(tenant_b);
        let mut topology = ResourceTopologySnapshot::new();
        topology.add_resource(owner).unwrap();
        topology.add_resource(target).unwrap();
        assert!(matches!(
            topology.validate(),
            Err(TopologyError::DependencyScopeViolation { .. })
        ));
    }

    #[test]
    fn required_dependency_must_be_active_at_publication() {
        let mut topology = ResourceTopologySnapshot::new();
        topology
            .add_resource(resource(
                "route",
                vec![dependency(
                    "config",
                    DynamicResourceKind::Configuration,
                    "*",
                )],
            ))
            .unwrap();
        let mut config = resource("config", vec![]);
        config.active = false;
        topology.add_resource(config).unwrap();
        assert!(matches!(
            topology.validate(),
            Err(TopologyError::InactiveDependency { .. })
        ));
    }

    #[test]
    fn resource_ids_reject_whitespace_aliases() {
        let mut topology = ResourceTopologySnapshot::new();
        assert!(matches!(
            topology.add_resource(resource(" route ", vec![])),
            Err(TopologyError::NonCanonicalResourceId { .. })
        ));
    }

    #[test]
    fn map_key_must_match_envelope_identity() {
        let mut topology = ResourceTopologySnapshot::new();
        topology
            .resources
            .insert("alias".into(), resource("canonical", vec![]));
        assert!(matches!(
            topology.validate(),
            Err(TopologyError::MapKeyMismatch { .. })
        ));
    }
}
