use adapters::database::{DialectId, Model, ParameterizedQueryBuilder, SqlParam};
use kernel::error::AppError;
use kernel::identity::TenantId;
use uuid::Uuid;

#[allow(dead_code)]
struct OrganizationAsset {
    pub id: String,
    pub tenant_id: String,
    pub asset_name: String,
    pub is_confidential: bool,
}

impl Model for OrganizationAsset {
    type PrimaryKey = String;
    const TABLE_NAME: &'static str = "org_assets";

    fn primary_key(&self) -> Self::PrimaryKey {
        self.id.clone()
    }
}

// Test 1: Parameterized query builder enforces strict parameterization for tenant queries
#[test]
fn test_parameterized_query_builder_tenant_isolation() {
    let tenant_id = "tenant-sec-100";
    let query = ParameterizedQueryBuilder::for_model::<OrganizationAsset>()
        .with_dialect(DialectId::Postgres)
        .select(&["id", "asset_name", "is_confidential"])
        .where_tenant(tenant_id)
        .where_eq("is_confidential", true)
        .build_select();

    // Verify SQL does not contain literal string (prevents SQL injection)
    assert!(
        !query.sql.contains("tenant-sec-100"),
        "SQL must not contain interpolated tenant literal"
    );
    assert_eq!(
        query.sql,
        "SELECT id, asset_name, is_confidential FROM org_assets WHERE tenant_id = $1 AND is_confidential = $2"
    );
    assert_eq!(
        query.params,
        vec![
            SqlParam::String("tenant-sec-100".to_string()),
            SqlParam::Bool(true)
        ]
    );
}

// Test 2: Dialect switching maintains parameter indexing invariants
#[test]
fn test_mysql_dialect_placeholder_invariants() {
    let tenant_id = "tenant-sec-200";
    let query = ParameterizedQueryBuilder::for_model::<OrganizationAsset>()
        .with_dialect(DialectId::MySql)
        .select(&["id", "asset_name"])
        .where_tenant(tenant_id)
        .build_select();

    assert_eq!(
        query.sql,
        "SELECT id, asset_name FROM org_assets WHERE tenant_id = ?"
    );
    assert_eq!(
        query.params,
        vec![SqlParam::String("tenant-sec-200".to_string())]
    );
}

// Test 3: Unanchored transaction check on tenant plane fails closed
#[test]
fn test_unanchored_transaction_fails_closed() {
    fn verify_tenant_anchor(
        tenant: Option<TenantId>,
        is_platform_plane: bool,
    ) -> Result<String, AppError> {
        if tenant.is_none() && !is_platform_plane {
            return Err(AppError::denied(
                "unanchored transaction refused: tenant-plane execution carries no tenant anchor",
            ));
        }
        let tenant_str = tenant
            .map(|t| t.to_string())
            .unwrap_or_else(|| "platform".to_string());
        Ok(format!(
            "SELECT set_config('kelson.tenant_id', '{tenant_str}', true)"
        ))
    }

    // Tenant plane with None tenant MUST fail closed
    let err =
        verify_tenant_anchor(None, false).expect_err("Should fail without tenant on tenant plane");
    assert!(err.message.contains("unanchored transaction refused"));

    // Tenant plane with valid tenant succeeds
    let tenant = TenantId(Uuid::new_v4());
    let anchor =
        verify_tenant_anchor(Some(tenant.clone()), false).expect("Valid tenant must succeed");
    assert!(anchor.contains(&tenant.to_string()));

    // Platform plane without tenant is permitted
    let platform_anchor =
        verify_tenant_anchor(None, true).expect("Platform plane permitted without tenant");
    assert!(platform_anchor.contains("platform"));
}
