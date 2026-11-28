//! End-to-end integration test demonstrating the reference SaaS application flow.
//!
//! Exercises:
//! - Container DI (singleton registration and resolution)
//! - RouteTable compilation and RadixRouter dispatch
//! - RFC-7807 typed validation rules
//! - Parameterized SQL building with automatic tenant isolation ($1 = tenant_id)

use adapters::database::{Model, OrderDirection, ParameterizedQueryBuilder, SqlParam};
use application::app::ApplicationBuilder;
use application::plan::RouteTable;
use application::validation::{Rules, Validate, ValidationError};
use runtime::routing::radix_router::RadixRouter;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct CreateInvoiceRequest {
    pub tenant_id: String,
    pub customer_email: String,
    pub amount_cents: i64,
}

impl Validate for CreateInvoiceRequest {
    fn validate(&self) -> Result<(), ValidationError> {
        let mut err = ValidationError::new();
        Rules::not_empty(&self.tenant_id, "tenant_id", &mut err);
        Rules::email(&self.customer_email, "customer_email", &mut err);
        Rules::range(self.amount_cents, 100, 10_000_000, "amount_cents", &mut err);
        err.into_result()
    }
}

pub struct InvoiceModel;
impl Model for InvoiceModel {
    type PrimaryKey = String;
    const TABLE_NAME: &'static str = "invoices";

    fn primary_key(&self) -> Self::PrimaryKey {
        "inv_default".to_string()
    }
}

pub struct BillingService {
    pub tax_rate_basis_points: u32,
}

#[tokio::test]
async fn test_reference_saas_end_to_end_flow() {
    // 1. Configure Application and RouteTable
    let mut routes = RouteTable::new();
    routes.add("POST", "/api/v1/invoices", "InvoiceController@create");
    routes.add("GET", "/api/v1/invoices/:id", "InvoiceController@show");

    let app = ApplicationBuilder::new("kelson-saas-core")
        .provide_singleton(BillingService {
            tax_rate_basis_points: 825, // 8.25%
        })
        .with_routes(routes)
        .build()
        .expect("App bootstrap failed");

    assert_eq!(app.name(), "kelson-saas-core");

    // 2. Validate incoming request
    let valid_req = CreateInvoiceRequest {
        tenant_id: "tenant_alpha".to_string(),
        customer_email: "billing@acme.org".to_string(),
        amount_cents: 25000,
    };
    assert!(valid_req.validate().is_ok());

    let invalid_req = CreateInvoiceRequest {
        tenant_id: "".to_string(),
        customer_email: "not-an-email".to_string(),
        amount_cents: 10,
    };
    let val_err = invalid_req.validate().unwrap_err();
    assert_eq!(val_err.violations.len(), 3);

    // 3. Compile routes into zero-allocation RadixRouter
    let mut router = RadixRouter::new();
    for route in &app.route_table().routes {
        router.insert(&route.method, &route.path, route.module.clone());
    }

    let route_match = router
        .lookup("GET", "/api/v1/invoices/inv_998877")
        .expect("Route match should succeed");
    assert_eq!(route_match.handler_id, "InvoiceController@show");
    assert_eq!(route_match.params.len(), 1);
    assert_eq!(route_match.params[0].key, "id");
    assert_eq!(route_match.params[0].value, "inv_998877");

    // 4. Resolve container singleton and build tenant-isolated query
    let billing = app
        .resolve::<BillingService>()
        .expect("Service should resolve");
    assert_eq!(billing.tax_rate_basis_points, 825);

    let invoice_id = route_match.params[0].value;
    let query = ParameterizedQueryBuilder::for_model::<InvoiceModel>()
        .select(&["id", "amount_cents"])
        .where_tenant(&valid_req.tenant_id)
        .where_eq("id", invoice_id)
        .order_by("created_at", OrderDirection::Desc)
        .build_select();

    assert_eq!(
        query.sql,
        "SELECT id, amount_cents FROM invoices WHERE tenant_id = $1 AND id = $2 ORDER BY created_at DESC"
    );
    assert_eq!(query.params.len(), 2);
    assert_eq!(
        query.params[0],
        SqlParam::String("tenant_alpha".to_string())
    );
    assert_eq!(query.params[1], SqlParam::String("inv_998877".to_string()));
}
