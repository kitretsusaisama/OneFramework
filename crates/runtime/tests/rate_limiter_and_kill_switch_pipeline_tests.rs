//! Integration tests for Rate Limiter and Kill-Switch Request Pipeline (DoS-001, TEN-004, MNC-054).

use kernel::error::AppError;
use kernel::identity::{PrincipalId, TenantId};
use runtime::request::{RateLimiter, RequestContext, RequestPipeline};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn test_rate_limiter_token_exhaustion_and_refill() {
    // Capacity 3, refill 20 tokens/sec
    let limiter = RateLimiter::new(3, 20.0);
    let key = "tenant-billing-api";

    // 1. Consume 3 tokens successfully
    let r1 = limiter.check_and_consume(key, 1).await.expect("1st token");
    assert_eq!(r1.remaining_tokens, 2);

    let r2 = limiter.check_and_consume(key, 1).await.expect("2nd token");
    assert_eq!(r2.remaining_tokens, 1);

    let r3 = limiter.check_and_consume(key, 1).await.expect("3rd token");
    assert_eq!(r3.remaining_tokens, 0);

    // 2. 4th token fails with RATE_LIMIT_EXCEEDED
    let err = limiter
        .check_and_consume(key, 1)
        .await
        .expect_err("4th request must be rate limited");
    assert_eq!(err.code, "RATE_LIMIT_EXCEEDED");

    // 3. Wait for refill (100ms replenishes ~2 tokens)
    tokio::time::sleep(Duration::from_millis(110)).await;

    // 4. Consumption succeeds again
    let r_after = limiter
        .check_and_consume(key, 1)
        .await
        .expect("Refilled token");
    assert!(r_after.allowed);
}

#[tokio::test]
async fn test_rate_limiter_tenant_isolation() {
    let limiter = RateLimiter::new(2, 5.0);
    let tenant_a = "tenant-alpha";
    let tenant_b = "tenant-bravo";

    // Exhaust tenant A
    limiter.check_and_consume(tenant_a, 1).await.unwrap();
    limiter.check_and_consume(tenant_a, 1).await.unwrap();
    assert!(limiter.check_and_consume(tenant_a, 1).await.is_err());

    // Tenant B has its own bucket and is completely unimpeded
    assert!(limiter.check_and_consume(tenant_b, 1).await.is_ok());
    assert!(limiter.check_and_consume(tenant_b, 1).await.is_ok());
}

#[tokio::test]
async fn test_pipeline_rate_limiter_and_kill_switch_enforcement() {
    let mut pipeline = RequestPipeline::new();

    // 1. Install tenant boundary
    pipeline.with_tenant_boundary();

    // 2. Install tenant kill-switch validator
    let frozen_tenant = TenantId::new();
    let frozen_id = frozen_tenant;
    pipeline.with_tenant_validator(move |t_id| {
        Box::pin(async move {
            if t_id == frozen_id {
                Err(AppError::forbidden(
                    "Tenant is frozen by administrative kill-switch",
                ))
            } else {
                Ok(())
            }
        })
    });

    // 3. Install token bucket rate limiter (capacity 2)
    let limiter = Arc::new(RateLimiter::new(2, 10.0));
    pipeline.with_rate_limiter(limiter);

    let handler_executions = Arc::new(AtomicUsize::new(0));

    // Test A: Normal active tenant executes handler
    let active_tenant = TenantId::new();
    let ctx_active = RequestContext::new(active_tenant, PrincipalId::new());

    let exec_counter = Arc::clone(&handler_executions);
    let res = pipeline
        .execute(ctx_active, json!({"action": "read"}), move |_, _| {
            let c = Arc::clone(&exec_counter);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Ok(json!({"status": "ok"}))
            }
        })
        .await
        .expect("Active tenant request should succeed");
    assert_eq!(res["status"], "ok");
    assert_eq!(handler_executions.load(Ordering::SeqCst), 1);

    // Test B: Frozen tenant is blocked by kill-switch BEFORE handler is touched
    let ctx_frozen = RequestContext::new(frozen_tenant, PrincipalId::new());

    let exec_counter = Arc::clone(&handler_executions);
    let frozen_err = pipeline
        .execute(ctx_frozen, json!({"action": "read"}), move |_, _| {
            let c = Arc::clone(&exec_counter);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Ok(json!({"status": "should_not_run"}))
            }
        })
        .await
        .expect_err("Frozen tenant must be blocked");

    assert_eq!(frozen_err.code, "AUTH_DENIED");
    // Handler was NOT executed
    assert_eq!(handler_executions.load(Ordering::SeqCst), 1);

    // Test C: Rate limit exhaustion on active tenant
    // Active tenant had 1 token consumed above. 2nd should succeed, 3rd should fail.
    let ctx_active2 = RequestContext::new(active_tenant, PrincipalId::new());
    pipeline
        .execute(ctx_active2, json!({}), |_, _| async { Ok(json!({})) })
        .await
        .expect("2nd request within capacity succeeds");

    let ctx_active3 = RequestContext::new(active_tenant, PrincipalId::new());
    let rate_err = pipeline
        .execute(ctx_active3, json!({}), |_, _| async { Ok(json!({})) })
        .await
        .expect_err("3rd request must be rejected by rate limiter");

    assert_eq!(rate_err.code, "RATE_LIMIT_EXCEEDED");
}
