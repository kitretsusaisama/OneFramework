//! Tests for Lakehouse & Columnar Analytical Storage Integration (P17.12).

use adapters::data::{DataRecord, DataValue, LakehouseEngineAdapter, PartitionManifest};
use kernel::data::{DataSourceId, DatasetId};

#[test]
fn test_lakehouse_partition_pruning_and_columnar_scan() {
    let source_id = DataSourceId::new("lakehouse-delta-gold").unwrap();
    let adapter = LakehouseEngineAdapter::new(source_id);

    let manifest = PartitionManifest {
        dataset_id: DatasetId::new("analytics.sales").unwrap(),
        partitions: vec![
            "year=2026/month=10".to_string(),
            "year=2026/month=11".to_string(),
        ],
        snapshot_id: 1042,
        file_format: "parquet".to_string(),
    };
    adapter.set_manifest(manifest);

    let mut r1 = DataRecord::new();
    r1.insert("sale_id", DataValue::Int64(1));
    r1.insert("amount", DataValue::Float64(99.5));
    r1.insert("region", DataValue::String("EU".to_string()));

    let mut r2 = DataRecord::new();
    r2.insert("sale_id", DataValue::Int64(2));
    r2.insert("amount", DataValue::Float64(150.0));
    r2.insert("region", DataValue::String("US".to_string()));

    adapter.insert_record("year=2026/month=10", r1);
    adapter.insert_record("year=2026/month=11", r2);

    // Prune scan strictly to partition "year=2026/month=11" and project only ["sale_id", "amount"]
    let records = adapter.scan_partitions(
        &["year=2026/month=11".to_string()],
        &["sale_id".to_string(), "amount".to_string()],
    );

    assert_eq!(records.len(), 1);
    assert_eq!(records[0].get("sale_id"), Some(&DataValue::Int64(2)));
    assert_eq!(records[0].get("region"), None); // Column pruned
}
