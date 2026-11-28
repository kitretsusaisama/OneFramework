use kernel::identity::TenantId;
use std::collections::HashMap;
use testkit::fixtures::{AppTestHarness, TestResponse};

#[test]
fn test_laravel_style_fluent_test_response_assertions() {
    let mut headers = HashMap::new();
    headers.insert("Content-Type".to_string(), "application/json".to_string());
    headers.insert("X-Request-ID".to_string(), "req_abc123".to_string());

    let payload = serde_json::json!({
        "status": "success",
        "data": {
            "id": 42,
            "name": "Widget"
        }
    });

    let res = TestResponse::new(200, headers, payload.to_string().into_bytes());

    // Fluent assertion chain (directly equivalent to Laravel's $response->assertOk()->assertHeader()->assertJson())
    res.assert_ok()
        .assert_status(200)
        .assert_header("Content-Type", "application/json")
        .assert_header("X-Request-ID", "req_abc123")
        .assert_json(&payload);

    assert_eq!(res.json().unwrap()["data"]["id"], 42);
    assert!(res.text().contains("Widget"));
}

#[test]
fn test_in_process_app_harness_requests_and_tenant_boundary() {
    let tenant_id = TenantId::new();
    let app = AppTestHarness::new("e-commerce-api");

    // 1. Health check route
    app.get("/api/health")
        .assert_ok()
        .assert_json(&serde_json::json!({
            "status": "ok",
            "app": "e-commerce-api"
        }));

    // 2. Unauthenticated request to protected endpoint fails closed
    app.get("/api/protected").assert_forbidden();

    // 3. Authenticated request succeeds
    let auth_app = app.clone().with_auth("bearer_token_super_user");
    auth_app
        .get("/api/protected")
        .assert_ok()
        .assert_json(&serde_json::json!({
            "secret": "authorized_data"
        }));

    // 4. Request without tenant context is refused
    app.get("/api/v1/tenant").assert_forbidden();

    // 5. Request with verified tenant context succeeds
    let tenant_app = app.clone().with_active_tenant(tenant_id);
    tenant_app
        .get("/api/v1/tenant")
        .assert_ok()
        .assert_json(&serde_json::json!({
            "tenant_id": tenant_id.to_string(),
            "active": true
        }));

    // 6. POST request creates resource and asserts headers
    let order_payload = serde_json::json!({
        "customer": "Alice",
        "items": ["book", "coffee"]
    });

    let post_res = tenant_app.post_json("/api/v1/orders", &order_payload);
    post_res
        .assert_created()
        .assert_header("Content-Type", "application/json");

    assert_eq!(post_res.json().unwrap()["status"], "created");
    assert_eq!(post_res.json().unwrap()["order_id"], "ord_1001");
}
