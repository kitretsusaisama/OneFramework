//! Tests for Streaming CDC Ingestion and Materialization (P17.13).

use kernel::data::{DataValue, DatasetId};
use platform_services::data::{CdcEvent, CdcOperation, IncrementalMaterializer};
use std::collections::BTreeMap;

#[test]
fn test_incremental_materialization_and_deduplication() {
    let mut materializer = IncrementalMaterializer::new();
    let dataset = DatasetId::new("cdc.users").unwrap();

    let mut payload = BTreeMap::new();
    payload.insert(
        "username".to_string(),
        DataValue::String("alice".to_string()),
    );

    let e1 = CdcEvent {
        sequence_id: 1,
        dataset_id: dataset.clone(),
        op: CdcOperation::Insert,
        primary_key: "user-1".to_string(),
        payload: payload.clone(),
        timestamp_epoch_s: 100,
    };

    assert!(materializer.process_event(e1).is_ok());
    assert_eq!(materializer.high_watermark(), 1);
    assert_eq!(materializer.row_count(), 1);

    // Replay of obsolete/duplicate sequence 1 must be skipped idempotently
    let mut duplicate = payload.clone();
    duplicate.insert(
        "username".to_string(),
        DataValue::String("stale_alice".to_string()),
    );
    let e1_dup = CdcEvent {
        sequence_id: 1,
        dataset_id: dataset.clone(),
        op: CdcOperation::Update,
        primary_key: "user-1".to_string(),
        payload: duplicate,
        timestamp_epoch_s: 90,
    };
    assert!(materializer.process_event(e1_dup).is_ok());
    assert_eq!(
        materializer.get_record("user-1").unwrap().get("username"),
        Some(&DataValue::String("alice".to_string()))
    );

    // Sequence 2: Update username
    let mut updated = payload.clone();
    updated.insert(
        "username".to_string(),
        DataValue::String("alice_v2".to_string()),
    );
    let e2 = CdcEvent {
        sequence_id: 2,
        dataset_id: dataset.clone(),
        op: CdcOperation::Update,
        primary_key: "user-1".to_string(),
        payload: updated,
        timestamp_epoch_s: 110,
    };
    assert!(materializer.process_event(e2).is_ok());
    assert_eq!(materializer.high_watermark(), 2);
    assert_eq!(
        materializer.get_record("user-1").unwrap().get("username"),
        Some(&DataValue::String("alice_v2".to_string()))
    );

    // Sequence 3: Delete
    let e3 = CdcEvent {
        sequence_id: 3,
        dataset_id: dataset,
        op: CdcOperation::Delete,
        primary_key: "user-1".to_string(),
        payload: BTreeMap::new(),
        timestamp_epoch_s: 120,
    };
    assert!(materializer.process_event(e3).is_ok());
    assert_eq!(materializer.row_count(), 0);
}
