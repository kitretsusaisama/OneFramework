//! Live database qualification for KF05 durable fencing.
//! Run with the appropriate Cargo feature and database URL after migrations:
//! `DATABASE_URL=... cargo test -p adapters --features postgres --test kf05_fencing_authority_tests -- --ignored`
//! `MYSQL_URL=... cargo test -p adapters --features mysql --test kf05_fencing_authority_tests -- --ignored`

#[cfg(feature = "postgres")]
mod postgres_tests {
    use adapters::coordination::{CoordinationScope, FencingTokenAuthority};
    use adapters::database::postgres::{PgFencingAuthority, PgPoolOptions};
    use std::time::Duration;

    async fn set_tenant(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, tenant: &str) {
        sqlx::query_scalar::<_, String>("SELECT set_config('kelson.tenant_id', $1, true)")
            .bind(tenant)
            .fetch_one(&mut **tx)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore = "requires migrated PostgreSQL via DATABASE_URL"]
    async fn postgres_allocates_monotonic_tokens_and_rejects_stale_resource_write() {
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL is required");
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect(&url)
            .await
            .unwrap();
        let authority = PgFencingAuthority::new(pool.clone());
        let tenant = uuid::Uuid::new_v4().to_string();
        let scope = CoordinationScope::Tenant(tenant.clone());
        let lock_id = format!("kf05-test:{}", uuid::Uuid::new_v4());
        let first = authority
            .allocate(&scope, &lock_id, Duration::from_secs(2))
            .await
            .unwrap()
            .unwrap();
        assert!(authority
            .allocate(&scope, &lock_id, Duration::from_secs(2))
            .await
            .unwrap()
            .is_none());
        assert!(authority
            .renew(&scope, &lock_id, first, Duration::from_secs(3))
            .await
            .unwrap());
        assert!(authority.release(&scope, &lock_id, first).await.unwrap());
        assert!(!authority
            .renew(&scope, &lock_id, first, Duration::from_secs(3))
            .await
            .unwrap());
        let second = authority
            .allocate(&scope, &lock_id, Duration::from_secs(3))
            .await
            .unwrap()
            .unwrap();
        assert!(second > first);

        // Expiry itself revokes a token even when no successor has yet been
        // allocated; this specifically protects against counter-only fencing.
        let expiry_lock_id = format!("kf05-expiry:{}", uuid::Uuid::new_v4());
        let expiring = authority
            .allocate(&scope, &expiry_lock_id, Duration::from_millis(20))
            .await
            .unwrap()
            .unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        let mut expired_tx = pool.begin().await.unwrap();
        set_tenant(&mut expired_tx, &tenant).await;
        assert!(PgFencingAuthority::check_and_advance_resource_fence(
            &mut expired_tx,
            &scope,
            &expiry_lock_id,
            "expired-resource",
            expiring
        )
        .await
        .is_err());
        expired_tx.rollback().await.unwrap();

        let mut tx = pool.begin().await.unwrap();
        set_tenant(&mut tx, &tenant).await;
        PgFencingAuthority::check_and_advance_resource_fence(
            &mut tx,
            &scope,
            &lock_id,
            "protected-row",
            second,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut stale_tx = pool.begin().await.unwrap();
        set_tenant(&mut stale_tx, &tenant).await;
        assert!(PgFencingAuthority::check_and_advance_resource_fence(
            &mut stale_tx,
            &scope,
            &lock_id,
            "protected-row",
            first
        )
        .await
        .is_err());
        stale_tx.rollback().await.unwrap();

        let other_scope = CoordinationScope::Tenant(uuid::Uuid::new_v4().to_string());
        let mut cross_tenant_tx = pool.begin().await.unwrap();
        set_tenant(&mut cross_tenant_tx, &tenant).await;
        assert!(PgFencingAuthority::check_and_advance_resource_fence(
            &mut cross_tenant_tx,
            &other_scope,
            &lock_id,
            "protected-row",
            second
        )
        .await
        .is_err());
        cross_tenant_tx.rollback().await.unwrap();

        let mut same_lease_tx = pool.begin().await.unwrap();
        set_tenant(&mut same_lease_tx, &tenant).await;
        PgFencingAuthority::check_and_advance_resource_fence(
            &mut same_lease_tx,
            &scope,
            &lock_id,
            "protected-row",
            second,
        )
        .await
        .unwrap();
        same_lease_tx.rollback().await.unwrap();
    }
}

#[cfg(feature = "mysql")]
mod mysql_tests {
    use adapters::coordination::{CoordinationScope, FencingTokenAuthority};
    use adapters::database::mysql::{MySqlFencingAuthority, MySqlPoolOptions};
    use std::time::Duration;

    #[tokio::test]
    #[ignore = "requires migrated MySQL via MYSQL_URL"]
    async fn mysql_allocates_monotonic_tokens_and_rejects_stale_resource_write() {
        let url = std::env::var("MYSQL_URL").expect("MYSQL_URL is required");
        let pool = MySqlPoolOptions::new()
            .max_connections(4)
            .connect(&url)
            .await
            .unwrap();
        let authority = MySqlFencingAuthority::new(pool.clone());
        let scope = CoordinationScope::Tenant(uuid::Uuid::new_v4().to_string());
        let lock_id = format!("kf05-test:{}", uuid::Uuid::new_v4());
        let first = authority
            .allocate(&scope, &lock_id, Duration::from_secs(2))
            .await
            .unwrap()
            .unwrap();
        assert!(authority
            .allocate(&scope, &lock_id, Duration::from_secs(2))
            .await
            .unwrap()
            .is_none());
        assert!(authority
            .renew(&scope, &lock_id, first, Duration::from_secs(3))
            .await
            .unwrap());
        assert!(authority.release(&scope, &lock_id, first).await.unwrap());
        assert!(!authority
            .renew(&scope, &lock_id, first, Duration::from_secs(3))
            .await
            .unwrap());
        let second = authority
            .allocate(&scope, &lock_id, Duration::from_secs(3))
            .await
            .unwrap()
            .unwrap();
        assert!(second > first);

        let expiry_lock_id = format!("kf05-expiry:{}", uuid::Uuid::new_v4());
        let expiring = authority
            .allocate(&scope, &expiry_lock_id, Duration::from_millis(20))
            .await
            .unwrap()
            .unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        let mut expired_tx = pool.begin().await.unwrap();
        assert!(MySqlFencingAuthority::check_and_advance_resource_fence(
            &mut expired_tx,
            &scope,
            &expiry_lock_id,
            "expired-resource",
            expiring
        )
        .await
        .is_err());
        expired_tx.rollback().await.unwrap();

        let mut tx = pool.begin().await.unwrap();
        MySqlFencingAuthority::check_and_advance_resource_fence(
            &mut tx,
            &scope,
            &lock_id,
            "protected-row",
            second,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut stale_tx = pool.begin().await.unwrap();
        assert!(MySqlFencingAuthority::check_and_advance_resource_fence(
            &mut stale_tx,
            &scope,
            &lock_id,
            "protected-row",
            first
        )
        .await
        .is_err());
        stale_tx.rollback().await.unwrap();

        let other_scope = CoordinationScope::Tenant(uuid::Uuid::new_v4().to_string());
        let mut cross_scope_tx = pool.begin().await.unwrap();
        assert!(MySqlFencingAuthority::check_and_advance_resource_fence(
            &mut cross_scope_tx,
            &other_scope,
            &lock_id,
            "protected-row",
            second
        )
        .await
        .is_err());
        cross_scope_tx.rollback().await.unwrap();

        let mut same_lease_tx = pool.begin().await.unwrap();
        MySqlFencingAuthority::check_and_advance_resource_fence(
            &mut same_lease_tx,
            &scope,
            &lock_id,
            "protected-row",
            second,
        )
        .await
        .unwrap();
        same_lease_tx.rollback().await.unwrap();
    }
}
