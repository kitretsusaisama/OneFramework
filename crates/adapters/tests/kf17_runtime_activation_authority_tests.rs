//! Database-backed, cross-process runtime activation qualification.
//!
//! Run only after applying the KF05 fencing and KF17 activation migrations:
//! `DATABASE_URL=... cargo test -p adapters --features postgres --test kf17_runtime_activation_authority_tests -- --ignored`
//! `MYSQL_URL=... cargo test -p adapters --features mysql --test kf17_runtime_activation_authority_tests -- --ignored`
//!
//! These tests use unique authority keys and leave append-only audit events in
//! place. They are intentionally ignored by default because they require real
//! database roles, migrations, and multiple pooled connections.

#[cfg(feature = "postgres")]
mod postgres_tests {
    use adapters::coordination::{CoordinationScope, FencingTokenAuthority};
    use adapters::database::postgres::{
        PgFencingAuthority, PgPoolOptions, PgRuntimeActivationAuthority,
    };
    use keel_contracts::{
        RuntimeActivationAuthority, RuntimeActivationIntent, RuntimeGenerationRef,
    };
    use std::time::Duration;
    use uuid::Uuid;

    fn generation(generation: u64, byte: char) -> RuntimeGenerationRef {
        RuntimeGenerationRef {
            generation,
            sha256: byte.to_string().repeat(64),
        }
    }

    async fn authorities() -> (
        sqlx::PgPool,
        PgFencingAuthority,
        PgRuntimeActivationAuthority,
    ) {
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL is required");
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect(&url)
            .await
            .unwrap();
        (
            pool.clone(),
            PgFencingAuthority::new(pool.clone()),
            PgRuntimeActivationAuthority::new(pool),
        )
    }

    async fn token(
        fencing: &PgFencingAuthority,
        authority_key: &str,
    ) -> adapters::coordination::FencingToken {
        let lock_id = PgRuntimeActivationAuthority::fencing_lock_id(authority_key).unwrap();
        fencing
            .allocate(
                &CoordinationScope::Platform,
                &lock_id,
                Duration::from_secs(30),
            )
            .await
            .unwrap()
            .expect("no other live controller may own this unique test authority")
    }

    #[tokio::test]
    #[ignore = "requires migrated PostgreSQL and kelson_platform role"]
    async fn postgres_stale_leader_is_abandoned_and_commit_is_idempotent() {
        let (_pool, fencing, authority) = authorities().await;
        let authority_key = format!("kf17-test:{}", Uuid::new_v4());
        let lock_id = PgRuntimeActivationAuthority::fencing_lock_id(&authority_key).unwrap();
        let first = token(&fencing, &authority_key).await;
        let abandoned_id = Uuid::new_v4();
        let abandoned = RuntimeActivationIntent {
            authority_key: authority_key.clone(),
            activation_id: abandoned_id,
            fencing_epoch: first.epoch(),
            target: generation(1, 'a'),
            expected_active: None,
        };
        let prepared = authority.prepare(abandoned).await.unwrap();
        assert_eq!(
            prepared.pending.as_ref().map(|value| value.activation_id),
            Some(abandoned_id)
        );
        assert!(fencing
            .release(&CoordinationScope::Platform, &lock_id, first)
            .await
            .unwrap());

        let second = token(&fencing, &authority_key).await;
        assert!(second > first);
        let abandoned_state = authority
            .abandon_stale(&authority_key, abandoned_id, second.epoch())
            .await
            .unwrap();
        assert!(abandoned_state.pending.is_none());
        assert!(abandoned_state.active.is_none());
        assert!(authority
            .commit(&authority_key, abandoned_id, first.epoch())
            .await
            .is_err());
        let reused_generation = authority
            .prepare(RuntimeActivationIntent {
                authority_key: authority_key.clone(),
                activation_id: Uuid::new_v4(),
                fencing_epoch: second.epoch(),
                target: generation(1, 'z'),
                expected_active: None,
            })
            .await;
        assert!(
            reused_generation.is_err(),
            "rejected generation sequence must never be reused with a different digest"
        );

        let activation_id = Uuid::new_v4();
        let target = generation(2, 'b');
        authority
            .prepare(RuntimeActivationIntent {
                authority_key: authority_key.clone(),
                activation_id,
                fencing_epoch: second.epoch(),
                target: target.clone(),
                expected_active: None,
            })
            .await
            .unwrap();
        let committed = authority
            .commit(&authority_key, activation_id, second.epoch())
            .await
            .unwrap();
        assert_eq!(committed.active, Some(target));
        assert_eq!(committed.active_activation_id, Some(activation_id));
        let repeated = authority
            .commit(&authority_key, activation_id, second.epoch())
            .await
            .unwrap();
        assert_eq!(repeated, committed);
        assert_eq!(
            authority.read(&authority_key).await.unwrap(),
            Some(committed)
        );
    }

    #[tokio::test]
    #[ignore = "requires migrated PostgreSQL and kelson_platform role"]
    async fn postgres_concurrent_prepare_has_exactly_one_cas_winner() {
        let (_pool, fencing, authority) = authorities().await;
        let authority_key = format!("kf17-cas-test:{}", Uuid::new_v4());
        let token = token(&fencing, &authority_key).await;
        let left = RuntimeActivationIntent {
            authority_key: authority_key.clone(),
            activation_id: Uuid::new_v4(),
            fencing_epoch: token.epoch(),
            target: generation(1, 'c'),
            expected_active: None,
        };
        let right = RuntimeActivationIntent {
            authority_key: authority_key.clone(),
            activation_id: Uuid::new_v4(),
            fencing_epoch: token.epoch(),
            target: generation(2, 'd'),
            expected_active: None,
        };
        let (left_result, right_result) =
            tokio::join!(authority.prepare(left), authority.prepare(right));
        assert_ne!(
            left_result.is_ok(),
            right_result.is_ok(),
            "exactly one expected-active=None prepare must win"
        );
        let state = authority.read(&authority_key).await.unwrap().unwrap();
        assert!(state.pending.is_some());
        assert_eq!(state.event_sequence, 1);
    }
}

#[cfg(feature = "mysql")]
mod mysql_tests {
    use adapters::coordination::{CoordinationScope, FencingTokenAuthority};
    use adapters::database::mysql::{
        MySqlFencingAuthority, MySqlPoolOptions, MySqlRuntimeActivationAuthority,
    };
    use keel_contracts::{
        RuntimeActivationAuthority, RuntimeActivationIntent, RuntimeGenerationRef,
    };
    use std::time::Duration;
    use uuid::Uuid;

    fn generation(generation: u64, byte: char) -> RuntimeGenerationRef {
        RuntimeGenerationRef {
            generation,
            sha256: byte.to_string().repeat(64),
        }
    }

    async fn authorities() -> (MySqlFencingAuthority, MySqlRuntimeActivationAuthority) {
        let url = std::env::var("MYSQL_URL").expect("MYSQL_URL is required");
        let pool = MySqlPoolOptions::new()
            .max_connections(8)
            .connect(&url)
            .await
            .unwrap();
        (
            MySqlFencingAuthority::new(pool.clone()),
            MySqlRuntimeActivationAuthority::new(pool),
        )
    }

    async fn token(
        fencing: &MySqlFencingAuthority,
        authority_key: &str,
    ) -> adapters::coordination::FencingToken {
        let lock_id = MySqlRuntimeActivationAuthority::fencing_lock_id(authority_key).unwrap();
        fencing
            .allocate(
                &CoordinationScope::Platform,
                &lock_id,
                Duration::from_secs(30),
            )
            .await
            .unwrap()
            .expect("no other live controller may own this unique test authority")
    }

    #[tokio::test]
    #[ignore = "requires migrated MySQL and platform service credentials"]
    async fn mysql_stale_leader_is_abandoned_and_commit_is_idempotent() {
        let (fencing, authority) = authorities().await;
        let authority_key = format!("kf17-test:{}", Uuid::new_v4());
        let lock_id = MySqlRuntimeActivationAuthority::fencing_lock_id(&authority_key).unwrap();
        let first = token(&fencing, &authority_key).await;
        let abandoned_id = Uuid::new_v4();
        authority
            .prepare(RuntimeActivationIntent {
                authority_key: authority_key.clone(),
                activation_id: abandoned_id,
                fencing_epoch: first.epoch(),
                target: generation(1, 'a'),
                expected_active: None,
            })
            .await
            .unwrap();
        assert!(fencing
            .release(&CoordinationScope::Platform, &lock_id, first)
            .await
            .unwrap());
        let second = token(&fencing, &authority_key).await;
        assert!(second > first);
        let state = authority
            .abandon_stale(&authority_key, abandoned_id, second.epoch())
            .await
            .unwrap();
        assert!(state.pending.is_none());
        assert!(authority
            .commit(&authority_key, abandoned_id, first.epoch())
            .await
            .is_err());
        let reused_generation = authority
            .prepare(RuntimeActivationIntent {
                authority_key: authority_key.clone(),
                activation_id: Uuid::new_v4(),
                fencing_epoch: second.epoch(),
                target: generation(1, 'z'),
                expected_active: None,
            })
            .await;
        assert!(
            reused_generation.is_err(),
            "rejected generation sequence must never be reused with a different digest"
        );

        let activation_id = Uuid::new_v4();
        let target = generation(2, 'b');
        authority
            .prepare(RuntimeActivationIntent {
                authority_key: authority_key.clone(),
                activation_id,
                fencing_epoch: second.epoch(),
                target: target.clone(),
                expected_active: None,
            })
            .await
            .unwrap();
        let committed = authority
            .commit(&authority_key, activation_id, second.epoch())
            .await
            .unwrap();
        assert_eq!(committed.active, Some(target));
        assert_eq!(
            authority
                .commit(&authority_key, activation_id, second.epoch())
                .await
                .unwrap(),
            committed
        );
        assert_eq!(
            authority.read(&authority_key).await.unwrap(),
            Some(committed)
        );
    }

    #[tokio::test]
    #[ignore = "requires migrated MySQL and platform service credentials"]
    async fn mysql_concurrent_prepare_has_exactly_one_cas_winner() {
        let (fencing, authority) = authorities().await;
        let authority_key = format!("kf17-cas-test:{}", Uuid::new_v4());
        let token = token(&fencing, &authority_key).await;
        let left = RuntimeActivationIntent {
            authority_key: authority_key.clone(),
            activation_id: Uuid::new_v4(),
            fencing_epoch: token.epoch(),
            target: generation(1, 'c'),
            expected_active: None,
        };
        let right = RuntimeActivationIntent {
            authority_key: authority_key.clone(),
            activation_id: Uuid::new_v4(),
            fencing_epoch: token.epoch(),
            target: generation(2, 'd'),
            expected_active: None,
        };
        let (left_result, right_result) =
            tokio::join!(authority.prepare(left), authority.prepare(right));
        assert_ne!(left_result.is_ok(), right_result.is_ok());
        let state = authority.read(&authority_key).await.unwrap().unwrap();
        assert!(state.pending.is_some());
        assert_eq!(state.event_sequence, 1);
    }
}
