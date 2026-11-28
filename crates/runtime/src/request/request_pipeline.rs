//! Middleware and request execution pipeline.

use super::request_context::RequestContext;
use super::request_scope::RequestScope;
use kernel::error::AppError;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type MiddlewareFuture =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, AppError>> + Send>>;
pub type MiddlewareFn = Box<
    dyn Fn(
            Arc<RequestContext>,
            serde_json::Value,
            Box<dyn FnOnce(Arc<RequestContext>, serde_json::Value) -> MiddlewareFuture + Send>,
        ) -> MiddlewareFuture
        + Send
        + Sync,
>;

/// Composable pipeline wrapping request handling with cross-cutting concerns.
#[derive(Default, Clone)]
pub struct RequestPipeline {
    middlewares: Vec<Arc<MiddlewareFn>>,
}

impl RequestPipeline {
    pub fn new() -> Self {
        Self {
            middlewares: Vec::new(),
        }
    }

    /// Adds a middleware into the execution pipeline.
    pub fn use_middleware<F>(&mut self, middleware: F)
    where
        F: Fn(
                Arc<RequestContext>,
                serde_json::Value,
                Box<dyn FnOnce(Arc<RequestContext>, serde_json::Value) -> MiddlewareFuture + Send>,
            ) -> MiddlewareFuture
            + Send
            + Sync
            + 'static,
    {
        self.middlewares.push(Arc::new(Box::new(middleware)));
    }

    /// Enforces maximum allowed payload byte size before executing downstream handlers.
    pub fn with_payload_size_limit(&mut self, max_bytes: usize) {
        self.use_middleware(move |ctx, payload, next| {
            Box::pin(async move {
                let serialized_size = payload.to_string().len();
                if serialized_size > max_bytes {
                    return Err(AppError::validation(format!(
                        "Payload size of {serialized_size} bytes exceeds maximum limit of {max_bytes} bytes"
                    )));
                }
                next(ctx, payload).await
            })
        });
    }

    /// Enforces that the request context has an authenticated valid tenant.
    pub fn with_tenant_boundary(&mut self) {
        self.use_middleware(|ctx, payload, next| {
            Box::pin(async move {
                if ctx.tenant_id.as_uuid().is_nil() {
                    return Err(AppError::denied(
                        "Request missing valid authenticated tenant context",
                    ));
                }
                next(ctx, payload).await
            })
        });
    }

    /// Enforces token-bucket rate limiting per tenant.
    pub fn with_rate_limiter(&mut self, rate_limiter: Arc<super::rate_limiter::RateLimiter>) {
        self.use_middleware(move |ctx, payload, next| {
            let limiter = Arc::clone(&rate_limiter);
            Box::pin(async move {
                let key = ctx.tenant_id.to_string();
                limiter.check_and_consume(&key, 1).await?;
                next(ctx, payload).await
            })
        });
    }

    /// Enforces custom tenant validation (e.g. kill-switch or entitlement check).
    pub fn with_tenant_validator<F, Fut>(&mut self, validator: F)
    where
        F: Fn(kernel::identity::TenantId) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), AppError>> + Send + 'static,
    {
        let validator = Arc::new(validator);
        self.use_middleware(move |ctx, payload, next| {
            let val = Arc::clone(&validator);
            Box::pin(async move {
                val(ctx.tenant_id).await?;
                next(ctx, payload).await
            })
        });
    }

    /// Enforces typed validation on the request payload.
    /// Malformed schemas or rule violations fail closed with RFC-7807 compatible validation errors.
    pub fn with_validation<V, F>(&mut self, validator: F)
    where
        V: serde::de::DeserializeOwned + Send + 'static,
        F: Fn(&V) -> Result<(), AppError> + Send + Sync + 'static,
    {
        let validator = Arc::new(validator);
        self.use_middleware(move |ctx, payload, next| {
            let val = Arc::clone(&validator);
            Box::pin(async move {
                let parsed: V = serde_json::from_value(payload.clone()).map_err(|e| {
                    AppError::validation(format!("Schema deserialization failure: {e}"))
                })?;
                val(&parsed)?;
                next(ctx, payload).await
            })
        });
    }

    /// Enforces that the request context has been granted the required capability for the matched route/operation.
    /// Route matching never implies authorization (Architecture Master Specification V2 §1.1).
    pub fn with_capability_boundary(&mut self, required_capability: impl Into<String>) {
        let cap = required_capability.into();
        self.use_middleware(move |ctx, payload, next| {
            let cap = cap.clone();
            Box::pin(async move {
                if !ctx.has_capability(&cap) {
                    return Err(AppError::denied(format!(
                        "Route matched but request missing required capability '{cap}'"
                    )));
                }
                next(ctx, payload).await
            })
        });
    }

    /// Executes the pipeline with the provided context, payload, and terminal handler.
    pub async fn execute<H, Fut>(
        &self,
        ctx: RequestContext,
        payload: serde_json::Value,
        handler: H,
    ) -> Result<serde_json::Value, AppError>
    where
        H: FnOnce(Arc<RequestContext>, serde_json::Value) -> Fut + Send + 'static,
        Fut: Future<Output = Result<serde_json::Value, AppError>> + Send + 'static,
    {
        let ctx = Arc::new(ctx);
        if ctx.cancellation.is_cancelled() {
            return Err(AppError::new(
                kernel::error::code::DEADLINE_EXCEEDED,
                "Request was cancelled before execution",
                kernel::error::ErrorCategory::Internal,
            ));
        }

        let _scope = RequestScope::for_tenant(ctx.tenant_id);

        // Terminal handler
        let mut cur: Box<
            dyn FnOnce(Arc<RequestContext>, serde_json::Value) -> MiddlewareFuture + Send,
        > = Box::new(move |c, p| Box::pin(async move { handler(c, p).await }));

        // Chain middlewares in reverse order so first added executes outermost
        for mw in self.middlewares.iter().rev() {
            let mw = Arc::clone(mw);
            let next = cur;
            cur = Box::new(move |c, p| mw(c, p, next));
        }

        cur(ctx, payload).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::identity::{PrincipalId, TenantId};
    use serde_json::json;

    #[tokio::test]
    async fn capability_boundary_denies_missing_capability() {
        let mut pipeline = RequestPipeline::new();
        pipeline.with_capability_boundary("orders.create");

        let ctx = RequestContext::new(TenantId::new(), PrincipalId::new());
        let res = pipeline
            .execute(ctx, json!({"item": "widget"}), |_c, p| async move { Ok(p) })
            .await;

        assert!(res.is_err());
        let err = res.unwrap_err();
        assert_eq!(err.code, kernel::error::code::DENIED);
    }

    #[tokio::test]
    async fn capability_boundary_allows_granted_capability() {
        let mut pipeline = RequestPipeline::new();
        pipeline.with_capability_boundary("orders.create");

        let ctx = RequestContext::new(TenantId::new(), PrincipalId::new())
            .with_capability("orders.create");
        let res = pipeline
            .execute(ctx, json!({"item": "widget"}), |_c, p| async move { Ok(p) })
            .await;

        assert!(res.is_ok());
        assert_eq!(res.unwrap()["item"], "widget");
    }
}
