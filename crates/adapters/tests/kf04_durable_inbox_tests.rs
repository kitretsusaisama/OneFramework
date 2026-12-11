//! Environment-gated KF-04 durable inbox integration tests.
//!
//! Configure EGHIL_TEST_POSTGRES_PLATFORM_URL and/or EGHIL_TEST_MYSQL_PLATFORM_URL
//! to a platform-role database with the KF-04 outbox + inbox + topic migrations applied.

#[cfg(feature = "postgres")]
mod postgres {
    use adapters::database::postgres::{PgInboxStorage, PgOutboxStorage, PgPoolOptions};
    use adapters::database::OutboxAccessScope;
    use platform_services::events::{ConsumerOutcome, InboxError, OutboxRecord};
    use serde_json::{json, Value};
    use sqlx::{Postgres, Transaction};
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use uuid::Uuid;

    type HandlerFuture<'a> =
        Pin<Box<dyn Future<Output = Result<Option<Value>, InboxError>> + Send + 'a>>;

    fn handler(
        outbox: PgOutboxStorage,
        key: String,
        calls: Arc<AtomicUsize>,
        fail_after_append: bool,
    ) -> impl for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> HandlerFuture<'a> + Send {
        move |tx| {
            let outbox = outbox.clone();
            let key = key.clone();
            let calls = Arc::clone(&calls);
            let future: HandlerFuture<'_> = Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                let record = OutboxRecord::new(
                    key,
                    None,
                    "kf04.inbox.effect",
                    json!({"committed": true}),
                    0,
                )
                .with_topic("kf04.integration.topic");
                outbox
                    .enqueue_batch_in_transaction(tx, vec![record])
                    .await
                    .map_err(|error| InboxError::Persistence(error.to_string()))?;
                if fail_after_append {
                    return Err(InboxError::HandlerFailed(
                        "injected failure after outbox append".into(),
                    ));
                }
                Ok(Some(json!({"accepted": true})))
            });
            future
        }
    }

    fn ordered_handler(
        calls: Arc<AtomicUsize>,
    ) -> impl for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> HandlerFuture<'a> + Send {
        move |_tx| {
            let calls = Arc::clone(&calls);
            let future: HandlerFuture<'_> = Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(Some(json!({"ordered": true})))
            });
            future
        }
    }

    async fn setup() -> Option<(sqlx::PgPool, PgInboxStorage, PgOutboxStorage)> {
        let url = std::env::var("EGHIL_TEST_POSTGRES_PLATFORM_URL").ok()?;
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect(&url)
            .await
            .unwrap();
        sqlx::query("SELECT id, topic FROM platform_outbox LIMIT 0")
            .execute(&pool)
            .await
            .expect("apply KF-04 outbox and topic migrations first");
        sqlx::query("SELECT event_id FROM platform_inbox LIMIT 0")
            .execute(&pool)
            .await
            .expect("apply KF-04 durable inbox migration first");
        sqlx::query("SELECT last_sequence FROM platform_inbox_aggregate_cursors LIMIT 0")
            .execute(&pool)
            .await
            .expect("apply KF13 ordered inbox migration first");
        let inbox = PgInboxStorage::new(pool.clone(), OutboxAccessScope::Platform).unwrap();
        let outbox = PgOutboxStorage::new(pool.clone(), OutboxAccessScope::Platform).unwrap();
        Some((pool, inbox, outbox))
    }

    #[tokio::test]
    async fn postgres_inbox_deduplicates_conflicts_and_rolls_back_effects_atomically() {
        let Some((pool, inbox, outbox)) = setup().await else {
            return;
        };
        let consumer = format!("kf04-pg-consumer-{}", Uuid::now_v7());
        let event_id = Uuid::now_v7();
        let calls = Arc::new(AtomicUsize::new(0));
        let first = inbox
            .execute_once(
                &consumer,
                None,
                event_id,
                "v1",
                br#"{"order":1}"#,
                handler(
                    outbox.clone(),
                    format!("kf04-pg-effect-{event_id}"),
                    Arc::clone(&calls),
                    false,
                ),
            )
            .await
            .unwrap();
        assert_eq!(first.0, ConsumerOutcome::Processed);
        assert_eq!(first.1, Some(json!({"accepted": true})));

        let duplicate_calls = Arc::new(AtomicUsize::new(0));
        let duplicate = inbox
            .execute_once(
                &consumer,
                None,
                event_id,
                "v1",
                br#"{"order":1}"#,
                handler(
                    outbox.clone(),
                    format!("kf04-pg-effect-duplicate-{event_id}"),
                    Arc::clone(&duplicate_calls),
                    false,
                ),
            )
            .await
            .unwrap();
        assert_eq!(duplicate.0, ConsumerOutcome::SkippedDuplicate);
        assert_eq!(duplicate.1, first.1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(duplicate_calls.load(Ordering::SeqCst), 0);

        let conflict = inbox
            .execute_once(
                &consumer,
                None,
                event_id,
                "v1",
                br#"{"order":2}"#,
                handler(
                    outbox.clone(),
                    format!("kf04-pg-conflict-{event_id}"),
                    Arc::new(AtomicUsize::new(0)),
                    false,
                ),
            )
            .await;
        assert!(matches!(
            conflict,
            Err(InboxError::ConflictingDuplicate { .. })
        ));

        let retry_event_id = Uuid::now_v7();
        let rollback_calls = Arc::new(AtomicUsize::new(0));
        let failed = inbox
            .execute_once(
                &consumer,
                None,
                retry_event_id,
                "v1",
                b"retry-payload",
                handler(
                    outbox.clone(),
                    format!("kf04-pg-rollback-{retry_event_id}"),
                    Arc::clone(&rollback_calls),
                    true,
                ),
            )
            .await;
        assert!(matches!(failed, Err(InboxError::HandlerFailed(_))));
        assert!(matches!(
            inbox
                .execute_once(
                    &consumer,
                    None,
                    retry_event_id,
                    "v1",
                    b"retry-payload",
                    handler(
                        outbox.clone(),
                        format!("kf04-pg-rollback-{retry_event_id}"),
                        Arc::clone(&rollback_calls),
                        false
                    ),
                )
                .await,
            Ok((ConsumerOutcome::Processed, _))
        ));
        assert_eq!(rollback_calls.load(Ordering::SeqCst), 2);

        sqlx::query("DELETE FROM platform_inbox WHERE consumer_id = $1")
            .bind(&consumer)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM platform_outbox WHERE idempotency_key LIKE $1")
            .bind(format!("kf04-pg-%{event_id}%"))
            .execute(&pool)
            .await
            .unwrap();
        let _ = pool.close().await;
    }

    #[tokio::test]
    async fn postgres_ordered_inbox_rejects_gaps_and_advances_only_committed_sequences() {
        let Some((pool, inbox, _outbox)) = setup().await else {
            return;
        };
        let consumer = format!("kf13-pg-ordered-{}", Uuid::now_v7());
        let aggregate_id = Uuid::now_v7().to_string();
        let calls = Arc::new(AtomicUsize::new(0));
        let first_event = Uuid::now_v7();
        let first = inbox
            .execute_once_ordered(
                &consumer,
                None,
                first_event,
                "orders.v1",
                br#"{"sequence":1}"#,
                "order",
                &aggregate_id,
                1,
                ordered_handler(Arc::clone(&calls)),
            )
            .await
            .unwrap();
        assert_eq!(first.0, ConsumerOutcome::Processed);

        let duplicate = inbox
            .execute_once_ordered(
                &consumer,
                None,
                first_event,
                "orders.v1",
                br#"{"sequence":1}"#,
                "order",
                &aggregate_id,
                1,
                ordered_handler(Arc::clone(&calls)),
            )
            .await
            .unwrap();
        assert_eq!(duplicate.0, ConsumerOutcome::SkippedDuplicate);
        let changed_identity = inbox
            .execute_once_ordered(
                &consumer,
                None,
                first_event,
                "orders.v1",
                br#"{"sequence":1}"#,
                "order",
                &aggregate_id,
                2,
                ordered_handler(Arc::clone(&calls)),
            )
            .await;
        assert!(matches!(
            changed_identity,
            Err(InboxError::ConflictingDuplicate { .. })
        ));

        let gap = inbox
            .execute_once_ordered(
                &consumer,
                None,
                Uuid::now_v7(),
                "orders.v1",
                br#"{"sequence":3}"#,
                "order",
                &aggregate_id,
                3,
                ordered_handler(Arc::clone(&calls)),
            )
            .await;
        assert!(matches!(
            gap,
            Err(InboxError::SequenceViolation {
                expected_sequence: 2,
                received_sequence: 3,
                ..
            })
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let second = inbox
            .execute_once_ordered(
                &consumer,
                None,
                Uuid::now_v7(),
                "orders.v1",
                br#"{"sequence":2}"#,
                "order",
                &aggregate_id,
                2,
                ordered_handler(Arc::clone(&calls)),
            )
            .await
            .unwrap();
        assert_eq!(second.0, ConsumerOutcome::Processed);
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        sqlx::query("DELETE FROM platform_inbox WHERE consumer_id = $1")
            .bind(&consumer)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM platform_inbox_aggregate_cursors WHERE consumer_id = $1")
            .bind(&consumer)
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
    }
}

#[cfg(feature = "mysql")]
mod mysql {
    use adapters::database::mysql::{MySqlInboxStorage, MySqlOutboxStorage, MySqlPoolOptions};
    use adapters::database::OutboxAccessScope;
    use platform_services::events::{ConsumerOutcome, InboxError, OutboxRecord};
    use serde_json::{json, Value};
    use sqlx::{MySql, Transaction};
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use uuid::Uuid;

    type HandlerFuture<'a> =
        Pin<Box<dyn Future<Output = Result<Option<Value>, InboxError>> + Send + 'a>>;

    fn handler(
        outbox: MySqlOutboxStorage,
        key: String,
        calls: Arc<AtomicUsize>,
        fail_after_append: bool,
    ) -> impl for<'a> FnOnce(&'a mut Transaction<'_, MySql>) -> HandlerFuture<'a> + Send {
        move |tx| {
            let outbox = outbox.clone();
            let key = key.clone();
            let calls = Arc::clone(&calls);
            let future: HandlerFuture<'_> = Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                let record = OutboxRecord::new(
                    key,
                    None,
                    "kf04.inbox.effect",
                    json!({"committed": true}),
                    0,
                )
                .with_topic("kf04.integration.topic");
                outbox
                    .enqueue_batch_in_transaction(tx, vec![record])
                    .await
                    .map_err(|error| InboxError::Persistence(error.to_string()))?;
                if fail_after_append {
                    return Err(InboxError::HandlerFailed(
                        "injected failure after outbox append".into(),
                    ));
                }
                Ok(Some(json!({"accepted": true})))
            });
            future
        }
    }

    fn ordered_handler(
        calls: Arc<AtomicUsize>,
    ) -> impl for<'a> FnOnce(&'a mut Transaction<'_, MySql>) -> HandlerFuture<'a> + Send {
        move |_tx| {
            let calls = Arc::clone(&calls);
            let future: HandlerFuture<'_> = Box::pin(async move {
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(Some(json!({"ordered": true})))
            });
            future
        }
    }

    async fn setup() -> Option<(sqlx::MySqlPool, MySqlInboxStorage, MySqlOutboxStorage)> {
        let url = std::env::var("EGHIL_TEST_MYSQL_PLATFORM_URL").ok()?;
        let pool = MySqlPoolOptions::new()
            .max_connections(8)
            .connect(&url)
            .await
            .unwrap();
        sqlx::query("SELECT id, topic FROM platform_outbox LIMIT 0")
            .execute(&pool)
            .await
            .expect("apply KF-04 outbox and topic migrations first");
        sqlx::query("SELECT event_id FROM platform_inbox LIMIT 0")
            .execute(&pool)
            .await
            .expect("apply KF-04 durable inbox migration first");
        sqlx::query("SELECT last_sequence FROM platform_inbox_aggregate_cursors LIMIT 0")
            .execute(&pool)
            .await
            .expect("apply KF13 ordered inbox migration first");
        let inbox = MySqlInboxStorage::new(pool.clone(), OutboxAccessScope::Platform).unwrap();
        let outbox = MySqlOutboxStorage::new(pool.clone(), OutboxAccessScope::Platform).unwrap();
        Some((pool, inbox, outbox))
    }

    #[tokio::test]
    async fn mysql_inbox_deduplicates_conflicts_and_rolls_back_effects_atomically() {
        let Some((pool, inbox, outbox)) = setup().await else {
            return;
        };
        let consumer = format!("kf04-my-consumer-{}", Uuid::now_v7());
        let event_id = Uuid::now_v7();
        let calls = Arc::new(AtomicUsize::new(0));
        let first = inbox
            .execute_once(
                &consumer,
                None,
                event_id,
                "v1",
                br#"{"order":1}"#,
                handler(
                    outbox.clone(),
                    format!("kf04-my-effect-{event_id}"),
                    Arc::clone(&calls),
                    false,
                ),
            )
            .await
            .unwrap();
        assert_eq!(first.0, ConsumerOutcome::Processed);

        let duplicate_calls = Arc::new(AtomicUsize::new(0));
        let duplicate = inbox
            .execute_once(
                &consumer,
                None,
                event_id,
                "v1",
                br#"{"order":1}"#,
                handler(
                    outbox.clone(),
                    format!("kf04-my-effect-duplicate-{event_id}"),
                    Arc::clone(&duplicate_calls),
                    false,
                ),
            )
            .await
            .unwrap();
        assert_eq!(duplicate.0, ConsumerOutcome::SkippedDuplicate);
        assert_eq!(duplicate.1, first.1);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(duplicate_calls.load(Ordering::SeqCst), 0);

        let conflict = inbox
            .execute_once(
                &consumer,
                None,
                event_id,
                "v1",
                br#"{"order":2}"#,
                handler(
                    outbox.clone(),
                    format!("kf04-my-conflict-{event_id}"),
                    Arc::new(AtomicUsize::new(0)),
                    false,
                ),
            )
            .await;
        assert!(matches!(
            conflict,
            Err(InboxError::ConflictingDuplicate { .. })
        ));

        let retry_event_id = Uuid::now_v7();
        let rollback_calls = Arc::new(AtomicUsize::new(0));
        let failed = inbox
            .execute_once(
                &consumer,
                None,
                retry_event_id,
                "v1",
                b"retry-payload",
                handler(
                    outbox.clone(),
                    format!("kf04-my-rollback-{retry_event_id}"),
                    Arc::clone(&rollback_calls),
                    true,
                ),
            )
            .await;
        assert!(matches!(failed, Err(InboxError::HandlerFailed(_))));
        assert!(matches!(
            inbox
                .execute_once(
                    &consumer,
                    None,
                    retry_event_id,
                    "v1",
                    b"retry-payload",
                    handler(
                        outbox.clone(),
                        format!("kf04-my-rollback-{retry_event_id}"),
                        Arc::clone(&rollback_calls),
                        false
                    ),
                )
                .await,
            Ok((ConsumerOutcome::Processed, _))
        ));
        assert_eq!(rollback_calls.load(Ordering::SeqCst), 2);

        sqlx::query("DELETE FROM platform_inbox WHERE consumer_id = ?")
            .bind(&consumer)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM platform_outbox WHERE idempotency_key LIKE ?")
            .bind(format!("kf04-my-%{event_id}%"))
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
    }

    #[tokio::test]
    async fn mysql_ordered_inbox_rejects_gaps_and_advances_only_committed_sequences() {
        let Some((pool, inbox, _outbox)) = setup().await else {
            return;
        };
        let consumer = format!("kf13-my-ordered-{}", Uuid::now_v7());
        let aggregate_id = Uuid::now_v7().to_string();
        let calls = Arc::new(AtomicUsize::new(0));
        let first_event = Uuid::now_v7();
        let first = inbox
            .execute_once_ordered(
                &consumer,
                None,
                first_event,
                "orders.v1",
                br#"{"sequence":1}"#,
                "order",
                &aggregate_id,
                1,
                ordered_handler(Arc::clone(&calls)),
            )
            .await
            .unwrap();
        assert_eq!(first.0, ConsumerOutcome::Processed);

        let duplicate = inbox
            .execute_once_ordered(
                &consumer,
                None,
                first_event,
                "orders.v1",
                br#"{"sequence":1}"#,
                "order",
                &aggregate_id,
                1,
                ordered_handler(Arc::clone(&calls)),
            )
            .await
            .unwrap();
        assert_eq!(duplicate.0, ConsumerOutcome::SkippedDuplicate);
        let changed_identity = inbox
            .execute_once_ordered(
                &consumer,
                None,
                first_event,
                "orders.v1",
                br#"{"sequence":1}"#,
                "order",
                &aggregate_id,
                2,
                ordered_handler(Arc::clone(&calls)),
            )
            .await;
        assert!(matches!(
            changed_identity,
            Err(InboxError::ConflictingDuplicate { .. })
        ));

        let gap = inbox
            .execute_once_ordered(
                &consumer,
                None,
                Uuid::now_v7(),
                "orders.v1",
                br#"{"sequence":3}"#,
                "order",
                &aggregate_id,
                3,
                ordered_handler(Arc::clone(&calls)),
            )
            .await;
        assert!(matches!(
            gap,
            Err(InboxError::SequenceViolation {
                expected_sequence: 2,
                received_sequence: 3,
                ..
            })
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let second = inbox
            .execute_once_ordered(
                &consumer,
                None,
                Uuid::now_v7(),
                "orders.v1",
                br#"{"sequence":2}"#,
                "order",
                &aggregate_id,
                2,
                ordered_handler(Arc::clone(&calls)),
            )
            .await
            .unwrap();
        assert_eq!(second.0, ConsumerOutcome::Processed);
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        sqlx::query("DELETE FROM platform_inbox WHERE consumer_id = ?")
            .bind(&consumer)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM platform_inbox_aggregate_cursors WHERE consumer_id = ?")
            .bind(&consumer)
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
    }
}
