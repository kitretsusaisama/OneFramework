use kernel::error::{code, AppError};
use kernel::identity::{PrincipalId, TenantId};
use runtime::request::{RequestContext, RequestPipeline};
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
struct CreateTenantUserDto {
    pub username: String,
    pub email: String,
    pub role: String,
}

// Test 1: Typed RFC-7807 schema validation via pipeline middleware
#[tokio::test]
async fn test_serving_pipeline_typed_validation_rfc7807() {
    let mut pipeline = RequestPipeline::new();

    pipeline.with_validation::<CreateTenantUserDto, _>(|dto| {
        if dto.username.trim().is_empty() {
            return Err(AppError::validation("Field 'username' cannot be empty"));
        }
        if !dto.email.contains('@') {
            return Err(AppError::validation("Field 'email' must contain '@'"));
        }
        if dto.role != "admin" && dto.role != "member" {
            return Err(AppError::validation(format!(
                "Invalid role '{}'; must be 'admin' or 'member'",
                dto.role
            )));
        }
        Ok(())
    });

    let tenant = TenantId(Uuid::new_v4());
    let principal = PrincipalId::new();
    let ctx = RequestContext::new(tenant, principal);

    // Case 1: Schema deserialization failure (missing email)
    let bad_schema_payload = json!({
        "username": "alex",
        "role": "admin"
    });
    let err = pipeline
        .execute(
            ctx.clone(),
            bad_schema_payload,
            |_c, p| async move { Ok(p) },
        )
        .await
        .expect_err("Should fail on missing field 'email'");
    assert_eq!(err.code, code::VALIDATION);
    assert!(err.message.contains("missing field `email`"));

    // Case 2: Business rule violation (invalid email format)
    let bad_rule_payload = json!({
        "username": "alex",
        "email": "not-an-email",
        "role": "admin"
    });
    let err2 = pipeline
        .execute(ctx.clone(), bad_rule_payload, |_c, p| async move { Ok(p) })
        .await
        .expect_err("Should fail on invalid email format");
    assert_eq!(err2.code, code::VALIDATION);
    assert!(err2.message.contains("Field 'email' must contain '@'"));

    // Case 3: Valid payload succeeds
    let valid_payload = json!({
        "username": "alex",
        "email": "alex@example.com",
        "role": "admin"
    });
    let result = pipeline
        .execute(ctx, valid_payload, |_c, p| async move { Ok(p) })
        .await
        .expect("Valid payload must succeed");
    assert_eq!(result["username"], "alex");
}

// Test 2: Multi-tenant boundary fail-closed check
#[tokio::test]
async fn test_serving_pipeline_tenant_boundary_fail_closed() {
    let mut pipeline = RequestPipeline::new();
    pipeline.with_tenant_boundary();

    // Nil tenant ID must fail closed
    let nil_tenant = TenantId(Uuid::nil());
    let ctx_nil = RequestContext::new(nil_tenant, PrincipalId::new());

    let err = pipeline
        .execute(ctx_nil, json!({"op": "test"}), |_c, p| async move { Ok(p) })
        .await
        .expect_err("Nil tenant must be rejected at boundary");

    assert_eq!(err.code, code::DENIED);
    assert!(err.message.contains("missing valid authenticated tenant"));

    // Valid authenticated tenant succeeds
    let valid_tenant = TenantId(Uuid::new_v4());
    let ctx_valid = RequestContext::new(valid_tenant, PrincipalId::new());

    let ok = pipeline
        .execute(
            ctx_valid,
            json!({"op": "test"}),
            |_c, p| async move { Ok(p) },
        )
        .await
        .expect("Valid tenant must be accepted");

    assert_eq!(ok["op"], "test");
}

// Test 3: Route capability enforcement at operation boundary
#[tokio::test]
async fn test_serving_pipeline_capability_enforcement() {
    let mut pipeline = RequestPipeline::new();
    pipeline.with_capability_boundary("billing.manage");

    let tenant = TenantId(Uuid::new_v4());
    let principal = PrincipalId::new();

    // Principal without capability fails closed
    let ctx_unauthorized = RequestContext::new(tenant.clone(), principal.clone());
    let err = pipeline
        .execute(
            ctx_unauthorized,
            json!({"amount": 100}),
            |_c, p| async move { Ok(p) },
        )
        .await
        .expect_err("Should deny request without capability");

    assert_eq!(err.code, code::DENIED);
    assert!(err.message.contains("billing.manage"));

    // Principal with capability succeeds
    let ctx_authorized = RequestContext::new(tenant, principal).with_capability("billing.manage");
    let ok = pipeline
        .execute(ctx_authorized, json!({"amount": 100}), |_c, p| async move {
            Ok(p)
        })
        .await
        .expect("Authorized request must pass");

    assert_eq!(ok["amount"], 100);
}
