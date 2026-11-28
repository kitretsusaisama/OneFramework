use application::sdk::{KelsonClient, SdkConfig, SdkError};
use kernel::identity::TenantId;

#[tokio::test]
async fn test_sdk_tenant_scoped_invocation_and_retry() {
    let tenant_id = TenantId::new();
    let config = SdkConfig::new("https://kelson.local")
        .with_api_key("sk_test_valid_key_12345");

    let client = KelsonClient::new(config);
    assert!(client.health_check().is_ok());

    let tenant_client = client.with_tenant(tenant_id);
    assert_eq!(tenant_client.tenant_id(), &tenant_id);

    // 1. Successful execution
    let payload = serde_json::json!({ "query": "SELECT count(*) FROM orders" });
    let res = tenant_client
        .execute_operation("orders.count", payload.clone())
        .await
        .unwrap();

    assert_eq!(res["status"], "success");
    assert_eq!(res["operation"], "orders.count");
    assert_eq!(res["tenant_id"], tenant_id.to_string());
    assert_eq!(res["data"], payload);

    // 2. Prohibit empty operation name
    let err = tenant_client
        .execute_operation("   ", payload)
        .await
        .unwrap_err();
    assert!(matches!(err, SdkError::InvalidRequest { .. }));

    // 3. Revoked key authentication failure
    let revoked_config = SdkConfig::new("https://kelson.local").with_api_key("revoked_key");
    let revoked_client = KelsonClient::new(revoked_config);
    let revoked_tenant_client = revoked_client.with_tenant(tenant_id);

    let auth_err = revoked_tenant_client
        .execute_operation("orders.count", serde_json::json!({}))
        .await
        .unwrap_err();
    assert!(matches!(auth_err, SdkError::AuthenticationFailed { .. }));
}
