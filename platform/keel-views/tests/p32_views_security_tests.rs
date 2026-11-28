//! P3.2 Verification Suite:
//! - Context-sensitive output escaping (HTML body, attributes, URLs, and JS/script blocks).
//! - Protocol sanitizer blocking `javascript:`, `data:`, `vbscript:` schemes.
//! - Tenant-partitioned compiled AST cache isolation preventing cross-tenant leakage.

use keel_views::engine::ViewsConfig;
use keel_views::{attr_escape, html_escape, js_escape, url_escape, ViewsEngine};
use serde_json::json;
use std::fs;

#[test]
fn test_p32_context_sensitive_html_escaping() {
    let payload = "<script>alert('xss & \"attack\"')</script>";
    let escaped = html_escape(payload);
    assert_eq!(
        escaped,
        "&lt;script&gt;alert(&#39;xss &amp; &quot;attack&quot;&#39;)&lt;/script&gt;"
    );
}

#[test]
fn test_p32_context_sensitive_attr_escaping() {
    // Backtick and equals can break out of attributes in legacy/unquoted HTML
    let payload = "value` onmouseover=alert(1) `";
    let escaped = attr_escape(payload);
    assert!(escaped.contains("&#96;"));
    assert!(escaped.contains("&#61;"));
    assert!(!escaped.contains('`'));
}

#[test]
fn test_p32_context_sensitive_url_escaping_and_protocol_filtering() {
    // Dangerous protocols must be blocked
    assert_eq!(url_escape("javascript:alert(1)"), "#blocked");
    assert_eq!(url_escape("  JAVASCRIPT:alert(1) "), "#blocked");
    assert_eq!(url_escape("data:text/html;base64,PHNjcmlwdD4="), "#blocked");
    assert_eq!(url_escape("vbscript:MsgBox(1)"), "#blocked");

    // Evasion attempts with control characters must be blocked
    assert_eq!(url_escape("java\0script:alert(1)"), "#blocked");
    assert_eq!(url_escape("java\tscript:alert(1)"), "#blocked");
    assert_eq!(url_escape("java\nscript:alert(1)"), "#blocked");

    // Legitimate URLs must be preserved and HTML-escaped
    assert_eq!(
        url_escape("/dashboard?user=1&ref=home"),
        "/dashboard?user=1&amp;ref=home"
    );
    assert_eq!(
        url_escape("https://kelson.dev/docs?search=mvc"),
        "https://kelson.dev/docs?search=mvc"
    );
}

#[test]
fn test_p32_context_sensitive_js_escaping() {
    // Prevent </script> tag breakout XSS inside inline script blocks
    let breakout = "</script><script>alert('breakout')</script>";
    let escaped = js_escape(breakout);
    assert!(
        escaped.contains("<\\/script"),
        "Must escape closing script tag"
    );
    assert!(!escaped.contains("</script>"));

    // Line terminators u2028/u2029 which break JS string literals must be escaped
    let unicode_line = "string\u{2028}with\u{2029}separators";
    let js_escaped = js_escape(unicode_line);
    assert!(js_escaped.contains("\\u2028"));
    assert!(js_escaped.contains("\\u2029"));
}

#[test]
fn test_p32_filter_pipeline_context_escapers() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let tmp = std::env::temp_dir().join(format!("kelson_views_test_{nanos}"));
    let views_dir = tmp.join("resources").join("views");
    fs::create_dir_all(&views_dir).unwrap();

    let template_source = r#"
<div class="user-card" data-attr="{{ hostile_attr | attr }}">
    <a href="{{ profile_url | url }}">Profile</a>
    <script>
        const state = "{{ js_payload | js }}";
    </script>
</div>
"#;
    fs::write(views_dir.join("profile.html"), template_source).unwrap();

    let config = ViewsConfig {
        paths: vec![views_dir],
        cache_dir: None,
        ..Default::default()
    };
    let engine = ViewsEngine::new(config);

    let ctx = json!({
        "hostile_attr": "quoted\" and `backtick` onfocus=alert(1)",
        "profile_url": "javascript:alert('xss')",
        "js_payload": "valid\"; </script><script>alert(1); //",
    });

    let rendered = engine.render("profile", ctx).unwrap();

    // Verify attribute escaping
    assert!(rendered.contains("&#96;backtick&#96;"));
    assert!(rendered.contains("&#61;"));

    // Verify URL scheme blocking
    assert!(rendered.contains("href=\"#blocked\""));

    // Verify JS breakout escaping
    assert!(rendered.contains("<\\/script"));

    let _ = fs::remove_dir_all(tmp);
}

#[test]
fn test_p32_multi_tenant_template_cache_isolation() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let tmp = std::env::temp_dir().join(format!("kelson_cache_test_{nanos}"));
    let views_dir = tmp.join("resources").join("views");
    let cache_dir = tmp.join("storage").join("framework").join("views");
    fs::create_dir_all(&views_dir).unwrap();
    fs::create_dir_all(&cache_dir).unwrap();

    let template_content = "<h1>Clinic Portal: {{ clinic_name }}</h1>";
    fs::write(views_dir.join("portal.html"), template_content).unwrap();

    let config = ViewsConfig {
        paths: vec![views_dir],
        cache_dir: Some(cache_dir.clone()),
        ..Default::default()
    };
    let engine = ViewsEngine::new(config);

    // 1. Render under Tenant Alpha
    let ctx_alpha = json!({
        "_tenant": "tenant_clinic_alpha",
        "clinic_name": "Alpha Health",
    });
    let rendered_alpha = engine.render("portal", ctx_alpha).unwrap();
    assert!(rendered_alpha.contains("Alpha Health"));

    // 2. Render under Tenant Beta
    let ctx_beta = json!({
        "_tenant": "tenant_clinic_beta",
        "clinic_name": "Beta Medical",
    });
    let rendered_beta = engine.render("portal", ctx_beta).unwrap();
    assert!(rendered_beta.contains("Beta Medical"));

    // 3. Inspect cache directory: Must contain distinct cache entries for each tenant
    let cache_files: Vec<_> = fs::read_dir(&cache_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();

    assert_eq!(
        cache_files.len(),
        2,
        "Tenant Alpha and Tenant Beta must compile into distinct isolated cache entries"
    );

    let _ = fs::remove_dir_all(tmp);
}
