//! Tests for Data Fabric Observability & Prometheus Exposition (P17.17).

use platform_services::data::{DataTelemetryCollector, DataTelemetryRecord};

#[test]
fn test_data_telemetry_metrics_and_prometheus_export() {
    let mut collector = DataTelemetryCollector::new();

    collector.record_query(DataTelemetryRecord {
        query_id: "q-101".to_string(),
        tenant_id: "tenant-alpha".to_string(),
        duration_ms: 12,
        scanned_bytes: 4096,
        rows_processed: 100,
        spilled_bytes: 0,
        cache_hit: true,
    });

    collector.record_query(DataTelemetryRecord {
        query_id: "q-102".to_string(),
        tenant_id: "tenant-alpha".to_string(),
        duration_ms: 45,
        scanned_bytes: 8192,
        rows_processed: 500,
        spilled_bytes: 1024,
        cache_hit: false,
    });

    assert_eq!(collector.total_queries(), 2);
    assert_eq!(collector.total_scanned_bytes(), 12288);
    assert_eq!(collector.total_spilled_bytes(), 1024);
    assert_eq!(collector.cache_hit_ratio(), 0.5);

    let prom = collector.format_prometheus_metrics();
    assert!(prom.contains("kelson_data_queries_total 2"));
    assert!(prom.contains("kelson_data_scanned_bytes_total 12288"));
    assert!(prom.contains("kelson_data_spilled_bytes_total 1024"));
    assert!(prom.contains("kelson_data_cache_hit_ratio 0.5000"));
}
