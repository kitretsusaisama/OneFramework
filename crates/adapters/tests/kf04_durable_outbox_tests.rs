//! Live database qualification for the KF-04 durable storage ports.
//!
//! Set EGHIL_TEST_POSTGRES_PLATFORM_URL / EGHIL_TEST_MYSQL_PLATFORM_URL to a
//! migrated platform-role database to execute the corresponding test. Without
//! the environment variable, that database test is skipped by returning early.

#[cfg(feature = "postgres")]
mod postgres {
    use adapters::database::postgres::{PgOutboxStorage, PgPoolOptions};
    use adapters::database::OutboxAccessScope;
    use platform_services::events::{
        DeliveryStatus, OutboxRecord, OutboxStorage, OutboxStorageError,
    };
    use serde_json::json;
    use std::time::Duration;
    use uuid::Uuid;

    async fn setup() -> Option<(sqlx::PgPool, PgOutboxStorage)> {
        let url = std::env::var("EGHIL_TEST_POSTGRES_PLATFORM_URL").ok()?;
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect(&url)
            .await
            .unwrap();
        sqlx::query("SELECT id, topic FROM platform_outbox LIMIT 0")
            .execute(&pool)
            .await
            .expect(
                "apply the KF-04 outbox plus 20261121000003_kf04_outbox_topic migrations first",
            );
        let store = PgOutboxStorage::new(pool.clone(), OutboxAccessScope::Platform).unwrap();
        Some((pool, store))
    }

    #[tokio::test]
    async fn postgres_durable_claim_order_expiry_and_transaction_rollback() {
        let Some((pool, store)) = setup().await else {
            return;
        };
        let key = format!("kf04-pg-{}", Uuid::now_v7());
        let first = OutboxRecord::new(format!("{key}-1"), None, "kf04.test", json!({"n": 1}), 1)
            .with_aggregate("TestAggregate", key.clone(), 1, 1);
        let first_id = first.id;
        let second = OutboxRecord::new(format!("{key}-2"), None, "kf04.test", json!({"n": 2}), 1)
            .with_aggregate("TestAggregate", key.clone(), 2, 2);
        let second_id = second.id;
        store
            .enqueue_batch_atomic(vec![first, second])
            .await
            .unwrap();

        let claimed = store
            .claim_batch("kf04-pg-worker", 50, 10, None, 0)
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1, "sequence 2 must be blocked by sequence 1");
        assert_eq!(claimed[0].id, first_id);
        assert_eq!(claimed[0].delivery_status, DeliveryStatus::Leased);
        let stale_token = claimed[0].lease_token.unwrap();
        tokio::time::sleep(Duration::from_millis(80)).await;
        let stale = store
            .mark_published_fenced(first_id, "kf04-pg-worker", stale_token, u64::MAX)
            .await;
        assert!(matches!(
            stale,
            Err(OutboxStorageError::FencedWorker { .. })
        ));

        let reclaimed = store
            .claim_batch("kf04-pg-worker-2", 5_000, 10, None, 0)
            .await
            .unwrap();
        assert_eq!(reclaimed.len(), 1);
        assert_eq!(reclaimed[0].id, first_id);
        store
            .mark_published_fenced(
                first_id,
                "kf04-pg-worker-2",
                reclaimed[0].lease_token.unwrap(),
                0,
            )
            .await
            .unwrap();
        let next = store
            .claim_batch("kf04-pg-worker-3", 5_000, 10, None, 0)
            .await
            .unwrap();
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, second_id);
        store
            .mark_published_fenced(
                second_id,
                "kf04-pg-worker-3",
                next[0].lease_token.unwrap(),
                0,
            )
            .await
            .unwrap();

        let rolled_back =
            OutboxRecord::new(format!("{key}-rollback"), None, "kf04.test", json!({}), 1);
        let rolled_back_id = rolled_back.id;
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("CREATE TEMP TABLE IF NOT EXISTS kf04_domain_tx_probe (id uuid PRIMARY KEY)")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("INSERT INTO kf04_domain_tx_probe (id) VALUES ($1)")
            .bind(rolled_back_id)
            .execute(&mut *tx)
            .await
            .unwrap();
        store
            .enqueue_batch_in_transaction(&mut tx, vec![rolled_back])
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        let missing = store.get_record(rolled_back_id).await;
        assert!(matches!(missing, Err(OutboxStorageError::NotFound(_))));

        sqlx::query("DELETE FROM platform_outbox WHERE id = ANY($1)")
            .bind(vec![first_id, second_id])
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn postgres_tenant_scope_isolation_and_concurrent_claims() {
        let Some((pool, platform_store)) = setup().await else {
            return;
        };
        let tenant_a = Uuid::now_v7();
        let tenant_b = Uuid::now_v7();
        let unscoped_tenant_record = OutboxRecord::new(
            format!("kf04-pg-unscoped-{}", Uuid::now_v7()),
            Some(tenant_a.to_string()),
            "kf04.test",
            json!({}),
            1,
        );
        let mut unscoped_platform_tx = pool.begin().await.unwrap();
        let unscoped_result = platform_store
            .enqueue_batch_in_transaction(&mut unscoped_platform_tx, vec![unscoped_tenant_record])
            .await;
        assert!(matches!(
            unscoped_result,
            Err(OutboxStorageError::Conflict(_))
        ));
        unscoped_platform_tx.rollback().await.unwrap();
        sqlx::query("INSERT INTO tenants (id, slug, name) VALUES ($1, $2, $3), ($4, $5, $6)")
            .bind(tenant_a)
            .bind(format!("kf04-a-{tenant_a}"))
            .bind("KF04 tenant A")
            .bind(tenant_b)
            .bind(format!("kf04-b-{tenant_b}"))
            .bind("KF04 tenant B")
            .execute(&pool)
            .await
            .unwrap();

        let store_a =
            PgOutboxStorage::new(pool.clone(), OutboxAccessScope::Tenant(tenant_a)).unwrap();
        let store_b =
            PgOutboxStorage::new(pool.clone(), OutboxAccessScope::Tenant(tenant_b)).unwrap();
        let key = format!("kf04-pg-tenant-key-{}", Uuid::now_v7());
        let records: Vec<_> = (0..6)
            .map(|index| {
                OutboxRecord::new(
                    format!("{key}-{index}"),
                    Some(tenant_a.to_string()),
                    "kf04.test",
                    json!({"index": index}),
                    1,
                )
            })
            .collect();
        let expected_ids: std::collections::HashSet<_> =
            records.iter().map(|record| record.id).collect();
        store_a.enqueue_batch_atomic(records).await.unwrap();
        let same_tenant_duplicate = OutboxRecord::new(
            format!("{key}-0"),
            Some(tenant_a.to_string()),
            "kf04.test",
            json!({"duplicate_in_same_tenant": true}),
            1,
        );
        assert!(matches!(
            store_a.enqueue_record(same_tenant_duplicate).await,
            Err(OutboxStorageError::DuplicateEvent(_))
        ));
        let cross_tenant_duplicate = OutboxRecord::new(
            format!("{key}-0"),
            Some(tenant_b.to_string()),
            "kf04.test",
            json!({"other_tenant": true}),
            1,
        );
        let cross_tenant_duplicate_id = cross_tenant_duplicate.id;
        store_b
            .enqueue_record(cross_tenant_duplicate)
            .await
            .unwrap();
        assert!(matches!(
            store_a.get_record(cross_tenant_duplicate_id).await,
            Err(OutboxStorageError::NotFound(_))
        ));

        let cross_tenant = store_b
            .get_record(*expected_ids.iter().next().unwrap())
            .await;
        assert!(matches!(cross_tenant, Err(OutboxStorageError::NotFound(_))));
        let wrong_filter = store_a
            .claim_batch(
                "kf04-pg-scope-check",
                5_000,
                1,
                Some(&tenant_b.to_string()),
                0,
            )
            .await;
        assert!(matches!(wrong_filter, Err(OutboxStorageError::Conflict(_))));

        let left = store_a.clone();
        let right = store_a.clone();
        let (left_claim, right_claim) = tokio::join!(
            left.claim_batch("kf04-pg-concurrent-a", 5_000, 3, None, 0),
            right.claim_batch("kf04-pg-concurrent-b", 5_000, 3, None, 0),
        );
        let left_claim = left_claim.unwrap();
        let right_claim = right_claim.unwrap();
        let left_ids: std::collections::HashSet<_> =
            left_claim.iter().map(|record| record.id).collect();
        let right_ids: std::collections::HashSet<_> =
            right_claim.iter().map(|record| record.id).collect();
        assert_eq!(left_ids.len(), 3);
        assert_eq!(right_ids.len(), 3);
        assert!(
            left_ids.is_disjoint(&right_ids),
            "concurrent workers must never own the same row"
        );
        assert_eq!(
            left_ids
                .union(&right_ids)
                .copied()
                .collect::<std::collections::HashSet<_>>(),
            expected_ids
        );

        let explicitly_scoped = OutboxRecord::new(
            format!("{key}-canonical-scoped"),
            Some(tenant_a.to_string()),
            "kf04.test",
            json!({}),
            1,
        );
        let scoped_id = explicitly_scoped.id;
        let mut canonical_tx = pool.begin().await.unwrap();
        let _: String = sqlx::query_scalar("SELECT set_config('kelson.tenant_id', $1, true)")
            .bind(tenant_a.to_string())
            .fetch_one(&mut *canonical_tx)
            .await
            .unwrap();
        platform_store
            .enqueue_batch_in_transaction_scoped(
                &mut canonical_tx,
                vec![explicitly_scoped],
                Some(tenant_a),
            )
            .await
            .unwrap();
        canonical_tx.commit().await.unwrap();
        assert!(platform_store.get_record(scoped_id).await.is_ok());

        // A caller-owned tenant transaction must establish authority before domain writes;
        // the outbox append may validate it but must not retrofit authority afterwards.
        let missing_context = OutboxRecord::new(
            format!("{key}-missing-context"),
            Some(tenant_a.to_string()),
            "kf04.test",
            json!({"must_fail": true}),
            1,
        );
        let mut unscoped_tx = pool.begin().await.unwrap();
        let missing_context_result = store_a
            .enqueue_batch_in_transaction(&mut unscoped_tx, vec![missing_context])
            .await;
        assert!(matches!(
            missing_context_result,
            Err(OutboxStorageError::Conflict(_))
        ));
        unscoped_tx.rollback().await.unwrap();

        let conflicting_context_record = OutboxRecord::new(
            format!("{key}-conflicting-context"),
            Some(tenant_a.to_string()),
            "kf04.test",
            json!({"must_fail": true}),
            1,
        );
        let mut conflicting_tx = pool.begin().await.unwrap();
        let _: String = sqlx::query_scalar("SELECT set_config('kelson.tenant_id', $1, true)")
            .bind(tenant_b.to_string())
            .fetch_one(&mut *conflicting_tx)
            .await
            .unwrap();
        let conflicting_context_result = store_a
            .enqueue_batch_in_transaction(&mut conflicting_tx, vec![conflicting_context_record])
            .await;
        assert!(matches!(
            conflicting_context_result,
            Err(OutboxStorageError::Conflict(_))
        ));
        conflicting_tx.rollback().await.unwrap();

        let authorized = OutboxRecord::new(
            format!("{key}-authorized-domain-transaction"),
            Some(tenant_a.to_string()),
            "kf04.test",
            json!({"tenant_context": "pre-established"}),
            1,
        );
        let mut authorized_tx = pool.begin().await.unwrap();
        let _: String = sqlx::query_scalar("SELECT set_config('kelson.tenant_id', $1, true)")
            .bind(tenant_a.to_string())
            .fetch_one(&mut *authorized_tx)
            .await
            .unwrap();
        store_a
            .enqueue_batch_in_transaction(&mut authorized_tx, vec![authorized])
            .await
            .unwrap();
        authorized_tx.commit().await.unwrap();

        sqlx::query("DELETE FROM tenants WHERE id IN ($1, $2)")
            .bind(tenant_a)
            .bind(tenant_b)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn postgres_caller_transaction_savepoint_prevents_outbox_prefix_commit() {
        let Some((pool, store)) = setup().await else {
            return;
        };
        let key = format!("kf04-pg-savepoint-{}", Uuid::now_v7());
        let existing = OutboxRecord::new(key.clone(), None, "kf04.test", json!({}), 1);
        store.enqueue_record(existing).await.unwrap();

        let prefix = OutboxRecord::new(format!("{key}-prefix"), None, "kf04.test", json!({}), 1);
        let prefix_id = prefix.id;
        let duplicate = OutboxRecord::new(
            key.clone(),
            None,
            "kf04.test",
            json!({"duplicate": true}),
            1,
        );
        let mut tx = pool.begin().await.unwrap();
        let error = store
            .enqueue_batch_in_transaction(&mut tx, vec![prefix, duplicate])
            .await;
        assert!(matches!(error, Err(OutboxStorageError::DuplicateEvent(_))));
        // Deliberately commit the caller transaction after catching the append error.
        tx.commit().await.unwrap();
        assert!(matches!(
            store.get_record(prefix_id).await,
            Err(OutboxStorageError::NotFound(_))
        ));

        sqlx::query("DELETE FROM platform_outbox WHERE idempotency_key = $1")
            .bind(key)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn postgres_duplicate_idempotency_is_rejected_without_batch_prefix() {
        let Some((pool, store)) = setup().await else {
            return;
        };
        let key = format!("kf04-pg-dupe-{}", Uuid::now_v7());
        let existing = OutboxRecord::new(key.clone(), None, "kf04.test", json!({}), 1);
        store.enqueue_record(existing).await.unwrap();
        let prefix = OutboxRecord::new(format!("{key}-prefix"), None, "kf04.test", json!({}), 1);
        let prefix_id = prefix.id;
        let duplicate =
            OutboxRecord::new(key.clone(), None, "kf04.test", json!({"changed": true}), 1);
        let result = store.enqueue_batch_atomic(vec![prefix, duplicate]).await;
        assert!(matches!(result, Err(OutboxStorageError::DuplicateEvent(_))));
        assert!(matches!(
            store.get_record(prefix_id).await,
            Err(OutboxStorageError::NotFound(_))
        ));
        sqlx::query("DELETE FROM platform_outbox WHERE idempotency_key = $1")
            .bind(key)
            .execute(&pool)
            .await
            .unwrap();
    }
}

#[cfg(feature = "mysql")]
mod mysql {
    use adapters::database::mysql::{MySqlOutboxStorage, MySqlPoolOptions};
    use adapters::database::OutboxAccessScope;
    use platform_services::events::{
        DeliveryStatus, OutboxRecord, OutboxStorage, OutboxStorageError,
    };
    use serde_json::json;
    use std::time::Duration;
    use uuid::Uuid;

    async fn setup() -> Option<(sqlx::MySqlPool, MySqlOutboxStorage)> {
        let url = std::env::var("EGHIL_TEST_MYSQL_PLATFORM_URL").ok()?;
        let pool = MySqlPoolOptions::new()
            .max_connections(4)
            .connect(&url)
            .await
            .unwrap();
        sqlx::query("SELECT id, topic FROM platform_outbox LIMIT 0")
            .execute(&pool)
            .await
            .expect(
                "apply the KF-04 outbox plus 20261121000003_kf04_outbox_topic migrations first",
            );
        let store = MySqlOutboxStorage::new(pool.clone(), OutboxAccessScope::Platform).unwrap();
        Some((pool, store))
    }

    #[tokio::test]
    async fn mysql_durable_claim_order_expiry_and_transaction_rollback() {
        let Some((pool, store)) = setup().await else {
            return;
        };
        let key = format!("kf04-my-{}", Uuid::now_v7());
        let first = OutboxRecord::new(format!("{key}-1"), None, "kf04.test", json!({"n": 1}), 1)
            .with_aggregate("TestAggregate", key.clone(), 1, 1);
        let first_id = first.id;
        let second = OutboxRecord::new(format!("{key}-2"), None, "kf04.test", json!({"n": 2}), 1)
            .with_aggregate("TestAggregate", key.clone(), 2, 2);
        let second_id = second.id;
        store
            .enqueue_batch_atomic(vec![first, second])
            .await
            .unwrap();

        let claimed = store
            .claim_batch("kf04-my-worker", 50, 10, None, 0)
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1, "sequence 2 must be blocked by sequence 1");
        assert_eq!(claimed[0].id, first_id);
        assert_eq!(claimed[0].delivery_status, DeliveryStatus::Leased);
        let stale_token = claimed[0].lease_token.unwrap();
        tokio::time::sleep(Duration::from_millis(80)).await;
        let stale = store
            .mark_published_fenced(first_id, "kf04-my-worker", stale_token, u64::MAX)
            .await;
        assert!(matches!(
            stale,
            Err(OutboxStorageError::FencedWorker { .. })
        ));

        let reclaimed = store
            .claim_batch("kf04-my-worker-2", 5_000, 10, None, 0)
            .await
            .unwrap();
        assert_eq!(reclaimed.len(), 1);
        assert_eq!(reclaimed[0].id, first_id);
        store
            .mark_published_fenced(
                first_id,
                "kf04-my-worker-2",
                reclaimed[0].lease_token.unwrap(),
                0,
            )
            .await
            .unwrap();
        let next = store
            .claim_batch("kf04-my-worker-3", 5_000, 10, None, 0)
            .await
            .unwrap();
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].id, second_id);
        store
            .mark_published_fenced(
                second_id,
                "kf04-my-worker-3",
                next[0].lease_token.unwrap(),
                0,
            )
            .await
            .unwrap();

        let rolled_back =
            OutboxRecord::new(format!("{key}-rollback"), None, "kf04.test", json!({}), 1);
        let rolled_back_id = rolled_back.id;
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(
            "CREATE TEMPORARY TABLE IF NOT EXISTS kf04_domain_tx_probe (id BINARY(16) PRIMARY KEY)",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query("INSERT INTO kf04_domain_tx_probe (id) VALUES (?)")
            .bind(rolled_back_id)
            .execute(&mut *tx)
            .await
            .unwrap();
        store
            .enqueue_batch_in_transaction(&mut tx, vec![rolled_back])
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        let missing = store.get_record(rolled_back_id).await;
        assert!(matches!(missing, Err(OutboxStorageError::NotFound(_))));

        sqlx::query("DELETE FROM platform_outbox WHERE id IN (?, ?)")
            .bind(first_id)
            .bind(second_id)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn mysql_tenant_scope_isolation_and_concurrent_claims() {
        let Some((pool, platform_store)) = setup().await else {
            return;
        };
        let tenant_a = Uuid::now_v7();
        let tenant_b = Uuid::now_v7();
        let unscoped_tenant_record = OutboxRecord::new(
            format!("kf04-my-unscoped-{}", Uuid::now_v7()),
            Some(tenant_a.to_string()),
            "kf04.test",
            json!({}),
            1,
        );
        let mut unscoped_platform_tx = pool.begin().await.unwrap();
        let unscoped_result = platform_store
            .enqueue_batch_in_transaction(&mut unscoped_platform_tx, vec![unscoped_tenant_record])
            .await;
        assert!(matches!(
            unscoped_result,
            Err(OutboxStorageError::Conflict(_))
        ));
        unscoped_platform_tx.rollback().await.unwrap();
        sqlx::query("INSERT INTO tenants (id, slug, name) VALUES (?, ?, ?), (?, ?, ?)")
            .bind(tenant_a)
            .bind(format!("kf04-a-{tenant_a}"))
            .bind("KF04 tenant A")
            .bind(tenant_b)
            .bind(format!("kf04-b-{tenant_b}"))
            .bind("KF04 tenant B")
            .execute(&pool)
            .await
            .unwrap();

        let store_a =
            MySqlOutboxStorage::new(pool.clone(), OutboxAccessScope::Tenant(tenant_a)).unwrap();
        let store_b =
            MySqlOutboxStorage::new(pool.clone(), OutboxAccessScope::Tenant(tenant_b)).unwrap();
        let key = format!("kf04-my-tenant-key-{}", Uuid::now_v7());
        let records: Vec<_> = (0..6)
            .map(|index| {
                OutboxRecord::new(
                    format!("{key}-{index}"),
                    Some(tenant_a.to_string()),
                    "kf04.test",
                    json!({"index": index}),
                    1,
                )
            })
            .collect();
        let expected_ids: std::collections::HashSet<_> =
            records.iter().map(|record| record.id).collect();
        store_a.enqueue_batch_atomic(records).await.unwrap();
        let same_tenant_duplicate = OutboxRecord::new(
            format!("{key}-0"),
            Some(tenant_a.to_string()),
            "kf04.test",
            json!({"duplicate_in_same_tenant": true}),
            1,
        );
        assert!(matches!(
            store_a.enqueue_record(same_tenant_duplicate).await,
            Err(OutboxStorageError::DuplicateEvent(_))
        ));
        let cross_tenant_duplicate = OutboxRecord::new(
            format!("{key}-0"),
            Some(tenant_b.to_string()),
            "kf04.test",
            json!({"other_tenant": true}),
            1,
        );
        let cross_tenant_duplicate_id = cross_tenant_duplicate.id;
        store_b
            .enqueue_record(cross_tenant_duplicate)
            .await
            .unwrap();
        assert!(matches!(
            store_a.get_record(cross_tenant_duplicate_id).await,
            Err(OutboxStorageError::NotFound(_))
        ));

        let cross_tenant = store_b
            .get_record(*expected_ids.iter().next().unwrap())
            .await;
        assert!(matches!(cross_tenant, Err(OutboxStorageError::NotFound(_))));
        let wrong_filter = store_a
            .claim_batch(
                "kf04-my-scope-check",
                5_000,
                1,
                Some(&tenant_b.to_string()),
                0,
            )
            .await;
        assert!(matches!(wrong_filter, Err(OutboxStorageError::Conflict(_))));

        let left = store_a.clone();
        let right = store_a.clone();
        let (left_claim, right_claim) = tokio::join!(
            left.claim_batch("kf04-my-concurrent-a", 5_000, 3, None, 0),
            right.claim_batch("kf04-my-concurrent-b", 5_000, 3, None, 0),
        );
        let left_claim = left_claim.unwrap();
        let right_claim = right_claim.unwrap();
        let left_ids: std::collections::HashSet<_> =
            left_claim.iter().map(|record| record.id).collect();
        let right_ids: std::collections::HashSet<_> =
            right_claim.iter().map(|record| record.id).collect();
        assert_eq!(left_ids.len(), 3);
        assert_eq!(right_ids.len(), 3);
        assert!(
            left_ids.is_disjoint(&right_ids),
            "concurrent workers must never own the same row"
        );
        assert_eq!(
            left_ids
                .union(&right_ids)
                .copied()
                .collect::<std::collections::HashSet<_>>(),
            expected_ids
        );

        let explicitly_scoped = OutboxRecord::new(
            format!("kf04-my-canonical-scoped-{}", Uuid::now_v7()),
            Some(tenant_a.to_string()),
            "kf04.test",
            json!({}),
            1,
        );
        let scoped_id = explicitly_scoped.id;
        let mut canonical_tx = pool.begin().await.unwrap();
        platform_store
            .enqueue_batch_in_transaction_scoped(
                &mut canonical_tx,
                vec![explicitly_scoped],
                Some(tenant_a),
            )
            .await
            .unwrap();
        canonical_tx.commit().await.unwrap();
        assert!(platform_store.get_record(scoped_id).await.is_ok());

        sqlx::query("DELETE FROM tenants WHERE id IN (?, ?)")
            .bind(tenant_a)
            .bind(tenant_b)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn mysql_caller_transaction_savepoint_prevents_outbox_prefix_commit() {
        let Some((pool, store)) = setup().await else {
            return;
        };
        let key = format!("kf04-my-savepoint-{}", Uuid::now_v7());
        let existing = OutboxRecord::new(key.clone(), None, "kf04.test", json!({}), 1);
        store.enqueue_record(existing).await.unwrap();

        let prefix = OutboxRecord::new(format!("{key}-prefix"), None, "kf04.test", json!({}), 1);
        let prefix_id = prefix.id;
        let duplicate = OutboxRecord::new(
            key.clone(),
            None,
            "kf04.test",
            json!({"duplicate": true}),
            1,
        );
        let mut tx = pool.begin().await.unwrap();
        let error = store
            .enqueue_batch_in_transaction(&mut tx, vec![prefix, duplicate])
            .await;
        assert!(matches!(error, Err(OutboxStorageError::DuplicateEvent(_))));
        // Deliberately commit the caller transaction after catching the append error.
        tx.commit().await.unwrap();
        assert!(matches!(
            store.get_record(prefix_id).await,
            Err(OutboxStorageError::NotFound(_))
        ));

        sqlx::query("DELETE FROM platform_outbox WHERE idempotency_key = ?")
            .bind(key)
            .execute(&pool)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn mysql_duplicate_idempotency_is_rejected_without_batch_prefix() {
        let Some((pool, store)) = setup().await else {
            return;
        };
        let key = format!("kf04-my-dupe-{}", Uuid::now_v7());
        let existing = OutboxRecord::new(key.clone(), None, "kf04.test", json!({}), 1);
        store.enqueue_record(existing).await.unwrap();
        let prefix = OutboxRecord::new(format!("{key}-prefix"), None, "kf04.test", json!({}), 1);
        let prefix_id = prefix.id;
        let duplicate =
            OutboxRecord::new(key.clone(), None, "kf04.test", json!({"changed": true}), 1);
        let result = store.enqueue_batch_atomic(vec![prefix, duplicate]).await;
        assert!(matches!(result, Err(OutboxStorageError::DuplicateEvent(_))));
        assert!(matches!(
            store.get_record(prefix_id).await,
            Err(OutboxStorageError::NotFound(_))
        ));
        sqlx::query("DELETE FROM platform_outbox WHERE idempotency_key = ?")
            .bind(key)
            .execute(&pool)
            .await
            .unwrap();
    }
}
