use adapters::database::{InMemoryMigrationRunner, MigrationRunner, MigrationScript};

#[tokio::test]
async fn test_migration_runner_ordered_apply() {
    let runner = InMemoryMigrationRunner::new();

    let m1 = MigrationScript::new(
        20261114000001,
        "create_users",
        "CREATE TABLE users (id BIGINT PRIMARY KEY);",
        "DROP TABLE users;",
    );
    let m2 = MigrationScript::new(
        20261114000002,
        "create_posts",
        "CREATE TABLE posts (id BIGINT PRIMARY KEY);",
        "DROP TABLE posts;",
    );

    runner.apply_migration(&m1).await.unwrap();
    runner.apply_migration(&m2).await.unwrap();

    let versions = runner.applied_versions().await.unwrap();
    assert_eq!(versions, vec![20261114000001, 20261114000002]);
}

#[tokio::test]
async fn test_migration_runner_duplicate_apply_conflict() {
    let runner = InMemoryMigrationRunner::new();
    let m = MigrationScript::new(
        20261114000001,
        "create_orders",
        "CREATE TABLE orders (id BIGINT PRIMARY KEY);",
        "DROP TABLE orders;",
    );

    runner.apply_migration(&m).await.unwrap();
    let err = runner.apply_migration(&m).await.unwrap_err();
    assert!(err.to_string().contains("already applied"));
}

#[tokio::test]
async fn test_migration_runner_revert() {
    let runner = InMemoryMigrationRunner::new();
    let m = MigrationScript::new(
        20261114000001,
        "create_items",
        "CREATE TABLE items (id BIGINT PRIMARY KEY);",
        "DROP TABLE items;",
    );

    // Revert before apply should fail
    let err = runner.revert_migration(&m).await.unwrap_err();
    assert!(err.to_string().contains("has not been applied"));

    // Apply then revert
    runner.apply_migration(&m).await.unwrap();
    assert_eq!(
        runner.applied_versions().await.unwrap(),
        vec![20261114000001]
    );

    runner.revert_migration(&m).await.unwrap();
    assert!(runner.applied_versions().await.unwrap().is_empty());
}

#[tokio::test]
async fn test_migration_concurrency_lock() {
    let runner = InMemoryMigrationRunner::new();
    assert!(!runner.is_locked().await);

    // Acquire lock
    runner.acquire_lock().await.unwrap();
    assert!(runner.is_locked().await);

    // Second acquisition should fail with conflict
    let err = runner.acquire_lock().await.unwrap_err();
    assert!(err.to_string().contains("currently held"));

    // Release lock
    runner.release_lock().await.unwrap();
    assert!(!runner.is_locked().await);

    // Re-acquisition succeeds
    assert!(runner.acquire_lock().await.is_ok());
}
