//! Tests for Extension Configuration and Secret Redaction (P18.10).

use kernel::extension::ExtensionId;
use kernel::identity::TenantId;
use platform_services::extension::{ConfigValue, ExtensionConfigMediator, ExtensionConfigSpec};
use std::collections::{HashMap, HashSet};

#[test]
fn test_extension_config_redaction_and_tenant_scoping() {
    let mut mediator = ExtensionConfigMediator::new();
    let ext_id = ExtensionId::new("kelson.connectors.stripe").unwrap();
    let tenant = TenantId::new();

    let mut entries = HashMap::new();
    entries.insert(
        "endpoint".to_string(),
        ConfigValue::Text("https://api.stripe.com/v1".to_string()),
    );
    entries.insert(
        "api_key".to_string(),
        ConfigValue::Text("sk_live_secret123456789".to_string()),
    );
    entries.insert("timeout_secs".to_string(), ConfigValue::Number(30));

    let mut secret_keys = HashSet::new();
    secret_keys.insert("api_key".to_string());

    let spec = ExtensionConfigSpec {
        extension_id: ext_id.clone(),
        tenant_id: Some(tenant),
        entries,
        secret_keys,
    };

    mediator.set_config(spec);

    let view = mediator.get_redacted_view(&ext_id, Some(&tenant));
    assert_eq!(
        view.get("endpoint"),
        Some(&"https://api.stripe.com/v1".to_string())
    );
    assert_eq!(view.get("timeout_secs"), Some(&"30".to_string()));
    // Secret key must be strictly redacted
    assert_eq!(view.get("api_key"), Some(&"[REDACTED]".to_string()));
}
