use adapters::database::InMemoryTransaction;
use kernel::error::AppError;
use platform_services::persistence::{Transaction, UnitOfWork};

#[tokio::test]
async fn test_in_memory_transaction_lifecycle() {
    let tx = Box::new(InMemoryTransaction::new());
    assert!(!tx.is_committed());
    assert!(!tx.is_rolled_back());

    let res = tx.commit().await;
    assert!(res.is_ok());

    // Test rollback lifecycle
    let tx_rollback = Box::new(InMemoryTransaction::new());
    let res_rb = tx_rollback.rollback().await;
    assert!(res_rb.is_ok());
}

#[tokio::test]
async fn test_savepoint_creation_and_rollback() {
    let mut tx = InMemoryTransaction::new();

    tx.create_savepoint("sp1").await.unwrap();
    tx.create_savepoint("sp2").await.unwrap();
    tx.create_savepoint("sp3").await.unwrap();

    let sps = tx.active_savepoints().await;
    assert_eq!(sps, vec!["sp1", "sp2", "sp3"]);

    // Rollback to sp2 should truncate sp3 while preserving sp1 and sp2
    tx.rollback_to_savepoint("sp2").await.unwrap();
    let sps_after = tx.active_savepoints().await;
    assert_eq!(sps_after, vec!["sp1", "sp2"]);

    // Release sp1
    tx.release_savepoint("sp1").await.unwrap();
    let sps_final = tx.active_savepoints().await;
    assert_eq!(sps_final, vec!["sp2"]);
}

#[tokio::test]
async fn test_savepoint_conflict_on_duplicate_name() {
    let mut tx = InMemoryTransaction::new();
    tx.create_savepoint("alpha").await.unwrap();

    let err = tx.create_savepoint("alpha").await.unwrap_err();
    assert!(err.to_string().contains("already exists"));
}

#[tokio::test]
async fn test_unit_of_work_commit_and_rollback() {
    let tx_ok = Box::new(InMemoryTransaction::new());
    let ok_val: Result<i32, AppError> =
        UnitOfWork::execute_transaction(tx_ok, || async { Ok(42) }).await;
    assert_eq!(ok_val.unwrap(), 42);

    let tx_err = Box::new(InMemoryTransaction::new());
    let err_val: Result<i32, AppError> = UnitOfWork::execute_transaction(tx_err, || async {
        Err(AppError::validation("Operation failed inside unit of work"))
    })
    .await;
    assert!(err_val.is_err());
}
