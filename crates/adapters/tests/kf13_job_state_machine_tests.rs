//! Environment-gated KF13 job state-machine integration tests.
//!
//! Configure EGHIL_TEST_POSTGRES_PLATFORM_URL and/or EGHIL_TEST_MYSQL_PLATFORM_URL
//! against databases with the complete job queue migration set applied.
//! These tests exercise the database clock, generation fencing, lease reclaim,
//! attempt exhaustion and terminal transitions; they do not replace the full
//! multi-process crash-injection qualification matrix.

use eghil_jobs::{build_from_def, JobDef, JobStatus};
use serde_json::json;
use time::{Duration, OffsetDateTime};

fn build_job(queue: &str, max_attempts: u32, timeout_secs: u64) -> eghil_jobs::DurableJob {
    let mut definition = JobDef::new(format!("kf13.integration.{}", uuid::Uuid::now_v7()));
    definition.queue = queue.to_owned();
    definition.max_attempts = max_attempts;
    definition.timeout_secs = timeout_secs;
    build_from_def(
        &definition,
        json!({"case":"kf13-state-machine"}),
        OffsetDateTime::now_utc(),
    )
}

#[cfg(feature = "postgres")]
mod postgres {
    use super::*;
    use adapters::database::postgres::{PgJobStore, PgPoolOptions};
    use eghil_jobs::{JobStore, JobStoreAdmin};

    async fn setup() -> Option<(sqlx::PgPool, PgJobStore)> {
        let url = std::env::var("EGHIL_TEST_POSTGRES_PLATFORM_URL").ok()?;
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect(&url)
            .await
            .unwrap();
        sqlx::query("SELECT id, claim_generation, lease_expires_at FROM jobs_queue LIMIT 0")
            .execute(&pool)
            .await
            .expect("apply the durable job lease and claim-generation migrations first");
        Some((pool.clone(), PgJobStore::new(pool)))
    }

    #[tokio::test]
    async fn postgres_claim_state_machine_reclaims_with_new_fence_and_dead_letters_exhaustion() {
        let Some((pool, store)) = setup().await else {
            return;
        };
        let queue = format!("kf13-pg-{}", uuid::Uuid::now_v7());
        let job = build_job(&queue, 2, 900);
        let id = job.id;
        store.enqueue(job).unwrap();

        let first = store
            .claim_from_queue("kf13-worker-a", &queue)
            .unwrap()
            .unwrap();
        assert_eq!(first.id, id);
        assert_eq!(first.status, JobStatus::Running);
        assert_eq!(first.attempt, 1);
        assert_eq!(first.claim_generation, 1);
        assert_eq!(first.claimed_by.as_deref(), Some("kf13-worker-a"));
        let renewed = store
            .renew_claim(id, first.claim_generation, "kf13-worker-a", 60)
            .unwrap();
        assert!(renewed <= first.deadline);

        sqlx::query("UPDATE jobs_queue SET lease_expires_at = clock_timestamp() - interval '1 second' WHERE id = $1")
            .bind(id).execute(&pool).await.unwrap();
        let second = store
            .claim_from_queue("kf13-worker-b", &queue)
            .unwrap()
            .unwrap();
        assert_eq!(second.id, id);
        assert_eq!(second.attempt, 2);
        assert_eq!(second.claim_generation, 2);
        assert_eq!(second.claimed_by.as_deref(), Some("kf13-worker-b"));
        assert!(store
            .complete_claim(id, first.claim_generation, "kf13-worker-a")
            .is_err());
        assert!(store
            .renew_claim(id, first.claim_generation, "kf13-worker-a", 60)
            .is_err());
        assert!(store
            .fail_claim(
                id,
                first.claim_generation,
                "kf13-worker-a",
                "stale worker failure"
            )
            .is_err());
        store
            .complete_claim(id, second.claim_generation, "kf13-worker-b")
            .unwrap();
        assert_eq!(store.get(id).unwrap().unwrap().status, JobStatus::Succeeded);

        let exhausted_queue = format!("kf13-pg-exhausted-{}", uuid::Uuid::now_v7());
        let exhausted_job = build_job(&exhausted_queue, 1, 900);
        let exhausted_id = exhausted_job.id;
        store.enqueue(exhausted_job).unwrap();
        let abandoned = store
            .claim_from_queue("kf13-worker-c", &exhausted_queue)
            .unwrap()
            .unwrap();
        sqlx::query("UPDATE jobs_queue SET lease_expires_at = clock_timestamp() - interval '1 second' WHERE id = $1")
            .bind(exhausted_id).execute(&pool).await.unwrap();
        assert!(store
            .claim_from_queue("kf13-worker-d", &exhausted_queue)
            .unwrap()
            .is_none());
        assert_eq!(
            store.get(exhausted_id).unwrap().unwrap().status,
            JobStatus::Dead
        );
        assert!(store
            .complete_claim(exhausted_id, abandoned.claim_generation, "kf13-worker-c")
            .is_err());

        let deadline_queue = format!("kf13-pg-deadline-{}", uuid::Uuid::now_v7());
        let mut expired_job = build_job(&deadline_queue, 2, 900);
        let expired_id = expired_job.id;
        expired_job.deadline = OffsetDateTime::now_utc() - Duration::seconds(1);
        store.enqueue(expired_job).unwrap();
        assert!(store
            .claim_from_queue("kf13-worker-e", &deadline_queue)
            .unwrap()
            .is_none());
        assert_eq!(
            store.get(expired_id).unwrap().unwrap().status,
            JobStatus::Dead
        );

        // Retry transitions return to pending without accepting a stale generation.
        let retry_queue = format!("kf13-pg-retry-{}", uuid::Uuid::now_v7());
        let retry_job = build_job(&retry_queue, 3, 900);
        let retry_id = retry_job.id;
        store.enqueue(retry_job.clone()).unwrap();
        assert!(
            store.enqueue(retry_job).is_err(),
            "duplicate job identities must conflict"
        );
        let retry_claim = store
            .claim_from_queue("kf13-worker-r", &retry_queue)
            .unwrap()
            .unwrap();
        assert_eq!(
            store
                .fail_claim(
                    retry_id,
                    retry_claim.claim_generation,
                    "kf13-worker-r",
                    "transient failure"
                )
                .unwrap(),
            JobStatus::Pending
        );
        assert_eq!(
            store.get(retry_id).unwrap().unwrap().status,
            JobStatus::Pending
        );

        // Fenced defer does not consume retry budget; it only moves availability.
        let defer_queue = format!("kf13-pg-defer-{}", uuid::Uuid::now_v7());
        let defer_job = build_job(&defer_queue, 3, 900);
        let defer_id = defer_job.id;
        store.enqueue(defer_job).unwrap();
        let defer_claim = store
            .claim_from_queue("kf13-worker-d", &defer_queue)
            .unwrap()
            .unwrap();
        store
            .defer_claim(
                defer_id,
                defer_claim.claim_generation,
                "kf13-worker-d",
                OffsetDateTime::now_utc() + Duration::seconds(60),
            )
            .unwrap();
        assert_eq!(store.get(defer_id).unwrap().unwrap().attempt, 0);
        assert_eq!(
            store.get(defer_id).unwrap().unwrap().status,
            JobStatus::Pending
        );
        assert!(store
            .claim_from_queue("kf13-worker-d2", &defer_queue)
            .unwrap()
            .is_none());

        // Cancellation of running work requires its exact live claim fence.
        let cancel_queue = format!("kf13-pg-cancel-{}", uuid::Uuid::now_v7());
        let cancel_job = build_job(&cancel_queue, 3, 900);
        let cancel_id = cancel_job.id;
        store.enqueue(cancel_job).unwrap();
        let cancel_claim = store
            .claim_from_queue("kf13-worker-c", &cancel_queue)
            .unwrap()
            .unwrap();
        assert!(store
            .kill_claim(
                cancel_id,
                cancel_claim.claim_generation.saturating_add(1),
                "kf13-worker-c",
                "stale cancellation"
            )
            .is_err());
        store
            .kill_claim(
                cancel_id,
                cancel_claim.claim_generation,
                "kf13-worker-c",
                "operator cancellation",
            )
            .unwrap();
        assert_eq!(
            store.get(cancel_id).unwrap().unwrap().status,
            JobStatus::Dead
        );

        sqlx::query("DELETE FROM jobs_queue WHERE id = ANY($1)")
            .bind(vec![
                id,
                exhausted_id,
                expired_id,
                retry_id,
                defer_id,
                cancel_id,
            ])
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
    }
}

#[cfg(feature = "mysql")]
mod mysql {
    use super::*;
    use adapters::database::mysql::{MySqlJobStore, MySqlPoolOptions};
    use eghil_jobs::{JobStore, JobStoreAdmin};

    async fn setup() -> Option<(sqlx::MySqlPool, MySqlJobStore)> {
        let url = std::env::var("EGHIL_TEST_MYSQL_PLATFORM_URL").ok()?;
        let pool = MySqlPoolOptions::new()
            .max_connections(8)
            .connect(&url)
            .await
            .unwrap();
        sqlx::query("SELECT id, claim_generation, lease_expires_at FROM jobs_queue LIMIT 0")
            .execute(&pool)
            .await
            .expect("apply the durable job lease and claim-generation migrations first");
        Some((pool.clone(), MySqlJobStore::new(pool)))
    }

    #[tokio::test]
    async fn mysql_claim_state_machine_reclaims_with_new_fence_and_dead_letters_exhaustion() {
        let Some((pool, store)) = setup().await else {
            return;
        };
        let queue = format!("kf13-my-{}", uuid::Uuid::now_v7());
        let job = build_job(&queue, 2, 900);
        let id = job.id;
        store.enqueue(job).unwrap();

        let first = store
            .claim_from_queue("kf13-worker-a", &queue)
            .unwrap()
            .unwrap();
        assert_eq!(first.id, id);
        assert_eq!(first.status, JobStatus::Running);
        assert_eq!(first.attempt, 1);
        assert_eq!(first.claim_generation, 1);
        assert_eq!(first.claimed_by.as_deref(), Some("kf13-worker-a"));
        let renewed = store
            .renew_claim(id, first.claim_generation, "kf13-worker-a", 60)
            .unwrap();
        assert!(renewed <= first.deadline);

        sqlx::query("UPDATE jobs_queue SET lease_expires_at = UTC_TIMESTAMP(6) - INTERVAL 1 SECOND WHERE id = ?")
            .bind(id).execute(&pool).await.unwrap();
        let second = store
            .claim_from_queue("kf13-worker-b", &queue)
            .unwrap()
            .unwrap();
        assert_eq!(second.id, id);
        assert_eq!(second.attempt, 2);
        assert_eq!(second.claim_generation, 2);
        assert_eq!(second.claimed_by.as_deref(), Some("kf13-worker-b"));
        assert!(store
            .complete_claim(id, first.claim_generation, "kf13-worker-a")
            .is_err());
        assert!(store
            .renew_claim(id, first.claim_generation, "kf13-worker-a", 60)
            .is_err());
        assert!(store
            .fail_claim(
                id,
                first.claim_generation,
                "kf13-worker-a",
                "stale worker failure"
            )
            .is_err());
        store
            .complete_claim(id, second.claim_generation, "kf13-worker-b")
            .unwrap();
        assert_eq!(store.get(id).unwrap().unwrap().status, JobStatus::Succeeded);

        let exhausted_queue = format!("kf13-my-exhausted-{}", uuid::Uuid::now_v7());
        let exhausted_job = build_job(&exhausted_queue, 1, 900);
        let exhausted_id = exhausted_job.id;
        store.enqueue(exhausted_job).unwrap();
        let abandoned = store
            .claim_from_queue("kf13-worker-c", &exhausted_queue)
            .unwrap()
            .unwrap();
        sqlx::query("UPDATE jobs_queue SET lease_expires_at = UTC_TIMESTAMP(6) - INTERVAL 1 SECOND WHERE id = ?")
            .bind(exhausted_id).execute(&pool).await.unwrap();
        assert!(store
            .claim_from_queue("kf13-worker-d", &exhausted_queue)
            .unwrap()
            .is_none());
        assert_eq!(
            store.get(exhausted_id).unwrap().unwrap().status,
            JobStatus::Dead
        );
        assert!(store
            .complete_claim(exhausted_id, abandoned.claim_generation, "kf13-worker-c")
            .is_err());

        let deadline_queue = format!("kf13-my-deadline-{}", uuid::Uuid::now_v7());
        let mut expired_job = build_job(&deadline_queue, 2, 900);
        let expired_id = expired_job.id;
        expired_job.deadline = OffsetDateTime::now_utc() - Duration::seconds(1);
        store.enqueue(expired_job).unwrap();
        assert!(store
            .claim_from_queue("kf13-worker-e", &deadline_queue)
            .unwrap()
            .is_none());
        assert_eq!(
            store.get(expired_id).unwrap().unwrap().status,
            JobStatus::Dead
        );

        let retry_queue = format!("kf13-my-retry-{}", uuid::Uuid::now_v7());
        let retry_job = build_job(&retry_queue, 3, 900);
        let retry_id = retry_job.id;
        store.enqueue(retry_job.clone()).unwrap();
        assert!(
            store.enqueue(retry_job).is_err(),
            "duplicate job identities must conflict"
        );
        let retry_claim = store
            .claim_from_queue("kf13-worker-r", &retry_queue)
            .unwrap()
            .unwrap();
        assert_eq!(
            store
                .fail_claim(
                    retry_id,
                    retry_claim.claim_generation,
                    "kf13-worker-r",
                    "transient failure"
                )
                .unwrap(),
            JobStatus::Pending
        );
        assert_eq!(
            store.get(retry_id).unwrap().unwrap().status,
            JobStatus::Pending
        );

        let defer_queue = format!("kf13-my-defer-{}", uuid::Uuid::now_v7());
        let defer_job = build_job(&defer_queue, 3, 900);
        let defer_id = defer_job.id;
        store.enqueue(defer_job).unwrap();
        let defer_claim = store
            .claim_from_queue("kf13-worker-d", &defer_queue)
            .unwrap()
            .unwrap();
        store
            .defer_claim(
                defer_id,
                defer_claim.claim_generation,
                "kf13-worker-d",
                OffsetDateTime::now_utc() + Duration::seconds(60),
            )
            .unwrap();
        assert_eq!(store.get(defer_id).unwrap().unwrap().attempt, 0);
        assert_eq!(
            store.get(defer_id).unwrap().unwrap().status,
            JobStatus::Pending
        );
        assert!(store
            .claim_from_queue("kf13-worker-d2", &defer_queue)
            .unwrap()
            .is_none());

        let cancel_queue = format!("kf13-my-cancel-{}", uuid::Uuid::now_v7());
        let cancel_job = build_job(&cancel_queue, 3, 900);
        let cancel_id = cancel_job.id;
        store.enqueue(cancel_job).unwrap();
        let cancel_claim = store
            .claim_from_queue("kf13-worker-c", &cancel_queue)
            .unwrap()
            .unwrap();
        assert!(store
            .kill_claim(
                cancel_id,
                cancel_claim.claim_generation.saturating_add(1),
                "kf13-worker-c",
                "stale cancellation"
            )
            .is_err());
        store
            .kill_claim(
                cancel_id,
                cancel_claim.claim_generation,
                "kf13-worker-c",
                "operator cancellation",
            )
            .unwrap();
        assert_eq!(
            store.get(cancel_id).unwrap().unwrap().status,
            JobStatus::Dead
        );

        sqlx::query("DELETE FROM jobs_queue WHERE id IN (?, ?, ?, ?, ?, ?)")
            .bind(id)
            .bind(exhausted_id)
            .bind(expired_id)
            .bind(retry_id)
            .bind(defer_id)
            .bind(cancel_id)
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;
    }
}
