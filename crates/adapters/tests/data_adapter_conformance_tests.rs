//! Conformance test suite for KELSON Data Access Adapters (P17.2).

use adapters::data::{
    DataAdapter, DataFilter, DataQuerySpec, DataRecord, DataValue, FilterOp, GraphStoreDataAdapter,
    ObjectStoreDataAdapter, PostgresDataAdapter, VectorStoreDataAdapter,
};
use kernel::data::{DataSourceId, DatasetId};

#[test]
fn test_postgres_adapter_conformance_and_pushdown() {
    let source_id = DataSourceId::new("pg-cluster-primary").unwrap();
    let adapter = PostgresDataAdapter::new(source_id);

    assert!(adapter.capabilities().supports_acid);
    assert!(adapter.capabilities().supports_predicate_pushdown);
    assert!(adapter.capabilities().supports_transactions);
    assert!(adapter.health_check().is_ok());

    let mut r1 = DataRecord::new();
    r1.insert("id", DataValue::Int64(1));
    r1.insert("amount", DataValue::Int64(100));
    r1.insert("status", DataValue::String("ACTIVE".to_string()));

    let mut r2 = DataRecord::new();
    r2.insert("id", DataValue::Int64(2));
    r2.insert("amount", DataValue::Int64(500));
    r2.insert("status", DataValue::String("CLOSED".to_string()));

    adapter.insert_record(r1);
    adapter.insert_record(r2);

    let dataset_id = DatasetId::new("finance.invoices").unwrap();
    let spec = DataQuerySpec::new(dataset_id)
        .with_filter(DataFilter {
            field: "amount".to_string(),
            op: FilterOp::Gt,
            value: DataValue::Int64(200),
        })
        .with_projections(vec!["id".to_string(), "amount".to_string()]);

    let result = adapter.execute_query(&spec).expect("query executes");
    assert_eq!(result.records.len(), 1);
    assert_eq!(result.records[0].get("id"), Some(&DataValue::Int64(2)));
    assert_eq!(result.records[0].get("status"), None); // Projected out
    assert!(result.pushdown_applied);
}

#[test]
fn test_object_store_adapter_conformance() {
    let source_id = DataSourceId::new("s3-lakehouse-bucket").unwrap();
    let adapter = ObjectStoreDataAdapter::new(source_id);

    assert!(!adapter.capabilities().supports_acid);
    assert!(adapter.capabilities().supports_streaming_reads);
    assert!(adapter.capabilities().supports_partition_pruning);
    assert!(adapter.health_check().is_ok());

    let mut r = DataRecord::new();
    r.insert(
        "path",
        DataValue::String("2026/11/logs.parquet".to_string()),
    );
    adapter.put_object(r);

    let dataset_id = DatasetId::new("logs.raw").unwrap();
    let spec = DataQuerySpec::new(dataset_id);
    let result = adapter.execute_query(&spec).unwrap();
    assert_eq!(result.records.len(), 1);
}

#[test]
fn test_vector_store_adapter_similarity_search() {
    let source_id = DataSourceId::new("pgvector-index").unwrap();
    let adapter = VectorStoreDataAdapter::new(source_id);

    assert!(adapter.capabilities().supports_vector_search);

    let mut m1 = DataRecord::new();
    m1.insert(
        "title",
        DataValue::String("Rust Async Architecture".to_string()),
    );
    adapter.insert_vector(vec![1.0, 0.0, 0.0], m1);

    let mut m2 = DataRecord::new();
    m2.insert("title", DataValue::String("Python ML Pipeline".to_string()));
    adapter.insert_vector(vec![0.0, 1.0, 0.0], m2);

    let top = adapter.search_similarity(&[0.9, 0.1, 0.0], 1);
    assert_eq!(top.len(), 1);
    assert_eq!(
        top[0].get("title"),
        Some(&DataValue::String("Rust Async Architecture".to_string()))
    );
}

#[test]
fn test_graph_store_adapter_traversal() {
    let source_id = DataSourceId::new("memgraph-org").unwrap();
    let adapter = GraphStoreDataAdapter::new(source_id);

    assert!(adapter.capabilities().supports_graph_traversal);

    let mut user = DataRecord::new();
    user.insert("name", DataValue::String("Alice".to_string()));
    let mut team = DataRecord::new();
    team.insert("name", DataValue::String("Core Platform".to_string()));

    adapter.insert_node("alice", user);
    adapter.insert_node("platform", team);
    adapter.insert_edge("alice", "MEMBER_OF", "platform");

    let neighbors = adapter.get_neighbors("alice", Some("MEMBER_OF"));
    assert_eq!(neighbors.len(), 1);
    assert_eq!(
        neighbors[0].get("name"),
        Some(&DataValue::String("Core Platform".to_string()))
    );
}
