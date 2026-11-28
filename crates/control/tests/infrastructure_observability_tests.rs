use control::infrastructure::InfrastructureTelemetryCollector;

#[test]
fn test_infrastructure_telemetry_and_prometheus_exposition() {
    let collector = InfrastructureTelemetryCollector::new();

    collector.set_active_hosts(128);
    collector.set_active_workloads(1024);
    collector.increment_drift_events(3);
    collector.increment_drift_events(2); // total 5

    let exposition = collector.render_prometheus_exposition();

    assert!(exposition.contains("kelson_infra_active_hosts 128"));
    assert!(exposition.contains("kelson_infra_active_workloads 1024"));
    assert!(exposition.contains("kelson_infra_drift_count 5"));
    assert!(exposition.contains("# TYPE kelson_infra_active_hosts gauge"));
    assert!(exposition.contains("# TYPE kelson_infra_drift_count counter"));
}
