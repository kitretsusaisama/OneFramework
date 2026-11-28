use adapters::storage::streaming_blob::{InMemoryStreamingBlobStore, StreamingBlobStore};

#[tokio::test]
async fn test_streaming_multipart_upload_and_read_range() {
    let store = InMemoryStreamingBlobStore::new();
    let key = "tenants/t_1/invoices/inv_2026_001.pdf";

    let upload_id = store
        .initiate_upload(key)
        .await
        .expect("Initiate upload failed");

    let chunk1 = b"PDF-HEADER-DATA-STREAM-PART-1-";
    let chunk2 = b"BILLING-LINE-ITEMS-PART-2-";
    let chunk3 = b"EOF-DIGITAL-SIGNATURE-PART-3";

    // Upload parts out of order to verify sorting/reassembly
    store.upload_part(&upload_id, 2, chunk2).await.unwrap();
    store.upload_part(&upload_id, 1, chunk1).await.unwrap();
    store.upload_part(&upload_id, 3, chunk3).await.unwrap();

    let total_size = store
        .complete_upload(&upload_id)
        .await
        .expect("Complete upload failed");
    assert_eq!(total_size, chunk1.len() + chunk2.len() + chunk3.len());

    // Verify range read
    let mut expected_full = Vec::new();
    expected_full.extend_from_slice(chunk1);
    expected_full.extend_from_slice(chunk2);
    expected_full.extend_from_slice(chunk3);

    let range_data = store.read_range(key, 0, 10).await.unwrap();
    assert_eq!(range_data, &expected_full[0..10]);

    let middle_range = store.read_range(key, 10, 20).await.unwrap();
    assert_eq!(middle_range, &expected_full[10..30]);
}

#[tokio::test]
async fn test_streaming_upload_abort() {
    let store = InMemoryStreamingBlobStore::new();
    let key = "abandoned.tmp";

    let upload_id = store.initiate_upload(key).await.unwrap();
    store.upload_part(&upload_id, 1, b"partial").await.unwrap();

    store.abort_upload(&upload_id).await.unwrap();

    let err = store.complete_upload(&upload_id).await.unwrap_err();
    assert!(err.message.contains("not found"));
    assert_eq!(store.object_count(), 0);
}
