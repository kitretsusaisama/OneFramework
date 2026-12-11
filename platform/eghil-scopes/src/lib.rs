//! # kelson-scope
//! Scope graph (11-SPEC §3): NOT one strict tree — a tenant has many parallel
//! hierarchies (LE / BU / Region / Location / Branch / Department / CostCenter /
//! Warehouse / custom). Effective scope = grant nodes + their descendants, computed
//! once and frozen into the ExecutionContext as a `ScopeSnapshot`.

use std::collections::{BTreeSet, HashMap};

use eghil_context::ScopeSnapshot;
use eghil_foundation::{AppError, AuthorizationRevision, ScopeNodeId, TenantId};
use serde::{Deserialize, Serialize};

/// Scope segments become persisted materialized paths and are compared at
/// authorization boundaries. Keep their alphabet canonical and bounded.
const MAX_SCOPE_SEGMENT_BYTES: usize = 64;
const MAX_SCOPE_PATH_BYTES: usize = 512;

fn valid_scope_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_SCOPE_SEGMENT_BYTES
        && value != "."
        && value != ".."
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn valid_scope_path(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_SCOPE_PATH_BYTES
        && value.split('|').all(valid_scope_segment)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScopeNodeKind {
    LegalEntity,
    BusinessUnit,
    Region,
    Location,
    Branch,
    Department,
    CostCenter,
    Warehouse,
    Custom(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeNode {
    pub id: ScopeNodeId,
    pub tenant_id: TenantId,
    pub kind: ScopeNodeKind,
    pub name: String,
    /// Materialized path (`LE1` / `LE1|LOC5`). Parent path + "|" + name.
    pub path: String,
    pub parent: Option<ScopeNodeId>,
}

/// A grant attaches a membership to a node; descendants are included.
#[derive(Debug, Clone)]
pub struct ScopeGrant {
    pub membership_id: eghil_foundation::MembershipId,
    /// Tenant authority is explicit; it is never inferred from a caller-supplied
    /// node identifier alone.
    pub tenant_id: TenantId,
    pub node_id: ScopeNodeId,
}

/// Frozen effective scope: where may this actor operate.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScopeSet {
    /// All grants in one effective set must belong to this tenant.
    pub tenant_id: Option<TenantId>,
    /// Materialized paths of granted nodes (descendant inclusion via prefix rule).
    pub paths: BTreeSet<String>,
    pub node_ids: BTreeSet<ScopeNodeId>,
    pub revision: AuthorizationRevision,
}

impl ScopeSet {
    /// Prefix rule: resource path is inside the scope iff it equals a granted path
    /// or extends one (`GRANT|CHILD...`).
    pub fn contains_path(&self, tenant_id: TenantId, resource_owner_path: &str) -> bool {
        if self.tenant_id != Some(tenant_id) || !valid_scope_path(resource_owner_path) {
            return false;
        }
        self.paths.iter().any(|p| {
            valid_scope_path(p)
                && (resource_owner_path == p || resource_owner_path.starts_with(&format!("{p}|")))
        })
    }

    pub fn to_snapshot(&self, computed_at: time::OffsetDateTime) -> ScopeSnapshot {
        ScopeSnapshot {
            nodes: Vec::new(), // node details hydrated by the hydrator when needed
            tenant_id: self.tenant_id,
            revision: self.revision,
            computed_at,
        }
    }
}

#[derive(Debug, Default)]
pub struct ScopeGraph {
    nodes: HashMap<ScopeNodeId, ScopeNode>,
    children: HashMap<Option<ScopeNodeId>, Vec<ScopeNodeId>>,
}

impl ScopeGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert a node; path is computed from parent (+ validation).
    pub fn insert(
        &mut self,
        id: ScopeNodeId,
        tenant_id: TenantId,
        kind: ScopeNodeKind,
        name: impl Into<String>,
        parent: Option<ScopeNodeId>,
    ) -> Result<&ScopeNode, AppError> {
        let name = name.into();
        if !valid_scope_segment(&name) {
            return Err(AppError::validation(format!(
                "invalid scope node name {name:?}; expected 1..={MAX_SCOPE_SEGMENT_BYTES} ASCII letters, digits, '_' or '-'"
            )));
        }
        if self.nodes.contains_key(&id) {
            return Err(AppError::validation(format!(
                "duplicate scope node id {id}"
            )));
        }
        let path = match parent {
            None => name.clone(),
            Some(pid) => {
                let p = self.nodes.get(&pid).ok_or_else(|| {
                    AppError::validation(format!("parent scope node {pid} not found"))
                })?;
                if p.tenant_id != tenant_id {
                    return Err(AppError::validation(
                        "scope parent and child must belong to the same tenant",
                    ));
                }
                format!("{}|{}", p.path, name)
            }
        };
        if !valid_scope_path(&path) {
            return Err(AppError::validation(
                "scope materialized path exceeds the canonical path bound",
            ));
        }
        if self
            .nodes
            .values()
            .any(|existing| existing.tenant_id == tenant_id && existing.path == path)
        {
            return Err(AppError::validation(
                "scope materialized path must be unique within a tenant",
            ));
        }
        let node = ScopeNode {
            id,
            tenant_id,
            kind,
            name,
            path,
            parent,
        };
        self.children.entry(parent).or_default().push(id);
        self.nodes.insert(id, node);
        Ok(&self.nodes[&id])
    }

    pub fn get(&self, id: &ScopeNodeId) -> Option<&ScopeNode> {
        self.nodes.get(id)
    }

    pub fn by_path(&self, tenant_id: TenantId, path: &str) -> Option<&ScopeNode> {
        if !valid_scope_path(path) {
            return None;
        }
        self.nodes
            .values()
            .find(|n| n.tenant_id == tenant_id && n.path == path)
    }

    /// Effective scope for a set of grants: grant nodes + all descendants.
    pub fn effective_scope(
        &self,
        grants: &[ScopeGrant],
        revision: AuthorizationRevision,
    ) -> Result<ScopeSet, AppError> {
        let mut set = ScopeSet {
            revision,
            ..Default::default()
        };
        for g in grants {
            let root = self.nodes.get(&g.node_id).ok_or_else(|| {
                AppError::validation(format!("grant references unknown scope node {}", g.node_id))
            })?;
            if root.tenant_id != g.tenant_id {
                return Err(AppError::validation(
                    "scope grant tenant does not match the granted node tenant",
                ));
            }
            match set.tenant_id {
                Some(tenant) if tenant != g.tenant_id => {
                    return Err(AppError::validation(
                        "one effective scope snapshot cannot combine grants from multiple tenants",
                    ));
                }
                None => set.tenant_id = Some(g.tenant_id),
                _ => {}
            }
            self.collect(root.id, &mut set);
        }
        Ok(set)
    }

    fn collect(&self, id: ScopeNodeId, set: &mut ScopeSet) {
        if let Some(node) = self.nodes.get(&id) {
            if set.node_ids.insert(node.id) {
                set.paths.insert(node.path.clone());
                for child in self.children.get(&Some(id)).cloned().unwrap_or_default() {
                    self.collect(child, set);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph() -> (ScopeGraph, ScopeNodeId, ScopeNodeId, TenantId) {
        let tenant = TenantId::new();
        let mut g = ScopeGraph::new();
        let le1 = ScopeNodeId::new();
        let loc5 = ScopeNodeId::new();
        g.insert(le1, tenant, ScopeNodeKind::LegalEntity, "LE1", None)
            .unwrap();
        g.insert(loc5, tenant, ScopeNodeKind::Location, "LOC5", Some(le1))
            .unwrap();
        (g, le1, loc5, tenant)
    }

    fn grant(node: ScopeNodeId, tenant_id: TenantId) -> ScopeGrant {
        ScopeGrant {
            membership_id: eghil_foundation::MembershipId::new(),
            tenant_id,
            node_id: node,
        }
    }

    #[test]
    fn paths_materialize_from_parents() {
        let (g, _le1, loc5, _) = graph();
        assert_eq!(g.get(&loc5).unwrap().path, "LE1|LOC5");
    }

    #[test]
    fn grant_includes_descendants() {
        let (g, le1, _loc5, _) = graph();
        let set = g
            .effective_scope(
                &[grant(le1, g.get(&le1).unwrap().tenant_id)],
                AuthorizationRevision(7),
            )
            .unwrap();
        assert!(set.paths.contains("LE1"));
        assert!(set.paths.contains("LE1|LOC5"));
    }

    #[test]
    fn effective_scope_rejects_grants_from_multiple_tenants() {
        let (mut graph, root_a, _, tenant_a) = graph();
        let tenant_b = TenantId::new();
        let root_b = ScopeNodeId::new();
        graph
            .insert(root_b, tenant_b, ScopeNodeKind::Branch, "BR2", None)
            .unwrap();
        let result = graph.effective_scope(
            &[grant(root_a, tenant_a), grant(root_b, tenant_b)],
            AuthorizationRevision(2),
        );
        assert!(result.is_err());
    }

    #[test]
    fn contains_path_prefix_rule() {
        let (g, _le1, loc5, _) = graph();
        let tenant = g.get(&loc5).unwrap().tenant_id;
        let set = g
            .effective_scope(&[grant(loc5, tenant)], AuthorizationRevision(1))
            .unwrap();
        assert!(set.contains_path(tenant, "LE1|LOC5"));
        assert!(set.contains_path(tenant, "LE1|LOC5|WARD2"));
        assert!(!set.contains_path(tenant, "LE1"));
        assert!(!set.contains_path(tenant, "LE1|LOC55"));
        assert!(!set.contains_path(tenant, "LE2|LOC5"));
        assert!(!set.contains_path(TenantId::new(), "LE1|LOC5"));
    }

    #[test]
    fn grant_to_unknown_node_fails() {
        let (g, _, _, _) = graph();
        assert!(g
            .effective_scope(
                &[grant(ScopeNodeId::new(), TenantId::new())],
                AuthorizationRevision(1)
            )
            .is_err());
    }

    #[test]
    fn rejects_ambiguous_materialized_paths_within_tenant() {
        let mut g = ScopeGraph::new();
        let tenant = TenantId::new();
        g.insert(
            ScopeNodeId::new(),
            tenant,
            ScopeNodeKind::LegalEntity,
            "LE1",
            None,
        )
        .unwrap();
        assert!(g
            .insert(
                ScopeNodeId::new(),
                tenant,
                ScopeNodeKind::Warehouse,
                "LE1",
                None
            )
            .is_err());
    }

    #[test]
    fn rejects_cross_tenant_parent_child_link() {
        let mut g = ScopeGraph::new();
        let tenant_a = TenantId::new();
        let tenant_b = TenantId::new();
        let parent = ScopeNodeId::new();
        let child = ScopeNodeId::new();
        g.insert(parent, tenant_a, ScopeNodeKind::LegalEntity, "LE-A", None)
            .unwrap();
        assert!(g
            .insert(child, tenant_b, ScopeNodeKind::Branch, "BR-B", Some(parent))
            .is_err());
    }

    #[test]
    fn rejects_duplicate_node_identifier() {
        let mut g = ScopeGraph::new();
        let tenant = TenantId::new();
        let id = ScopeNodeId::new();
        g.insert(id, tenant, ScopeNodeKind::LegalEntity, "LE1", None)
            .unwrap();
        assert!(g
            .insert(id, tenant, ScopeNodeKind::Branch, "BR1", None)
            .is_err());
        assert_eq!(g.get(&id).unwrap().name, "LE1");
    }

    #[test]
    fn rejects_grant_tenant_mismatch() {
        let (g, le1, _, _) = graph();
        assert!(g
            .effective_scope(&[grant(le1, TenantId::new())], AuthorizationRevision(1),)
            .is_err());
    }

    #[test]
    fn rejects_traversal_delimiters_and_noncanonical_segments() {
        let mut graph = ScopeGraph::new();
        let tenant = TenantId::new();
        for invalid in ["", ".", "..", "A|B", "A/B", "A\\B", "A B", "A:B"] {
            assert!(
                graph
                    .insert(
                        ScopeNodeId::new(),
                        tenant,
                        ScopeNodeKind::Custom("x".into()),
                        invalid,
                        None,
                    )
                    .is_err(),
                "scope segment {invalid:?} must be rejected"
            );
        }
    }

    #[test]
    fn path_membership_rejects_noncanonical_resource_paths() {
        let mut graph = ScopeGraph::new();
        let tenant = TenantId::new();
        let node = ScopeNodeId::new();
        graph
            .insert(node, tenant, ScopeNodeKind::Branch, "BR1", None)
            .unwrap();
        let set = graph
            .effective_scope(&[grant(node, tenant)], AuthorizationRevision(1))
            .unwrap();
        assert!(!set.contains_path(tenant, "BR1|..|ADMIN"));
        assert!(!set.contains_path(tenant, "BR10"));
        assert!(set.contains_path(tenant, "BR1|DEPT2"));
    }

    #[test]
    fn path_lookup_is_tenant_qualified() {
        let (graph, root, _, tenant) = graph();
        assert!(graph.by_path(tenant, "LE1").is_some());
        assert!(graph.by_path(TenantId::new(), "LE1").is_none());
        assert!(graph.by_path(tenant, "LE1|..|ADMIN").is_none());
        assert_eq!(graph.get(&root).unwrap().tenant_id, tenant);
    }
}
