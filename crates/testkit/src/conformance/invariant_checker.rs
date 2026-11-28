use kernel::identity::TenantId;

pub struct InvariantChecker;

impl InvariantChecker {
    pub fn assert_tenant_isolation(
        requesting_tenant: &TenantId,
        queried_record_tenant: &TenantId,
    ) -> Result<(), String> {
        if requesting_tenant == queried_record_tenant {
            Ok(())
        } else {
            Err(format!(
                "Tenant isolation invariant violated: requester {} accessed record of {}",
                requesting_tenant, queried_record_tenant
            ))
        }
    }
}
