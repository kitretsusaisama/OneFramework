//! HTTP edge for kelson-demo (11-SPEC SS20 + S7 edge wiring): health/readiness,
//! meta endpoints and the dev demo route. Graph-driven module routes live in
//! `graph_routes.rs`; auth flows in `auth_routes.rs`; uploads in
//! `upload_routes.rs`. Everything returns the public Envelope shape.

/// Operator module-lifecycle surface: session- and capability-gated
/// `POST /admin/modules` drives degrade/recover/disable on the shared
/// module registry behind this file's `AppState` (docs/15-EXTENSION).
pub mod module_routes;

use std::sync::Arc;

use axum::extract::State;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use keel_command::CommandBus;
use keel_context::ContextIssuer;
use keel_foundation::{AppError, OperationId};
use keel_http::{Envelope, ResolvedSession};
use serde::Serialize;

use crate::graph_routes::RouteEntry;
use crate::host::{dev_context, SystemHealth};

#[derive(Clone)]
pub struct AppState {
    pub bus: Arc<DispatchBus>,
    pub health: Arc<SystemHealth>,
    /// Runtime module lifecycle states (docs/15-EXTENSION, Row 16 wiring).
    /// The host shares the very registry it populated at boot; the health
    /// edge (`/meta/boot`, `/readyz`), the config poller and the admin
    /// surface (`/admin/modules`) all read and drive it through this cell.
    /// Harness boots start empty (no host).
    pub modules: Arc<std::sync::RwLock<keel_lifecycle::ModuleRegistry>>,
    pub env: keel_config::Environment,
    /// Feature flags enabled for the boot snapshot (S3 item 32 wiring).
    /// Phase 3 (target-arch §4.3): behind a shared cell so a config reload
    /// re-resolves the set atomically — readers take a cheap read lock,
    /// `state.clone()` shares the same cell (no per-request Vec copy).
    pub flags: Arc<std::sync::RwLock<Vec<String>>>,
    // --- S7 edge wiring -------------------------------------------------
    /// PAT issuance/verification (bearer auth + reset tokens).
    pub tokens: Arc<keel_tokens::TokenService>,
    /// Session middleware posture when the `app.sessions` flag is on.
    pub sessions: Option<Arc<keel_http::SessionMiddleware>>,
    pub principals: Arc<dyn keel_identity::PrincipalStore>,
    pub credentials: Arc<dyn keel_identity::CredentialStore>,
    /// MNC-001: the (principal, tenant) membership edge. Login and snapshot
    /// install read it; only register (and local dispatch bootstrap) grant.
    pub memberships: Arc<dyn keel_identity::MembershipStore>,
    /// MNC-004: the deployment's trusted-proxy ranges (same set the admission
    /// pipeline uses). The credential throttle derives its client key from
    /// the X-Forwarded-For chain ONLY through these ranges — a client-supplied
    /// header must never rotate its own brute-force bucket.
    pub trusted_proxies: keel_http::TrustedProxies,
    /// Authz engine: login installs the access snapshot for a principal.
    pub policy: Arc<keel_policy::PolicyEngine>,
    /// Authoritative per-principal grant hydrator. Required in staging/prod;
    /// absent only in isolated route harnesses or explicit dev fixtures.
    pub authorization_hydrator: Option<Arc<keel_policy::AuthorizationSnapshotHydrator>>,
    /// Capabilities granted to authenticated principals (module manifests).
    pub granted_capabilities: Vec<String>,
    /// Fallback tenant for principals without one (dev/test only).
    pub default_tenant_id: Option<keel_foundation::TenantId>,
    pub registration_open: bool,
    /// MNC-043/D24: ops-plane public hatches are boot inputs, resolved once in
    /// `lib.rs` (the sanctioned environment path) instead of reading the
    /// process environment per request. Defaults: metrics/meta closed,
    /// `/__runtime/status` open for the external runtime-change proof.
    pub ops_metrics_public: bool,
    pub ops_meta_public: bool,
    pub ops_status_public: bool,
    /// B-23: gate module operations until the principal's email is verified.
    pub require_verified_email: bool,
    /// Wave 4 Phase 7: freshness window of a `POST /auth/confirm` stamp for
    /// `confirmed`-chained routes (`auth.confirm_timeout_secs`, default 900).
    pub confirm_timeout_secs: u64,
    /// B-22: opt-in HS256 JWT bearer interop (`app.jwt` flag). PAT + session
    /// stays the default auth model; this only verifies externally-issued tokens.
    pub jwt: Option<Arc<keel_http::JwtHs256>>,
    /// Body ceiling matched to the admission pipeline.
    pub body_limit: usize,
    pub storage: Arc<dyn keel_storage::StoragePort>,
    /// Wave 6 P2: named disk registry built from `[storage]` — the upload
    /// edge resolves `?disk=` through it (default = `storage.default`).
    pub disks: Arc<keel_storage::DiskRegistry>,
    // --- Wave 6 P5 notifications -------------------------------------------
    /// Database-channel inbox store behind `GET /api/v1/notifications` and
    /// `POST /api/v1/notifications/read` (postgres at full boot,
    /// in-memory on degraded hosts — D-52). The notify hub dispatches
    /// rows through this very instance.
    pub notifications: Arc<dyn keel_notifications::NotificationStore>,
    // --- Wave 6 P7 broadcasting -------------------------------------------
    /// Resolved broadcast channel authorization entries merged across
    /// module manifests (`routes/channels.toml`): channel name plus every
    /// capability string a caller's snapshot must carry. Consulted by
    /// `POST /api/v1/broadcast/auth`, `GET /api/v1/broadcast/members` and
    /// the subscription authorizer (resolve via
    /// `crate::broadcast_routes::resolve_channels`).
    pub channels: Vec<crate::broadcast_routes::ChannelAuthz>,
    /// Presence roster shared between the members endpoint and the
    /// authorized subscription path (join on connect, leave on
    /// disconnect) — ONE instance per boot.
    pub presence: Arc<keel_realtime::PresenceHub>,
    // --- Wave 6 P8 queues ------------------------------------------------
    /// Pool-gated queue census behind the `/metrics` queue series (depth /
    /// age / finished throughput), snapshotted per scrape. `None` = no
    /// durable store (no pool, or a builder) — the series stays absent
    /// rather than reporting a lying zero (docs/19, 13-OPERATIONS).
    pub queue: Option<Arc<dyn keel_jobs::JobStoreAdmin>>,
    // --- Wave 6 P9 batches ------------------------------------------------
    /// Pool-gated durable batch ledger (B-32) behind `GET /api/v1/batches/{id}`
    /// and its `cancel`/`retry` operations — membership written once at
    /// dispatch, per-member state read live from `queue`. `None` = no pool
    /// (or a builder): the endpoints fail closed (D-52) instead of reporting
    /// a batch the ledger never saw.
    pub batches: Option<Arc<dyn keel_jobs::BatchLedger>>,
    // --- Wave 8 ADR 0009 ops dashboard ------------------------------------
    /// Registered schedule items behind `GET /_dashboard/ops` (ADR 0009).
    /// `None` today — registration is programmatic (docs/13), so the
    /// schedule section reports the honest note instead of a lie.
    pub schedule: Option<Arc<keel_scheduling::ScheduleRegistry>>,
    /// Execution traces on the byte-identical file plane `kelson inspect`
    /// reads (ADR 0009): production wires `FileTraceStore::standard(root)`;
    /// `None` on a degraded boot (D-52) degrades the section inline. Rows
    /// are rendered from a whitelist — `input` never leaves the environment.
    pub traces: Option<Arc<dyn keel_execution::TraceStore>>,
    pub route_inventory: Vec<RouteEntry>,
    // --- Wave 1 middleware model ------------------------------------------
    /// Named middleware catalog (middleware.toml or the builtin).
    pub middleware_catalog: keel_http::MiddlewareCatalog,
    /// route.bindings service: model name -> tenant-scoped resolver.
    pub route_bindings: Arc<keel_models::RouteBindingRegistry>,
    /// model.probes service (Wave 4 Phase 4): model name -> row probe for
    /// the `unique`/`exists` validation rules (fail-closed when missing).
    pub probes: Arc<keel_models::ProbeRegistry>,
    /// One shared limiter for admission, named route throttles and credential
    /// throttles. Production/Staging require the Redis implementation.
    pub throttle_store: Arc<dyn keel_http::RateLimitStore>,
    /// Route-cache plans (storage/framework/routes.json); None = live
    /// compile from the catalog at registration. Phase 3 (target-arch
    /// §4.2): hot-swappable — a config/route reload writes a fresh `Arc`
    /// here and rebuilds the graph bundle behind the router fallback;
    /// registration reads it once per build. Behind an outer `Arc` so
    /// `AppState::clone` (per-request `State`) SHARES the cell — a swap
    /// is visible through every clone.
    pub route_plans: Arc<std::sync::RwLock<Option<Arc<Vec<keel_registry::RoutePlan>>>>>,
    // --- S10 observability -------------------------------------------------
    /// Process metrics registry (always recording; exposure is flag-gated).
    pub metrics: Arc<keel_metrics::MetricsRegistry>,
    /// Boot instant feeding the uptime gauge.
    pub booted_at: std::time::Instant,
    /// Serve `/_dashboard` (dev/test default, or the `app.dashboard` flag).
    pub dashboard_enabled: bool,
    // --- S5 Sentinel -----------------------------------------------------
    /// Telemetry runtime handle (admin incident surface + status); `None`
    /// in harnesses that boot without the runtime.
    pub telemetry: Option<Arc<keel_observability::ObservabilityRuntime>>,
    // --- Wave 2 views -----------------------------------------------------
    /// Compiled views engine (booted from the `[views]` section). `None` in
    /// harnesses that opt out: HTML routes and web-plane error views then
    /// degrade to JSON envelopes instead of failing the request.
    pub views: Option<Arc<keel_views::ViewsEngine>>,
    // --- MVVC runtime consumers (MVA-007 / MVA-008) ------------------------
    /// Declared read models + their installed stores (MVA-007). The
    /// reference boot registers `appointments_daily`; the store installs
    /// only when the boot has a model backend to project from — a boot
    /// without one keeps the declaration and the report page refuses
    /// honestly instead of rendering rows it never materialised.
    pub read_models: Arc<keel_models::ReadModelRegistry>,
    /// The live edge this boot hosts (MVA-008): hub, session registry,
    /// wire and the typed waiting-room sessions. `None` on a boot
    /// without views (no engine to re-render a live state through) — the
    /// live routes then fail closed and no transport mounts.
    pub live: Option<Arc<crate::mvvc_live::LiveEdge>>,
    // --- Wave 6 P3 i18n ----------------------------------------------------
    /// Boot-loaded message catalog (`lang/<locale>.toml`, `[i18n] paths`).
    /// Feeds the view `_locale`/`_lang` injections, localized
    /// `validation.<rule>` wording and notification string resolution;
    /// an empty catalog degrades every key to itself.
    pub messages: Arc<keel_foundation::MessageCatalog>,
    // --- Wave 2 error rendering -------------------------------------------
    /// Typed error → status/view/reportable registry plus per-code custom
    /// renderers. Shared with the boot `ServiceRegistry`, so modules extend
    /// this very Arc from `Provider::init` (`ErrorRenderProvider`).
    pub error_renders: Arc<keel_http::ErrorRenderRegistry>,
    /// `app.debug`: dev-only redacted detail on error bodies and views.
    pub debug: bool,
    /// `[http] problem_json`: RFC-7807 bodies for the api plane by default.
    pub problem_json: bool,
    // --- Wave 2 request/response layer ------------------------------------
    /// Queued-cookie value encryption (opt-in via `[http] encrypt_cookies`).
    /// `None` ships cookie values in the clear; `Some` seals every cookie
    /// queued through the cookie queue under a derived key.
    pub cookie_cipher: Option<Arc<keel_http::CookieCipher>>,
    /// Post-response (terminating) callbacks, shared with the boot
    /// `ServiceRegistry` so module providers register into this very Arc
    /// from `Provider::init` (`TerminatingProvider`).
    pub terminating: Arc<crate::edge::TerminatingHooks>,
    // --- Wave 2 routing edge -----------------------------------------------
    /// Signed-URL gate behind the `signed` middleware builtin: HMAC + TTL
    /// verification and one-time `once` redemption through the token store.
    /// `None` without an application key — a route declaring `signed` then
    /// refuses every request (fail-closed, 500) instead of passing unsigned.
    pub signed_urls: Option<Arc<keel_http::SignedGate>>,
    /// Control-plane tenant registry consulted by the host gate when a route
    /// declares `subdomain`: a matched subdomain resolves a record here and
    /// feeds it into tenant resolution (19-PARITY route host matching).
    pub tenants: Option<Arc<keel_tenancy::TenantService>>,
    // --- Wave 2 static assets ----------------------------------------------
    /// `public/` file resolver behind the router fallback (19-PARITY
    /// "Static assets"): declared routes always win, a file that
    /// canonicalizes inside the root is served, anything else renders the
    /// not-found path. `None` leaves the router without a fallback.
    pub static_files: Option<Arc<keel_http::StaticFiles>>,
    /// Vite build manifest (`public/build/manifest.json`) powering the
    /// `@asset("...")` URL helper in templates; `None` (no build yet)
    /// degrades to literal root-absolute URLs.
    pub assets: Option<Arc<keel_http::AssetManifest>>,
    // --- Wave 7 P4 security headers ----------------------------------------
    /// Resolved `[security.headers]` posture: layered outermost on
    /// web-plane graph routes only (19-PARITY "Security-headers
    /// middleware"); the api plane never reads it. `enabled = false` (the
    /// default) attaches nothing at all.
    pub security_headers: keel_http::SecurityHeaders,
    // --- Wave 7 P5 argon2 rehash-on-login -----------------------------------
    /// Resolved `[identity]` argon2 factors: register/reset hash with these,
    /// and a successful login rehashes a stored verifier whose embedded
    /// factors drift from them (19-PARITY "Argon2 rehash-on-login").
    pub password_params: keel_identity::PasswordParams,
    /// The timing-equalization dummy for unknown principals / missing
    /// credentials, built once per boot on first use at the SAME factors so
    /// docs/06's equalization claim holds after a factor change too.
    pub dummy_hash: Arc<std::sync::OnceLock<String>>,
    // --- Wave 7 P6 password policy ----------------------------------------
    /// Resolved `[auth.password_policy]`: register/password-reset enforce it
    /// directly and `graph_routes` feeds it to every dispatch context, so
    /// the Wave 4 `password` rule composable reads the same configured
    /// posture (19-PARITY "`[auth.password_policy]` config feeding the
    /// `password` rule composable").
    pub password_policy: keel_validation::PasswordPolicy,
    // --- Wave 7 P7 CSRF ----------------------------------------------------
    /// Resolved `[security.csrf]` posture: the double-submit guard is
    /// attached to web-plane graph routes ALWAYS (default-on — no flag or
    /// env; the section carries only skip paths), while the api plane
    /// attaches nothing and stays token-authenticated (19-PARITY "CSRF
    /// on-by-default for the web plane").
    pub csrf: keel_http::CsrfGuard,
    /// The `[mail]` failover chain behind the notifications `MailPort`
    /// (built at boot by `crate::mail`); `None` = no transport — the
    /// auth token flows skip delivery and dev/test keep `dev_token`.
    pub mail: Option<Arc<dyn keel_notifications::MailPort>>,
    /// Row 19: `[files]` limits + per-tenant quota ledger (harness: defaults, no quota).
    pub uploads: crate::upload_routes::UploadPolicy,
    /// Row 20: process identity + activation generation + canonical content
    /// digest, served by `/__runtime/status` for the no-rebuild proof.
    pub runtime: Arc<crate::runtime_status::RuntimeStatus>,
    /// C3 / MNC-037: the live wasm generation set — which plugin each module
    /// name serves, the stores a promoted generation is wired to, and the
    /// drain ceiling the activation edge waits under. Empty in harnesses that
    /// install their handlers directly on the boot bus.
    pub wasm: Arc<crate::wasm_runtime::WasmRuntime>,
}

impl AppState {
    /// The **tenant's** default locale (LF-078): a per-tenant setting, so a
    /// request that names no locale still renders in the tenant's language.
    ///
    /// The tenant registry is optional (degraded boot ✓) and a tenant
    /// without a locale has none ✓ — the resolution chain then falls through
    /// to `Accept-Language` ✓ and the configured default ✓.
    pub fn tenant_locale(&self, tenant: Option<keel_foundation::TenantId>) -> Option<String> {
        let tenants = self.tenants.as_ref()?;
        let tenant = tenant?;
        let record = tenants.store().by_id(tenant).ok().flatten()?;
        record.locale
    }

    /// Edge-layer configuration (queued cookies + terminating hooks) for
    /// `crate::edge::edge_mw`, applied last in `run()` so it wraps every
    /// route including the merged module/auth surfaces.
    pub fn edge_config(&self) -> crate::edge::EdgeConfig {
        crate::edge::EdgeConfig::new(Arc::clone(&self.terminating))
            .with_cipher(self.cookie_cipher.clone())
    }

    /// Wave 2 error rendering (the choke point every JSON edge goes through):
    /// the registry decides status, render path and reportability; reportable
    /// errors flow to observability here; `app.debug` adds redacted internal
    /// detail; per-code custom renderer output lands in `error.meta`.
    /// Report-only codes (`renderable = false`) keep the mapped status but
    /// serve the generic internal body.
    pub fn error_envelope(
        &self,
        err: &keel_foundation::AppError,
    ) -> (axum::http::StatusCode, Envelope<serde_json::Value>) {
        let plan = self.error_renders.plan(err);
        if plan.reportable {
            tracing::warn!(
                target: "kelson::error_render",
                code = %err.code,
                status = plan.status.as_u16(),
                category = ?err.category,
                message = %err.public_message,
                "reportable error surfaced to observability"
            );
        }
        let envelope = if plan.renderable {
            let mut envelope = Envelope::<serde_json::Value>::error(err);
            let mut error = envelope
                .error
                .take()
                .unwrap_or_else(|| keel_http::ErrorBody::from_app_error(err));
            if let Some(detail) = self.error_renders.detail(err) {
                error = error.with_detail(detail);
            }
            if self.debug {
                if let Some(detail) = debug_detail(err) {
                    error = error.with_debug(detail);
                }
            }
            envelope.error = Some(error);
            envelope
        } else {
            Envelope::<serde_json::Value>::error(&AppError::internal(
                err.internal.clone().unwrap_or_default(),
            ))
        };
        (plan.status, envelope)
    }

    /// `(status, envelope body)` tuple for the JSON edges.
    pub fn error_json(
        &self,
        err: &keel_foundation::AppError,
    ) -> (axum::http::StatusCode, Json<serde_json::Value>) {
        let (status, envelope) = self.error_envelope(err);
        (
            status,
            Json(serde_json::to_value(envelope).unwrap_or_default()),
        )
    }

    /// Wave 2 transport decision for an api-plane (or JSON-negotiating)
    /// error: RFC-7807 `application/problem+json` when the request's `Accept`
    /// header or the deployment default `[http] problem_json` asks for it,
    /// the Envelope otherwise. `instance` becomes the problem's `instance`.
    pub fn error_response(
        &self,
        err: &keel_foundation::AppError,
        headers: &axum::http::HeaderMap,
        instance: Option<&str>,
    ) -> axum::response::Response {
        let (status, envelope) = self.error_envelope(err);
        let accept = headers
            .get(axum::http::header::ACCEPT)
            .and_then(|v| v.to_str().ok());
        if keel_http::wants_problem(accept, self.problem_json) {
            let error = envelope
                .error
                .clone()
                .unwrap_or_else(|| keel_http::ErrorBody::from_app_error(err));
            return self.problem_response(status, &error, instance);
        }
        (
            status,
            Json(serde_json::to_value(envelope).unwrap_or_default()),
        )
            .into_response()
    }

    /// One RFC-7807 problem response: the status comes from the registry and
    /// `Content-Type` is replaced explicitly so the body never ships as
    /// `application/json`.
    pub fn problem_response(
        &self,
        status: axum::http::StatusCode,
        body: &keel_http::ErrorBody,
        instance: Option<&str>,
    ) -> axum::response::Response {
        let mut response = Json(keel_http::problem_json(status, body, instance)).into_response();
        *response.status_mut() = status;
        response.headers_mut().insert(
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderValue::from_static(keel_http::PROBLEM_JSON),
        );
        response
    }
}

/// `app.debug` detail for one error: the internal context run through the
/// logging redaction list (kernel default sensitive fields) plus the
/// correlation id. Callers gate this on `app.debug`; secrets never render.
pub fn debug_detail(err: &keel_foundation::AppError) -> Option<serde_json::Value> {
    let mut detail = serde_json::Map::new();
    if let Some(internal) = &err.internal {
        let fields: Vec<String> = keel_observability::DEFAULT_REDACTIONS
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        detail.insert(
            "internal".into(),
            serde_json::Value::String(keel_observability::redact_str(internal, &fields)),
        );
    }
    if let Some(correlation) = err.correlation {
        detail.insert(
            "correlation".into(),
            serde_json::json!(correlation.to_string()),
        );
    }
    if detail.is_empty() {
        None
    } else {
        Some(serde_json::Value::Object(detail))
    }
}

#[derive(Serialize)]
pub struct HealthBody {
    pub ok: bool,
    pub degraded: bool,
    pub reason: String,
}

#[derive(Serialize)]
pub struct FlagsBody {
    pub enabled: Vec<String>,
}

#[derive(Serialize)]
pub struct BootBody {
    pub name: &'static str,
    pub version: &'static str,
    pub services: Vec<String>,
    /// Runtime module lifecycle states (name → state), sorted for a stable
    /// surface. Empty on a harness boot (no host); every boot-tracked
    /// provider is Ready on a production host until an operator or the
    /// config poller transitions it (Row 16 wiring).
    pub modules: std::collections::BTreeMap<String, keel_lifecycle::ModuleState>,
}

#[derive(Serialize)]
pub struct RoutesBody {
    pub routes: Vec<RouteEntry>,
}

/// MNC-043: the capability the ops planes require — `/meta/*`, `/metrics`,
/// `/_dashboard*`. Not granted at login (same posture as
/// `platform.modules.manage`); an operator grants it through the access
/// snapshot. Health probes (`/healthz`, `/readyz`) stay public — liveness
/// must not depend on a session.
pub const OPS_READ_CAPABILITY: &str = "platform.ops.read";

/// MNC-043 capability gate shared by every ops handler. Takes the identity
/// `resolve_identity` derived (session cookie OR bearer PAT) — the revocable
/// check is the access snapshot, not the transport.
pub(crate) fn authorize_ops(
    state: &AppState,
    principal: keel_foundation::PrincipalId,
    tenant: Option<keel_foundation::TenantId>,
) -> Result<(), AppError> {
    let Some(tenant) = tenant else {
        return Err(AppError::denied(
            "ops planes require a tenant-scoped identity",
        ));
    };
    let Some(snapshot) = state.policy.snapshot(principal, tenant) else {
        return Err(AppError::denied("no active access snapshot"));
    };
    if !snapshot.capabilities.contains(OPS_READ_CAPABILITY) {
        return Err(AppError::denied(format!(
            "missing ops capability {OPS_READ_CAPABILITY}"
        )));
    }
    Ok(())
}

/// Session-transport shape for the plain meta handlers.
fn authorize_ops_session(
    state: &AppState,
    session: Option<&ResolvedSession>,
) -> Result<(), AppError> {
    let Some(session) = session else {
        return Err(AppError::unauthenticated());
    };
    authorize_ops(state, session.session.principal, session.session.tenant)
}

/// Revalidate the principal and (for tenant-plane work) its exact active
/// membership immediately before the host signs an execution context. This is
/// shared by HTTP, shell and one-shot CLI dispatch; the signature never turns
/// a stale identity snapshot into current authority.
fn validate_live_execution_identity(
    principals: &dyn keel_identity::PrincipalStore,
    memberships: &dyn keel_identity::MembershipStore,
    plane: keel_foundation::SecurityPlane,
    principal_id: keel_foundation::PrincipalId,
    tenant_id: Option<keel_foundation::TenantId>,
) -> Result<(), AppError> {
    // The reserved anonymous principal is not a stored identity: it is what a
    // caller without a credential executes as on a `public = true` route. It has
    // no row to go stale and no membership to revoke, so skip the two
    // stored-identity arms. The plane-consistency checks below still apply.
    let anonymous = principal_id == crate::host::anonymous_principal();
    if !anonymous
        && !principals
            .by_id(principal_id)?
            .is_some_and(|principal| principal.is_valid())
    {
        return Err(AppError::unauthenticated());
    }
    match (plane, tenant_id) {
        (keel_foundation::SecurityPlane::Tenant, None) => {
            return Err(AppError::denied(
                "tenant-plane execution requires a resolved tenant",
            ));
        }
        (keel_foundation::SecurityPlane::Platform, Some(_)) => {
            return Err(AppError::denied(
                "platform-plane execution must not carry a tenant context",
            ));
        }
        _ => {}
    }
    if let (false, Some(tenant_id)) = (anonymous, tenant_id) {
        if memberships.active_for(principal_id, tenant_id)?.is_none() {
            return Err(AppError::denied(
                "principal has no active membership in the resolved tenant",
            ));
        }
    }
    Ok(())
}

pub(crate) fn require_live_execution_identity(
    state: &AppState,
    plane: keel_foundation::SecurityPlane,
    principal_id: keel_foundation::PrincipalId,
    tenant_id: keel_foundation::TenantId,
) -> Result<(), AppError> {
    validate_live_execution_identity(
        state.principals.as_ref(),
        state.memberships.as_ref(),
        plane,
        principal_id,
        (plane == keel_foundation::SecurityPlane::Tenant).then_some(tenant_id),
    )
}

/// Check current database-backed identity authority for a session principal.
/// `Ok(false)` means the identity is known to be inactive; storage failures
/// remain errors so an outage never turns into anonymous access by accident.
fn session_authority_is_live(
    principals: &dyn keel_identity::PrincipalStore,
    memberships: &dyn keel_identity::MembershipStore,
    principal_id: keel_foundation::PrincipalId,
    tenant_id: Option<keel_foundation::TenantId>,
) -> Result<bool, AppError> {
    let Some(principal) = principals.by_id(principal_id)? else {
        return Ok(false);
    };
    if !principal.is_valid() {
        return Ok(false);
    }
    if let Some(tenant) = tenant_id {
        if memberships.active_for(principal_id, tenant)?.is_none() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Revalidate a session principal and tenant membership after session
/// middleware has attached `ResolvedSession` but before any route handler.
/// This covers handlers that consume the extension directly instead of
/// calling `graph_routes::resolve_identity`.
pub(crate) async fn live_session_authority(
    axum::extract::State(state): axum::extract::State<AppState>,
    mut request: axum::http::Request<axum::body::Body>,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let Some(resolved) = request
        .extensions()
        .get::<ResolvedSession>()
        .map(|value| value.session.clone())
    else {
        return next.run(request).await;
    };

    let validation = session_authority_is_live(
        state.principals.as_ref(),
        state.memberships.as_ref(),
        resolved.principal,
        resolved.tenant,
    );

    match validation {
        Ok(true) => {
            if let Some(tenant) = resolved.tenant {
                if !matches!(
                    state.env,
                    keel_config::Environment::Dev | keel_config::Environment::Test
                ) {
                    let hydrated = state
                        .authorization_hydrator
                        .as_ref()
                        .ok_or_else(|| {
                            AppError::persistence(
                                "durable authorization hydrator is not configured",
                            )
                        })
                        .and_then(|hydrator| {
                            hydrator.hydrate(resolved.principal, tenant).map(|_| ())
                        });
                    if let Err(error) = hydrated {
                        tracing::error!(%error, "session authorization rehydration failed; request rejected");
                        return state.error_json(&error).into_response();
                    }
                }
            }
            next.run(request).await
        }
        Ok(false) => {
            // Drop stale authority and revoke its server-side record before
            // allowing this request to continue anonymously. If persistence
            // cannot confirm deletion, fail closed: otherwise a replayed
            // cookie could become valid again after a transient membership or
            // principal-store recovery.
            let resolved_session = request.extensions_mut().remove::<ResolvedSession>();
            let clear_cookie = state
                .sessions
                .as_ref()
                .and_then(|middleware| middleware.clear_cookie().ok());
            let Some(resolved_session) = resolved_session else {
                let mut response = state
                    .error_json(&AppError::internal(
                        "session authority extension disappeared during validation",
                    ))
                    .into_response();
                if let Some(cookie) = clear_cookie {
                    response
                        .headers_mut()
                        .append(axum::http::header::SET_COOKIE, cookie);
                }
                return response;
            };
            let Some(middleware) = state.sessions.as_ref() else {
                let mut response = state
                    .error_json(&AppError::internal(
                        "session middleware is unavailable for revocation",
                    ))
                    .into_response();
                if let Some(cookie) = clear_cookie {
                    response
                        .headers_mut()
                        .append(axum::http::header::SET_COOKIE, cookie);
                }
                return response;
            };
            if let Err(error) = middleware.manager.destroy(&resolved_session.session.id) {
                tracing::error!(%error, "stale identity session could not be revoked; request rejected");
                let mut response = state.error_json(&error).into_response();
                if let Some(cookie) = clear_cookie {
                    response
                        .headers_mut()
                        .append(axum::http::header::SET_COOKIE, cookie);
                }
                return response;
            }
            let mut response = next.run(request).await;
            if let Some(cookie) = clear_cookie {
                response
                    .headers_mut()
                    .append(axum::http::header::SET_COOKIE, cookie);
            }
            response
        }
        Err(error) => state.error_json(&error).into_response(),
    }
}

pub fn router(state: AppState) -> Router {
    // MVA-008: the realtime transports mount only when this boot had the
    // `app.realtime` flag (dev/test default; prod off) AND installed the
    // live edge — a boot without views has no hub to stream from, and a
    // flag-off boot must expose no transport at all.
    let realtime = state
        .flags
        .read()
        .unwrap()
        .iter()
        .any(|flag| flag == "app.realtime");
    let live = state.live.clone();
    let router = Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/meta/boot", get(boot_meta))
        .route("/meta/flags", get(flags_meta))
        .route("/meta/routes", get(routes_meta))
        .route("/meta/slo", get(slo_meta))
        .route("/__runtime/status", get(crate::runtime_status::status_meta))
        .route("/_host/rollout", get(crate::runtime_status::rollout_meta))
        .route(
            "/_host/rollout/freeze",
            post(crate::runtime_status::rollout_freeze),
        )
        .route("/metrics", get(metrics_text))
        .route("/_dashboard", get(dashboard))
        // Wave 8 ADR 0009: the operational half — same `dashboard_enabled`
        // gate, shared identity resolution, views-or-JSON rendering.
        .route("/_dashboard/ops", get(crate::dashboard::ops_dashboard))
        // MVA-007: the read-model page and the bridged form page.
        .merge(crate::mvvc_pages::router())
        // MVA-008: the live page + session/channel endpoints.
        .merge(crate::mvvc_live::router())
        .route("/api/v1/demo/echo", post(demo_echo))
        .with_state(state.clone());
    if realtime {
        if let Some(edge) = live {
            // The SAME host-side channel-token authorizer the broadcast
            // surface issues against: a token grants exactly its channel.
            return router.merge(keel_realtime::realtime_router_authorized(
                edge.hub.clone(),
                state.presence.clone(),
                Arc::new(crate::broadcast_routes::ChannelTokenAuthorizer {
                    tokens: state.tokens.clone(),
                    principals: state.principals.clone(),
                }),
            ));
        }
    }
    router
}

// ----------------------------------------------------------- S10 endpoints

/// Prometheus text exposition (S10 B-17). Recording runs always; the route
/// only answers when the `app.metrics` flag is enabled, so the endpoint is
/// provable in tests without flipping global state.
/// The SLO report: the framework's declared objectives, their targets and
/// their current status.
///
/// The objectives name metrics the framework really records, so the status
/// is computed from the telemetry, never asserted.
async fn slo_meta(
    State(s): State<AppState>,
    session: Option<axum::extract::Extension<ResolvedSession>>,
) -> axum::response::Response {
    if let Err(err) = authorize_ops_session(&s, session.as_deref()) {
        return s.error_json(&err).into_response();
    }
    let report = keel_metrics::render_slo_report(&s.metrics.snapshot());
    let parsed: serde_json::Value =
        serde_json::from_str(&report).unwrap_or(serde_json::Value::Null);
    Json(Envelope::ok(parsed)).into_response()
}

async fn metrics_text(
    State(s): State<AppState>,
    headers: axum::http::HeaderMap,
    session: Option<axum::extract::Extension<ResolvedSession>>,
) -> axum::response::Response {
    // MNC-043: the exposition leaks uptime/degraded/queue census — gate it
    // unless the deployment explicitly opens `OPS_METRICS_PUBLIC`. Scrapers
    // authenticate with a bearer PAT through the shared identity resolver.
    if !s.ops_metrics_public {
        let identity = crate::graph_routes::resolve_identity(&s, &headers, session.as_deref());
        match identity {
            Ok((principal, tenant)) => {
                if let Err(err) = authorize_ops(&s, principal, tenant) {
                    return s.error_json(&err).into_response();
                }
            }
            Err(err) => return s.error_json(&err).into_response(),
        }
    }
    if !s.flags.read().unwrap().iter().any(|f| f == "app.metrics") {
        let err = AppError::not_found("metrics exposition disabled (enable flag app.metrics)");
        return s.error_json(&err).into_response();
    }
    s.metrics.set_gauge(
        "kelson_uptime_seconds",
        std::collections::BTreeMap::new(),
        s.booted_at.elapsed().as_secs_f64(),
    );
    s.metrics.set_gauge(
        "kelson_degraded",
        std::collections::BTreeMap::new(),
        if s.health.is_degraded() { 1.0 } else { 0.0 },
    );
    s.metrics.set_gauge(
        "kelson_routes_declared",
        std::collections::BTreeMap::new(),
        s.route_inventory.len() as f64,
    );
    // The SLO contract: the framework's declared objectives, their targets
    // and whether each one is currently missed. A platform team can hold
    // the framework to a number instead of to a vibe.
    let slo_gauges = keel_metrics::render_slo_gauges(&s.metrics.snapshot());
    // Wave 6 P8: the queue census (docs/19: queue depth/age/throughput
    // counters on /metrics) — snapshotted at scrape from the pool-gated
    // store. No durable store = the series stays absent rather than
    // reporting a lying zero.
    if let Some(queue) = &s.queue {
        if let Ok(snap) = queue.snapshot() {
            for (status, count) in [
                ("pending", snap.pending),
                ("running", snap.running),
                ("dead", snap.dead),
                ("succeeded", snap.succeeded),
            ] {
                let mut labels = std::collections::BTreeMap::new();
                labels.insert("status".to_string(), status.to_string());
                s.metrics
                    .set_gauge("kelson_queue_depth", labels, count as f64);
            }
            let oldest = snap
                .oldest_pending
                .map(|at| {
                    (time::OffsetDateTime::now_utc() - at)
                        .whole_seconds()
                        .max(0) as f64
                })
                .unwrap_or(0.0);
            s.metrics.set_gauge(
                "kelson_queue_oldest_age_seconds",
                std::collections::BTreeMap::new(),
                oldest,
            );
            // Throughput: the cumulative finished census — worker-side
            // finishes land in the SAME store, so both planes surface here.
            // A prune/clear can lower it; it is a store census, not an
            // event counter (13-OPERATIONS).
            for (outcome, count) in [("succeeded", snap.succeeded), ("dead", snap.dead)] {
                let mut labels = std::collections::BTreeMap::new();
                labels.insert("outcome".to_string(), outcome.to_string());
                s.metrics
                    .set_gauge("kelson_queue_finished", labels, count as f64);
            }
        }
    }
    let body = keel_metrics::render_prometheus(&s.metrics.snapshot()) + &slo_gauges;
    (
        [("content-type", "text/plain; version=0.0.4; charset=utf-8")],
        body,
    )
        .into_response()
}

/// Horizon-lite dashboard (S10 B-20): static page over the JSON meta/metrics
/// surface. Gated by `dashboard_enabled` (dev/test default; prod needs the
/// `app.dashboard` flag).
async fn dashboard(
    State(s): State<AppState>,
    session: Option<axum::extract::Extension<ResolvedSession>>,
) -> axum::response::Response {
    // MNC-043: the lite page renders against the same meta/metrics JSON
    // surface, so the same capability gates it.
    if !s.ops_meta_public {
        if let Err(err) = authorize_ops_session(&s, session.as_deref()) {
            return s.error_json(&err).into_response();
        }
    }
    if !s.dashboard_enabled {
        let err = AppError::not_found("dashboard disabled (enable flag app.dashboard)");
        return s.error_json(&err).into_response();
    }
    (
        [("content-type", "text/html; charset=utf-8")],
        crate::dashboard::DASHBOARD_HTML,
    )
        .into_response()
}

/// Metrics middleware (S10): counts every request and observes latency.
/// Attached OUTSIDE admission in lib.rs so rate-limit/maintenance/CSRF
/// rejections are counted too.
pub async fn record_metrics(
    State(s): State<AppState>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let method = req.method().to_string();
    let start = std::time::Instant::now();
    let response = next.run(req).await;
    let status_class = format!("{}xx", response.status().as_u16() / 100);
    let mut labels = std::collections::BTreeMap::new();
    labels.insert("method".to_string(), method);
    labels.insert("status_class".to_string(), status_class);
    s.metrics.inc("kelson_http_requests_total", labels, 1.0);
    // Sentinel registry histograms are name-keyed (ms unit) — per-method
    // breakdown stays on the labelled request counter.
    s.metrics.observe_ms(
        "kelson_http_request_duration_ms",
        start.elapsed().as_secs_f64() * 1000.0,
    );
    response
}

fn health_body(h: &SystemHealth) -> HealthBody {
    HealthBody {
        ok: !h.is_degraded(),
        degraded: h.is_degraded(),
        reason: h.reason.lock().unwrap().clone(),
    }
}

async fn healthz(State(s): State<AppState>) -> Json<Envelope<HealthBody>> {
    Json(Envelope::ok(HealthBody {
        ok: true,
        ..health_body(&s.health)
    }))
}

async fn readyz(State(s): State<AppState>) -> (axum::http::StatusCode, Json<serde_json::Value>) {
    if s.health.is_degraded() {
        let err = AppError::new(
            keel_foundation::codes::BOOT,
            keel_foundation::ErrorCategory::Internal,
            keel_foundation::Severity::Medium,
            keel_foundation::Retryability::Retryable,
            format!("degraded: {}", s.health.reason.lock().unwrap().clone()),
        );
        return (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::to_value(Envelope::<serde_json::Value>::error(&err)).unwrap()),
        );
    }
    // Module-level readiness (Row 16 wiring): a tracked module that is not
    // serving (Disabled, or mid-boot) fails readiness — Degraded still
    // counts as serving (docs/15-EXTENSION), and an empty registry (a
    // harness boot without a host) stays ready.
    let mut not_serving: Vec<String> = s
        .modules
        .read()
        .unwrap()
        .snapshot()
        .into_iter()
        .filter(|(_, state)| !state.is_serving())
        .map(|(name, _)| name)
        .collect();
    if !not_serving.is_empty() {
        not_serving.sort();
        let err = AppError::new(
            keel_foundation::codes::BOOT,
            keel_foundation::ErrorCategory::Internal,
            keel_foundation::Severity::Medium,
            keel_foundation::Retryability::Retryable,
            format!("module not serving: {}", not_serving.join(", ")),
        );
        return (
            axum::http::StatusCode::SERVICE_UNAVAILABLE,
            Json(serde_json::to_value(Envelope::<serde_json::Value>::error(&err)).unwrap()),
        );
    }
    (
        axum::http::StatusCode::OK,
        Json(serde_json::to_value(Envelope::ok(health_body(&s.health))).unwrap()),
    )
}

async fn boot_meta(
    State(s): State<AppState>,
    session: Option<axum::extract::Extension<ResolvedSession>>,
) -> axum::response::Response {
    // MNC-043: service inventory and module states are ops intelligence.
    if !s.ops_meta_public {
        if let Err(err) = authorize_ops_session(&s, session.as_deref()) {
            return s.error_json(&err).into_response();
        }
    }
    Json(Envelope::ok(BootBody {
        name: "kelson-demo",
        version: env!("CARGO_PKG_VERSION"),
        services: s.health.services.lock().unwrap().clone(),
        modules: s.modules.read().unwrap().snapshot().into_iter().collect(),
    }))
    .into_response()
}

async fn flags_meta(
    State(s): State<AppState>,
    session: Option<axum::extract::Extension<ResolvedSession>>,
) -> axum::response::Response {
    if !s.ops_meta_public {
        if let Err(err) = authorize_ops_session(&s, session.as_deref()) {
            return s.error_json(&err).into_response();
        }
    }
    Json(Envelope::ok(FlagsBody {
        enabled: s.flags.read().unwrap().clone(),
    }))
    .into_response()
}

async fn routes_meta(
    State(s): State<AppState>,
    session: Option<axum::extract::Extension<ResolvedSession>>,
) -> axum::response::Response {
    if !s.ops_meta_public {
        if let Err(err) = authorize_ops_session(&s, session.as_deref()) {
            return s.error_json(&err).into_response();
        }
    }
    Json(Envelope::ok(RoutesBody {
        routes: s.route_inventory.clone(),
    }))
    .into_response()
}

/// Dev/test-only golden path: dispatch demo.echo through the full engine pipeline.
async fn demo_echo(
    State(s): State<AppState>,
    Json(input): Json<serde_json::Value>,
) -> (axum::http::StatusCode, Json<serde_json::Value>) {
    if s.env.is_prod() || matches!(s.env, keel_config::Environment::Staging) {
        let err = AppError::denied("demo routes are disabled outside dev/test");
        return s.error_json(&err);
    }
    let op = OperationId::from_static("demo.echo");
    match s
        .bus
        .dispatch(dev_context().expect("dev context builds"), &op, input, None)
        .await
    {
        Ok(outcome) => (
            axum::http::StatusCode::OK,
            Json(serde_json::to_value(Envelope::ok(outcome.result)).unwrap()),
        ),
        Err(err) => s.error_json(&err),
    }
}

// ---------------------------------------------------------------------------
// Generation-swappable dispatch
// ---------------------------------------------------------------------------

use std::collections::HashMap;

use keel_context::ExecutionContext;
use keel_execution::{IdempotencyKey, OperationHandler, OperationOutcome};
use serde_json::Value;

/// One published generation: the operations it serves, mapped to their handlers.
type HandlerMap = HashMap<OperationId, Arc<dyn OperationHandler>>;

/// The bus every request resolves through: a boot-frozen [`CommandBus`] plus
/// the module generation currently published for dispatch.
///
/// `CommandBus` itself keeps exactly the shape the ledger records for it —
/// handlers populated at boot from compiled-in implementations and never
/// runtime-populated (`platform/docs/20-ARCHITECTURE-VERIFICATION.md`, claim 1).
/// What a live activation changes is *this* wrapper's cell, so a control-plane
/// activation publishes one complete aggregate instead of reaching into the
/// registry — the shape `ARCHITECTURE-CONTRACT.md` requires of that edge
/// (control plane -> release/config/module contracts; never private mutable
/// state of the serving process).
///
/// Resolution reads the cell **once** and clones the `Arc` out, which is what
/// gives the snapshot invariants their teeth: a request pins generation N for
/// its whole execution, so the generation it started on is the one it finishes
/// on, and the old generation stays alive for the calls already inside it while
/// new requests take the new one. Readers see the old complete map or the new
/// complete map — never a half-swapped mix, because the whole map is published
/// in a single write.
///
/// With nothing published the cell is empty and every lookup falls through to
/// the boot handlers, so dispatch is byte-for-byte the pre-swap behaviour.
pub struct DispatchBus {
    boot: Arc<CommandBus>,
    /// Host-only signer. The caller-facing API cannot nominate a trust root;
    /// the signer is pinned when the application graph is composed.
    context_issuer: Arc<ContextIssuer>,
    /// Live identity authorities are pinned into the same boundary as the
    /// signer. This prevents internal callers from asking the host to attest a
    /// stale or invented principal/tenant context merely by calling dispatch.
    principals: Arc<dyn keel_identity::PrincipalStore>,
    memberships: Arc<dyn keel_identity::MembershipStore>,
    active: std::sync::RwLock<Arc<HandlerMap>>,
    /// Operations a published generation has taken *away*.
    ///
    /// `CommandBus` has no removal, so the boot bus keeps every handler it was
    /// handed for the life of the process. Shadowing covers a capability the
    /// new generation still declares, but a module that drops a capability
    /// would otherwise keep serving the retired one through the fallthrough —
    /// so a publication records what it superseded, and lookup stops there.
    /// The `Arc`s stay owned by the boot bus; only their reachability goes.
    retired: std::sync::RwLock<std::collections::HashSet<OperationId>>,
    /// Serializes the activate sequence: stage (read-only), reserve the
    /// generation, publish, record. Without it two operators racing the same
    /// module could both pass their compare-and-swap at different values and
    /// then write their handlers in either order, leaving the winning
    /// generation number describing the losing plugin.
    activation: std::sync::Mutex<()>,
}

impl DispatchBus {
    /// The boot bus with no runtime generation published over it yet.
    pub fn new(
        boot: Arc<CommandBus>,
        context_issuer: Arc<ContextIssuer>,
        principals: Arc<dyn keel_identity::PrincipalStore>,
        memberships: Arc<dyn keel_identity::MembershipStore>,
    ) -> Self {
        Self {
            boot,
            context_issuer,
            principals,
            memberships,
            active: std::sync::RwLock::new(Arc::new(HashMap::new())),
            retired: std::sync::RwLock::new(std::collections::HashSet::new()),
            activation: std::sync::Mutex::new(()),
        }
    }

    /// Add `handler` to the published generation.
    ///
    /// Mirrors [`CommandBus::register`] — same duplicate refusal and message —
    /// so callers that used to register on the boot bus keep their contract.
    /// The whole map is written back in one step, so a reader sees the map
    /// with the handler or without it, never a partial insert.
    pub fn register(
        &self,
        handler: Arc<dyn OperationHandler>,
    ) -> Result<(), keel_foundation::AppError> {
        let op = handler.plan().operation.clone();
        let mut cell = self.active.write().unwrap_or_else(|e| e.into_inner());
        let mut map = (**cell).clone();
        if map.insert(op.clone(), handler).is_some() {
            return Err(AppError::internal(format!(
                "command handler registered twice: {op}"
            )));
        }
        *cell = Arc::new(map);
        Ok(())
    }

    /// The handler serving `operation` right now, pinned for the caller.
    ///
    /// The published map is read a single time and the handle cloned out of it;
    /// the `Arc` therefore outlives any swap that lands mid-request.
    pub fn handler(&self, operation: &OperationId) -> Option<Arc<dyn OperationHandler>> {
        let active = self.active.read().unwrap_or_else(|e| e.into_inner());
        if let Some(handler) = active.get(operation) {
            return Some(Arc::clone(handler));
        }
        drop(active);
        if self
            .retired
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains(operation)
        {
            // A generation published this operation away: no boot fallthrough.
            return None;
        }
        self.boot.handler(operation)
    }

    /// Every operation the current generation serves.
    ///
    /// Unchanged from the boot bus until a generation is published: an empty
    /// cell is not a degenerate "no operations", it is "nothing swapped".
    pub fn operations(&self) -> Vec<OperationId> {
        let active = self.active.read().unwrap_or_else(|e| e.into_inner());
        let retired = self.retired.read().unwrap_or_else(|e| e.into_inner());
        if active.is_empty() && retired.is_empty() {
            drop(active);
            drop(retired);
            return self.boot.operations();
        }
        let mut ops: Vec<OperationId> = self
            .boot
            .operations()
            .into_iter()
            .filter(|op| !retired.contains(op))
            .collect();
        ops.extend(
            active
                .keys()
                .filter(|op| !ops.contains(op))
                .cloned()
                .collect::<Vec<_>>(),
        );
        ops.sort();
        ops.dedup();
        ops
    }

    /// Publish `map` as the serving generation in one write.
    ///
    /// Callers hand in a whole map rather than mutating entries: the write is
    /// the commit, and it is the only thing that changes what dispatch resolves.
    /// Operations absent from `map` keep their boot handlers, so a generation
    /// re-points what it owns without going dark on anything else.
    pub fn publish(&self, map: HandlerMap) {
        let mut cell = self.active.write().unwrap_or_else(|e| e.into_inner());
        *cell = Arc::new(map);
    }

    /// The guard an activation holds across stage → reserve → publish → record.
    ///
    /// Everything between taking it and dropping it happens while no other
    /// activation can interleave, which is what makes the generation
    /// compare-and-swap on the status surface describe *this* publication
    /// rather than the one that happened to land between the two calls.
    pub fn activation_guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.activation.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Publish `handlers` as `module`'s serving generation in one write.
    ///
    /// The module's own operations — every one this cell holds for it — are
    /// replaced wholesale, so a generation that drops a capability stops
    /// serving it rather than leaving a hole the boot bus would fill. Ops the
    /// boot bus owns for the module are recorded as retired for the same
    /// reason: they are unreachable afterwards, not still-wired. Everything
    /// outside `module`'s namespace is untouched, and readers see the whole
    /// aggregate before the write or the whole aggregate after it.
    pub fn publish_module(&self, module: &str, handlers: Vec<Arc<dyn OperationHandler>>) {
        let prefix = format!("{module}.");
        let mut cell = self.active.write().unwrap_or_else(|e| e.into_inner());
        let mut retired = self.retired.write().unwrap_or_else(|e| e.into_inner());
        for op in self.boot.operations() {
            if op.as_str().starts_with(&prefix) {
                retired.insert(op);
            }
        }
        let mut map = (**cell).clone();
        map.retain(|operation, _| !operation.as_str().starts_with(&prefix));
        for handler in handlers {
            map.insert(handler.plan().operation.clone(), handler);
        }
        *cell = Arc::new(map);
    }

    /// Dispatch through the current generation's handler.
    pub async fn dispatch(
        &self,
        ctx: Arc<ExecutionContext>,
        operation: &OperationId,
        input: Value,
        key: Option<IdempotencyKey>,
    ) -> Result<OperationOutcome, keel_foundation::AppError> {
        let handler = self
            .handler(operation)
            .ok_or_else(|| AppError::not_found(format!("operation {operation}")))?;
        // This method is the final host ingress boundary, not a blind signer.
        // Re-check the live principal and exact tenant membership immediately
        // before signing, regardless of which internal route/CLI caller invoked
        // it. Platform contexts are tenantless; tenant contexts must carry an
        // active membership; edge contexts may be tenantless or tenant-bound.
        validate_live_execution_identity(
            self.principals.as_ref(),
            self.memberships.as_ref(),
            ctx.plane,
            ctx.principal.id,
            ctx.tenant.as_ref().map(|tenant| tenant.id),
        )?;
        // The issuer accepts only builder-origin contexts; the Engine verifies
        // the signature, audience, expiry, snapshot and cluster replay nonce
        // against its boot-pinned verifier before the handler may run.
        let signed = self.context_issuer.sign_context(ctx.as_ref())?;
        let verified = self.boot.verify_context(signed).await?;
        self.boot
            .dispatch_handler_verified(&handler, &verified, input, key)
            .await
    }
}

#[cfg(test)]
mod session_authority_tests {
    use super::*;
    use keel_foundation::{MembershipId, PrincipalId, TenantId};
    use keel_identity::{
        InMemoryMembershipStore, InMemoryPrincipalStore, Membership, MembershipStatus,
        MembershipStore, Principal, PrincipalStatus, PrincipalStore,
    };
    use time::OffsetDateTime;

    fn principal(status: PrincipalStatus, id: PrincipalId) -> Principal {
        Principal {
            id,
            status,
            email: None,
            phone: None,
            email_verified_at: None,
            created_at: OffsetDateTime::now_utc(),
        }
    }

    #[test]
    fn active_session_requires_live_principal_and_live_tenant_membership() {
        let principals = InMemoryPrincipalStore::new();
        let memberships = InMemoryMembershipStore::new();
        let principal_id = PrincipalId::new();
        let tenant_id = TenantId::new();
        principals
            .create(principal(PrincipalStatus::Active, principal_id))
            .unwrap();
        memberships
            .grant(Membership {
                id: MembershipId::new(),
                principal_id,
                tenant_id,
                status: MembershipStatus::Active,
                joined_at: OffsetDateTime::now_utc(),
            })
            .unwrap();

        assert!(session_authority_is_live(
            &principals,
            &memberships,
            principal_id,
            Some(tenant_id),
        )
        .unwrap());
        assert!(!session_authority_is_live(
            &principals,
            &memberships,
            principal_id,
            Some(TenantId::new()),
        )
        .unwrap());

        principals
            .update_status(principal_id, PrincipalStatus::Suspended)
            .unwrap();
        assert!(!session_authority_is_live(
            &principals,
            &memberships,
            principal_id,
            Some(tenant_id),
        )
        .unwrap());
    }

    #[test]
    fn active_principal_without_tenant_scope_does_not_invent_membership() {
        let principals = InMemoryPrincipalStore::new();
        let memberships = InMemoryMembershipStore::new();
        let principal_id = PrincipalId::new();
        principals
            .create(principal(PrincipalStatus::Active, principal_id))
            .unwrap();
        assert!(session_authority_is_live(&principals, &memberships, principal_id, None,).unwrap());
        assert!(
            !session_authority_is_live(&principals, &memberships, PrincipalId::new(), None,)
                .unwrap()
        );
    }

    /// The anonymous principal exists only for `public = true` routes, so it
    /// must clear the live-identity gate without a stored row. Any other
    /// credential-less id must still be rejected, and the plane invariants
    /// must survive the exemption.
    #[test]
    fn anonymous_clears_the_gate_but_a_stranger_does_not() {
        let principals = InMemoryPrincipalStore::new();
        let memberships = InMemoryMembershipStore::new();
        let tenant = TenantId::new();

        validate_live_execution_identity(
            &principals,
            &memberships,
            keel_foundation::SecurityPlane::Tenant,
            crate::host::anonymous_principal(),
            Some(tenant),
        )
        .expect("the anonymous principal needs no stored row or membership");

        assert_eq!(
            validate_live_execution_identity(
                &principals,
                &memberships,
                keel_foundation::SecurityPlane::Tenant,
                PrincipalId::new(),
                Some(tenant),
            )
            .unwrap_err()
            .to_string(),
            "[AUTH_UNAUTHENTICATED] authentication required",
        );

        // The exemption does not waive the plane invariants.
        validate_live_execution_identity(
            &principals,
            &memberships,
            keel_foundation::SecurityPlane::Tenant,
            crate::host::anonymous_principal(),
            None,
        )
        .expect_err("tenant-plane execution still demands a resolved tenant");
    }
}
