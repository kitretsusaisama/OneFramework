//! Fixed authorization scope shared by durable workflow SQL adapters.
//!
//! PostgreSQL additionally enforces RLS. MySQL has no native RLS, so every
//! operation must apply the exact scope columns validated here.
use platform_services::workflows::{WorkflowPortError, WorkflowScope};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkflowAccessScope {
    Platform,
    Tenant(Uuid),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WorkflowScopeColumns {
    pub kind: &'static str,
    pub tenant_id: Option<Uuid>,
    pub tenant_scope_id: Uuid,
}

impl WorkflowAccessScope {
    pub fn new_tenant(tenant_id: Uuid) -> Result<Self, WorkflowPortError> {
        if tenant_id.is_nil() {
            return Err(WorkflowPortError::ScopeMismatch);
        }
        Ok(Self::Tenant(tenant_id))
    }

    pub(crate) fn authorize(
        self,
        requested: &WorkflowScope,
    ) -> Result<WorkflowScopeColumns, WorkflowPortError> {
        requested
            .validate()
            .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?;
        match (self, requested) {
            (Self::Platform, WorkflowScope::Platform) => Ok(WorkflowScopeColumns {
                kind: "P",
                tenant_id: None,
                tenant_scope_id: Uuid::nil(),
            }),
            (Self::Platform, WorkflowScope::Tenant(id)) => Ok(WorkflowScopeColumns {
                kind: "T",
                tenant_id: Some(id.0),
                tenant_scope_id: id.0,
            }),
            (Self::Tenant(expected), WorkflowScope::Tenant(actual)) if expected == actual.0 => {
                if expected.is_nil() {
                    return Err(WorkflowPortError::ScopeMismatch);
                }
                Ok(WorkflowScopeColumns {
                    kind: "T",
                    tenant_id: Some(expected),
                    tenant_scope_id: expected,
                })
            }
            _ => Err(WorkflowPortError::ScopeMismatch),
        }
    }
}

pub(crate) fn db_i64(value: u64, name: &str) -> Result<i64, WorkflowPortError> {
    i64::try_from(value)
        .map_err(|_| WorkflowPortError::Adapter(format!("{name} exceeds SQL BIGINT")))
}

pub(crate) fn from_db_i64(value: i64, name: &str) -> Result<u64, WorkflowPortError> {
    u64::try_from(value)
        .map_err(|_| WorkflowPortError::Adapter(format!("database returned invalid {name}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::identity::TenantId;

    #[test]
    fn tenant_adapter_is_fixed_and_rejects_cross_tenant_or_platform_scope() {
        let tenant = Uuid::now_v7();
        let other = Uuid::now_v7();
        let adapter = WorkflowAccessScope::new_tenant(tenant).unwrap();
        assert_eq!(
            adapter
                .authorize(&WorkflowScope::Tenant(TenantId(tenant)))
                .unwrap()
                .tenant_scope_id,
            tenant
        );
        assert!(adapter
            .authorize(&WorkflowScope::Tenant(TenantId(other)))
            .is_err());
        assert!(adapter.authorize(&WorkflowScope::Platform).is_err());
    }

    #[test]
    fn platform_adapter_can_address_platform_and_tenant_namespaces_separately() {
        let tenant = Uuid::now_v7();
        let platform = WorkflowAccessScope::Platform;
        let platform_columns = platform.authorize(&WorkflowScope::Platform).unwrap();
        let tenant_columns = platform
            .authorize(&WorkflowScope::Tenant(TenantId(tenant)))
            .unwrap();
        assert_eq!(platform_columns.kind, "P");
        assert_eq!(platform_columns.tenant_scope_id, Uuid::nil());
        assert_eq!(tenant_columns.kind, "T");
        assert_eq!(tenant_columns.tenant_id, Some(tenant));
    }

    #[test]
    fn nil_tenant_is_rejected_at_adapter_construction_and_request_boundary() {
        assert!(WorkflowAccessScope::new_tenant(Uuid::nil()).is_err());
        assert!(WorkflowAccessScope::Platform
            .authorize(&WorkflowScope::Tenant(TenantId(Uuid::nil())))
            .is_err());
    }
}
