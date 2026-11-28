//! # kelson-ownership
//! Scope answers "where may I operate?"; ownership answers "who owns this resource?"
//! (11-SPEC §3 §15). A finance user may reach BU-4 without controlling the invoice
//! owned by LE-7.

use std::collections::BTreeSet;

use keel_context::{OwnershipRef, OwnershipSnapshot};
use keel_foundation::{AppError, TenantId};
use uuid::Uuid;

/// Runtime registry of ownership facts for resources touched by an execution.
#[derive(Debug, Default)]
pub struct OwnershipGraph {
    records: Vec<OwnershipRef>,
}

impl OwnershipGraph {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn declare(
        &mut self,
        tenant_id: TenantId,
        resource_type: impl Into<String>,
        resource_id: Uuid,
        owner_scope_path: impl Into<String>,
    ) -> Result<(), AppError> {
        let resource_type = resource_type.into();
        let owner_scope_path = owner_scope_path.into();
        if resource_type.trim().is_empty()
            || resource_type.len() > 128
            || !resource_type
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        {
            return Err(AppError::validation("invalid ownership resource type"));
        }
        if !valid_scope_path(&owner_scope_path) {
            return Err(AppError::validation("invalid canonical ownership scope path"));
        }
        if self.records.iter().any(|record| {
            record.tenant_id == tenant_id
                && record.resource_type == resource_type
                && record.resource_id == resource_id
        }) {
            return Err(AppError::conflict(
                "resource ownership is already declared for this tenant",
            ));
        }
        self.records.push(OwnershipRef {
            resource_type,
            resource_id,
            owner_scope_path,
            tenant_id,
        });
        Ok(())
    }

    pub fn owner_of(
        &self,
        tenant_id: TenantId,
        resource_type: &str,
        resource_id: &Uuid,
    ) -> Option<&OwnershipRef> {
        self.records
            .iter()
            .find(|r| {
                r.tenant_id == tenant_id
                    && r.resource_type == resource_type
                    && r.resource_id == *resource_id
            })
    }

    /// Compatibility check: every referenced resource's owner scope must sit inside
    /// the actor's effective scope (prefix rule, same as scope containment).
    pub fn compatible_with(
        snapshot: &OwnershipSnapshot,
        tenant_id: TenantId,
        scope_paths: &BTreeSet<String>,
    ) -> bool {
        snapshot.entries.iter().all(|entry| {
            entry.tenant_id == tenant_id
                && valid_scope_path(&entry.owner_scope_path)
                && scope_paths.iter().any(|p| {
                    valid_scope_path(p)
                        && (entry.owner_scope_path == *p
                            || entry.owner_scope_path.starts_with(&format!("{p}|")))
                })
        })
    }

    pub fn snapshot(&self) -> OwnershipSnapshot {
        OwnershipSnapshot {
            entries: self.records.clone(),
        }
    }
}

fn valid_scope_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && path.split('|').all(|segment| {
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && segment.len() <= 64
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use keel_context::OwnershipRef;

    #[test]
    fn ownership_must_sit_inside_scope() {
        let snap = OwnershipSnapshot {
            entries: vec![OwnershipRef {
                resource_type: "invoice".into(),
                resource_id: Uuid::now_v7(),
                owner_scope_path: "LE7".into(),
                tenant_id: TenantId::new(),
            }],
        };
        let mut scope_paths = BTreeSet::new();
        scope_paths.insert("BU4".to_string());
        let tenant = snap.entries[0].tenant_id;
        assert!(!OwnershipGraph::compatible_with(&snap, tenant, &scope_paths));
        scope_paths.insert("LE7".to_string());
        assert!(OwnershipGraph::compatible_with(&snap, tenant, &scope_paths));
        assert!(!OwnershipGraph::compatible_with(
            &snap,
            TenantId::new(),
            &scope_paths
        ));
    }

    #[test]
    fn ownership_declaration_is_unique_and_tenant_qualified() {
        let mut graph = OwnershipGraph::new();
        let tenant_a = TenantId::new();
        let tenant_b = TenantId::new();
        let resource = Uuid::now_v7();
        graph
            .declare(tenant_a, "invoice", resource, "LE1|BR1")
            .unwrap();
        assert!(graph
            .declare(tenant_a, "invoice", resource, "LE1|BR2")
            .is_err());
        assert!(graph
            .owner_of(tenant_b, "invoice", &resource)
            .is_none());
        assert!(graph
            .owner_of(tenant_a, "invoice", &resource)
            .is_some());
        assert!(graph
            .declare(tenant_a, "invoice", Uuid::now_v7(), "LE1|..|ADMIN")
            .is_err());
    }
}
