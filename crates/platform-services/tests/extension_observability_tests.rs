//! Tests for Extension Observability and Prometheus Exposition (P18.14).

use platform_services::extension::{ExtensionTelemetryCollector, ExtensionTelemetryRecord};

#[test]
fn test_extension_telemetry_metrics_and_prometheus_export() {
    let mut collector = ExtensionTelemetryCollector::new();

    collector.record_invocation(ExtensionTelemetryRecord {
        extension_id: "kelson.auth.saml".to_string(),
        tenant_id: "tenant-alpha".to_string(),
        duration_ms: 15,
        fuel_consumed: 120_000,
        host_calls_count: 5,
        host_calls_rejected: 0,
    });

    collector.record_invocation(ExtensionTelemetryRecord {
        extension_id: "kelson.connectors.salesforce".to_string(),
        tenant_id: "tenant-alpha".to_string(),
        duration_ms: 40,
        fuel_consumed: 350_000,
        host_calls_count: 10,
        host_calls_rejected: 2, // 2 unauthorized calls rejected!
    });

    assert_eq!(collector.total_invocations(), 2);
    assert_eq!(collector.total_fuel_consumed(), 470_000);
    assert_eq!(collector.total_rejections(), 2);

    let prom = collector.format_prometheus_metrics();
    assert!(prom.contains("kelson_extension_invocations_total 2"));
    assert!(prom.contains("kelson_extension_fuel_consumed_total 470000"));
    assert!(prom.contains("kelson_extension_host_call_rejections_total 2"));
}
