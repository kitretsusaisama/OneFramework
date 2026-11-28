//! Explicit database authorization scope for durable outbox adapters.
//!
//! MySQL has no PostgreSQL-style row-level security. The adapter therefore
//! requires an explicit platform or tenant scope and applies it to every read,
//! claim and mutation. PostgreSQL applies the same filter as defence in depth;
//! database roles/RLS remain the authoritative containment boundary there.

use platform_services::events::OutboxStorageError;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboxAccessScope {
    Platform,
    Tenant(Uuid),
}

impl OutboxAccessScope {
    pub fn tenant_filter(
        self,
        requested: Option<&str>,
    ) -> Result<Option<Uuid>, OutboxStorageError> {
        if matches!(self, Self::Tenant(tenant_id) if tenant_id.is_nil()) {
            return Err(OutboxStorageError::Conflict(
                "the nil UUID cannot be used as a tenant adapter scope".into(),
            ));
        }
        let requested = requested.map(parse_tenant_id).transpose()?;
        match self {
            Self::Platform => Ok(requested),
            Self::Tenant(tenant_id) => {
                if let Some(requested) = requested {
                    if requested != tenant_id {
                        return Err(OutboxStorageError::Conflict(
                            "requested tenant does not match the adapter's authorized tenant"
                                .into(),
                        ));
                    }
                }
                Ok(Some(tenant_id))
            }
        }
    }

    pub fn permits_record(self, tenant_id: Option<Uuid>) -> bool {
        match self {
            Self::Platform => true,
            Self::Tenant(expected) => !expected.is_nil() && tenant_id == Some(expected),
        }
    }

    pub fn tenant_id_for_record(
        self,
        tenant_id: Option<&str>,
    ) -> Result<Option<Uuid>, OutboxStorageError> {
        let parsed = tenant_id.map(parse_tenant_id).transpose()?;
        if !self.permits_record(parsed) {
            return Err(OutboxStorageError::Conflict(
                "record tenant does not match the adapter's authorized tenant".into(),
            ));
        }
        Ok(parsed)
    }
}

pub(crate) fn parse_tenant_id(value: &str) -> Result<Uuid, OutboxStorageError> {
    let parsed = Uuid::parse_str(value).map_err(|_| {
        OutboxStorageError::Conflict("tenant_id must be a valid UUID for SQL persistence".into())
    })?;
    if parsed.is_nil() {
        return Err(OutboxStorageError::Conflict(
            "the nil UUID is reserved for platform-scope uniqueness and cannot be a tenant_id"
                .into(),
        ));
    }
    Ok(parsed)
}

pub(crate) fn db_numeric(value: u64, field: &str) -> Result<i64, OutboxStorageError> {
    i64::try_from(value).map_err(|_| {
        OutboxStorageError::Conflict(format!("{field} exceeds the durable SQL integer range"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tenant_scope_is_fixed_and_rejects_cross_tenant_filters() {
        let tenant = Uuid::now_v7();
        let other = Uuid::now_v7();
        let scope = OutboxAccessScope::Tenant(tenant);

        assert_eq!(scope.tenant_filter(None).unwrap(), Some(tenant));
        assert_eq!(
            scope.tenant_filter(Some(&tenant.to_string())).unwrap(),
            Some(tenant)
        );
        assert!(scope.tenant_filter(Some(&other.to_string())).is_err());
        assert!(scope.tenant_id_for_record(None).is_err());
        assert!(scope
            .tenant_id_for_record(Some(&other.to_string()))
            .is_err());
        assert_eq!(
            scope
                .tenant_id_for_record(Some(&tenant.to_string()))
                .unwrap(),
            Some(tenant)
        );
    }

    #[test]
    fn nil_uuid_is_reserved_for_platform_scope() {
        assert!(parse_tenant_id(&Uuid::nil().to_string()).is_err());
        assert!(OutboxAccessScope::Tenant(Uuid::nil())
            .tenant_filter(None)
            .is_err());
        assert_eq!(
            OutboxAccessScope::Platform.tenant_filter(None).unwrap(),
            None
        );
    }
}
