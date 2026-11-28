use kernel::error::AppError;
use kernel::identity::{PrincipalId, TenantId};
use runtime::request::{RequestContext, RequestPipeline};
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[tokio::test]
async fn test_pipeline_middleware_ordering() {
    let mut pipeline = RequestPipeline::new();
    let order_log = Arc::new(std::sync::Mutex::new(Vec::new()));

    // Middleware 1
    let log1 = Arc::clone(&order_log);
    pipeline.use_middleware(move |ctx, payload, next| {
        let log = Arc::clone(&log1);
        Box::pin(async move {
            log.lock().unwrap().push("mw1_start");
            let res = next(ctx, payload).await;
            log.lock().unwrap().push("mw1_end");
            res
        })
    });

    // Middleware 2
    let log2 = Arc::clone(&order_log);
    pipeline.use_middleware(move |ctx, payload, next| {
        let log = Arc::clone(&log2);
        Box::pin(async move {
            log.lock().unwrap().push("mw2_start");
            let res = next(ctx, payload).await;
            log.lock().unwrap().push("mw2_end");
            res
        })
    });

    let ctx = RequestContext::new(TenantId::new(), PrincipalId::new());
    let res = pipeline
        .execute(ctx, json!({"action": "ping"}), |_ctx, payload| async move {
            Ok(json!({"response": "pong", "original": payload}))
        })
        .await
        .expect("pipeline execution must succeed");

    assert_eq!(res["response"], "pong");
    let logs = order_log.lock().unwrap().clone();
    assert_eq!(logs, vec!["mw1_start", "mw2_start", "mw2_end", "mw1_end"]);
}

#[tokio::test]
async fn test_pipeline_short_circuit_denial() {
    let mut pipeline = RequestPipeline::new();
    let handler_executed = Arc::new(AtomicUsize::new(0));

    // Guard Middleware (rejects unauthorized)
    pipeline.use_middleware(|_ctx, payload, next| {
        Box::pin(async move {
            if payload.get("authorized").and_then(|v| v.as_bool()) == Some(true) {
                next(_ctx, payload).await
            } else {
                Err(AppError::unauthorized("Unauthorized request"))
            }
        })
    });

    let counter = Arc::clone(&handler_executed);
    let ctx = RequestContext::new(TenantId::new(), PrincipalId::new());

    // 1. Rejected request
    let err = pipeline
        .execute(ctx.clone(), json!({"authorized": false}), move |_ctx, _| {
            let c = Arc::clone(&counter);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Ok(json!({"status": "ok"}))
            }
        })
        .await
        .expect_err("unauthorized request must fail");

    assert!(err.to_string().contains("Unauthorized"));
    assert_eq!(handler_executed.load(Ordering::SeqCst), 0);

    // 2. Allowed request
    let counter_allowed = Arc::clone(&handler_executed);
    let ok = pipeline
        .execute(ctx, json!({"authorized": true}), move |_ctx, _| {
            let c = Arc::clone(&counter_allowed);
            async move {
                c.fetch_add(1, Ordering::SeqCst);
                Ok(json!({"status": "ok"}))
            }
        })
        .await
        .expect("authorized request must pass");

    assert_eq!(ok["status"], "ok");
    assert_eq!(handler_executed.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn test_pipeline_payload_size_limit() {
    let mut pipeline = RequestPipeline::new();
    pipeline.with_payload_size_limit(50);

    let ctx = RequestContext::new(TenantId::new(), PrincipalId::new());

    // Small payload passes
    let res = pipeline
        .execute(ctx.clone(), json!({"status": "ok"}), |_c, p| async move {
            Ok(p)
        })
        .await;
    assert!(res.is_ok());

    // Oversized payload rejected
    let big_data = "x".repeat(100);
    let err = pipeline
        .execute(
            ctx,
            json!({"content": big_data}),
            |_c, p| async move { Ok(p) },
        )
        .await
        .unwrap_err();

    assert!(err.to_string().contains("exceeds maximum limit"));
}

#[tokio::test]
async fn test_pipeline_tenant_boundary() {
    let mut pipeline = RequestPipeline::new();
    pipeline.with_tenant_boundary();

    let valid_ctx = RequestContext::new(TenantId::new(), PrincipalId::new());
    let res = pipeline
        .execute(
            valid_ctx,
            json!({"ping": true}),
            |_c, p| async move { Ok(p) },
        )
        .await;
    assert!(res.is_ok());
}
