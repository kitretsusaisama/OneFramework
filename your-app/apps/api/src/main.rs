//! my-app-api: application composition root (the `your-app` workspace).
//!
//! Thin binary: boot the kernel services (config, telemetry, tenant-guarded
//! database pools), compose THIS application's module routers, serve.
//!
//! Today the module list is compile-time (`mod_patients::router` below); the
//! target architecture replaces that merge with dynamic
//! `ModuleLoader::discover("modules/")` — drop a module in, reload, no
//! kernel rebuild. Everything else here (config freeze, telemetry runtime,
//! RLS pools, security posture) is the real boot path, unchanged.

use std::sync::Arc;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use kelson_framework::keel_config::Environment;
use kelson_observability::{ObservabilityRuntime, ServiceIdentity, TelemetryConfig};
use kelson_http;
use kelson_framework::{CsrfGuard, PlatformConfig, SecurityHeaders, TenantId};
use kelson_postgres::TenantGuardedPool;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Config: layered load, then FROZEN (no post-boot mutation by type).
    let cfg_path = std::env::var("KEEL_CONFIG").unwrap_or_else(|_| "config/dev.toml".into());
    let cfg = PlatformConfig::load(Some(std::path::Path::new(&cfg_path)))?.freeze();

    // Telemetry: compiled defaults <- [telemetry] <- env overlay (RUST_LOG).
    let mut telemetry_config = TelemetryConfig::from_section(cfg.telemetry());
    if cfg
        .telemetry()
        .and_then(|s| s.get("format"))
        .is_none()
    {
        telemetry_config.format = if cfg.app().env.is_prod()
            || matches!(cfg.app().env, Environment::Staging)
        {
            "json".into()
        } else {
            "pretty".into()
        };
    }
    if let Ok(level) = std::env::var("RUST_LOG") {
        telemetry_config.level = level;
    }
    telemetry_config.apply_env();
    let root = std::env::current_dir()?;
    telemetry_config.rebase(&root);
    let telemetry = ObservabilityRuntime::new(
        telemetry_config,
        ServiceIdentity::new("my-app-api", cfg.app().env.as_str()),
        &[],
    )?;
    telemetry.start()?;

    // Database: tenant pool (kelson_tenant, RLS enforced) + platform pool
    // (kelson_platform, break-glass). Separate URLs in production; one URL in
    // dev via [database].url.
    let db = cfg.database().ok_or("config [database] section required")?;
    let tenant_url = std::env::var("KEEL_TENANT_DATABASE_URL")
        .unwrap_or_else(|_| db.url.clone());
    let platform_url = std::env::var("KEEL_PLATFORM_DATABASE_URL")
        .unwrap_or_else(|_| db.url.clone());
    let pool = Arc::new(
        TenantGuardedPool::new(&tenant_url, &platform_url, db.max_connections).await?,
    );

    // This application's modules (compile-time list until ModuleLoader lands).
    let modules = mod_patients::router(pool.clone())
        .layer(middleware::from_fn(tenant_middleware));

    // Security posture: headers stamp every module response; the CSRF
    // double-submit guard wraps unsafe methods (GET /healthz stays clean).
    let security = &cfg.security();
    let headers = SecurityHeaders {
        enabled: security.headers.enabled,
        hsts_max_age_secs: security.headers.hsts_max_age_secs,
        hsts_include_subdomains: security.headers.hsts_include_subdomains,
        csp: security.headers.csp.clone(),
        referrer_policy: security.headers.referrer_policy.clone(),
    };
    let csrf = CsrfGuard {
        bypass_paths: security.csrf.skip_paths.clone(),
        secure_cookie: security.csrf.secure_cookie,
    };

    let router = Router::new()
        .route("/healthz", get(kelson_http::healthz))
        .merge(modules)
        .layer(middleware::from_fn_with_state(
            headers,
            kelson_http::security_headers_fn,
        ));
    let router = csrf.apply(router);

    let addr: std::net::SocketAddr = cfg.app().listen.parse()?;
    tracing::info!("my-app-api listening on {addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, router.into_make_service()).await?;

    // Drain telemetry before exit (flush buffers within the deadline).
    telemetry.shutdown(std::time::Duration::from_secs(5));
    Ok(())
}

/// Resolve the request tenant from the verified credential, never from the
/// request itself (AGENTS.md §5.3).
///
/// `Extension<TenantId>` is placed by the authentication stage ahead of this one —
/// session, JWT or mTLS — so its presence IS the proof. A header may then *select*
/// among the tenants that credential already grants, and a selection that does not
/// match the credential is refused rather than honoured.
///
/// This replaced a middleware that parsed `x-tenant-id` straight into a `TenantId`
/// and passed it to `TenantGuardedPool`, which made Postgres isolate faithfully for
/// whatever tenant the caller named. With no authentication stage installed there
/// is no verified tenant to read, so every request is rejected: an unfinished
/// template fails closed instead of failing open. Wire the session or bearer guard
/// from `kelson_framework::keel_session` / `keel_identity` ahead of this layer.
async fn tenant_middleware(mut req: Request, next: Next) -> Response {
    let verified = req.extensions().get::<TenantId>().copied();
    let Some(verified) = verified else {
        return (
            StatusCode::UNAUTHORIZED,
            "no verified credential: tenant identity is never taken from a header",
        )
            .into_response();
    };

    // A hint is only ever a constraint the caller may add to its own grants.
    let claimed = req
        .headers()
        .get("x-tenant-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| uuid::Uuid::parse_str(raw.trim()).ok())
        .map(TenantId::from_uuid);
    if matches!(claimed, Some(claimed) if claimed != verified) {
        return (
            StatusCode::FORBIDDEN,
            "the requested tenant is not one the verified credential belongs to",
        )
            .into_response();
    }

    // Re-insert so downstream handlers read one authoritative value.
    req.extensions_mut().insert(verified);
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use axum::routing::get;
    use kelson_framework::tower::ServiceExt;

    #[tokio::test]
    async fn request_with_header_and_no_verified_extension_is_rejected_401() {
        let app = Router::new()
            .route("/test", get(|| async { "ok" }))
            .layer(axum::middleware::from_fn(tenant_middleware));

        let req = Request::builder()
            .uri("/test")
            .header("x-tenant-id", uuid::Uuid::new_v4().to_string())
            .body(Body::empty())
            .unwrap();

        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn request_with_mismatched_hint_and_verified_tenant_is_forbidden_403() {
        let app = Router::new()
            .route("/test", get(|| async { "ok" }))
            .layer(axum::middleware::from_fn(tenant_middleware));

        let verified = TenantId::from_uuid(uuid::Uuid::new_v4());
        let claimed = TenantId::from_uuid(uuid::Uuid::new_v4());

        let mut req = Request::builder()
            .uri("/test")
            .header("x-tenant-id", claimed.to_string())
            .body(Body::empty())
            .unwrap();
        req.extensions_mut().insert(verified);

        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn request_with_verified_tenant_succeeds_200() {
        let app = Router::new()
            .route("/test", get(|| async { "ok" }))
            .layer(axum::middleware::from_fn(tenant_middleware));

        let verified = TenantId::from_uuid(uuid::Uuid::new_v4());

        let mut req = Request::builder()
            .uri("/test")
            .body(Body::empty())
            .unwrap();
        req.extensions_mut().insert(verified);

        let resp = app.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }
}
