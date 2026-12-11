//! HTTP authentication flows (S7 C2/B-02): register / login / logout / me /
//! password reset, served on the platform plane. Login installs the principal's
//! access snapshot into the policy engine and issues a session cookie (browser)
//! or a hashed PAT (API client, `mode = "token"` or sessions disabled).
//!
//! Authentication defaults to hashed PATs and revocable server sessions.
//! Optional inbound HS256 JWT interoperability is enabled only by the
//! explicit `app.jwt` host feature and requires durable revocation storage.

use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use eghil_foundation::{AppError, PrincipalId, TenantId};
use eghil_http::{Envelope, ResolvedSession};
use eghil_identity::{
    hash_password_with, verify_credential, CredentialValue, Principal, PrincipalStatus,
};
use eghil_policy::AccessSnapshot;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::routes::AppState;

const PAT_TTL: Duration = Duration::days(30);
const RESET_TTL: Duration = Duration::minutes(30);
/// B-23: email verification redemption window (email links need room).
const VERIFY_TTL: Duration = Duration::minutes(60);
const LOGIN_BURST: u32 = 5;
const LOGIN_REFILL_PER_SEC: f64 = 5.0 / 60.0;
const SOURCE_CREDENTIAL_BURST: u32 = 60;
const SOURCE_CREDENTIAL_REFILL_PER_SEC: f64 = 1.0;
const IDENTITY_CREDENTIAL_BURST: u32 = 10;
const IDENTITY_CREDENTIAL_REFILL_PER_SEC: f64 = 10.0 / 300.0;
const MAX_LOGIN_IDENTIFIER_BYTES: usize = 254;

// ------------------------------------------------------------ throttling

/// MNC-004: client key for the credential throttle (login/register/confirm).
/// The identifier is folded into a digest before it reaches the shared store,
/// so raw emails, tokens and principal IDs are never retained as Redis keys.
fn throttle_client(
    headers: &HeaderMap,
    trusted: &eghil_http::TrustedProxies,
    peer: Option<std::net::IpAddr>,
) -> String {
    eghil_http::client_key_with_peer(headers, trusted, peer)
}

/// Shared credential throttle. Backend failures produce 503 (not 429) and
/// never downgrade to process-local state. The source IP is derived from the
/// accepted socket; forwarding headers are trusted only from a configured
/// immediate proxy peer.
fn credential_throttle_dimensions(
    source_identity: &str,
    identifier: &str,
) -> [(String, u32, f64); 3] {
    let normalized_identifier = identifier.to_lowercase();
    let pair_material = format!("{source_identity}|{normalized_identifier}");
    [
        (
            format!(
                "auth:identity:v1:{}",
                eghil_tokens::sha256_hex(&normalized_identifier)
            ),
            IDENTITY_CREDENTIAL_BURST,
            IDENTITY_CREDENTIAL_REFILL_PER_SEC,
        ),
        (
            format!(
                "auth:source:v1:{}",
                eghil_tokens::sha256_hex(source_identity)
            ),
            SOURCE_CREDENTIAL_BURST,
            SOURCE_CREDENTIAL_REFILL_PER_SEC,
        ),
        (
            format!("auth:pair:v2:{}", eghil_tokens::sha256_hex(&pair_material)),
            LOGIN_BURST,
            LOGIN_REFILL_PER_SEC,
        ),
    ]
}

pub(crate) async fn credential_throttle_allowed(
    state: &AppState,
    headers: &HeaderMap,
    peer: Option<std::net::IpAddr>,
    identifier: &str,
) -> Result<bool, axum::response::Response> {
    if identifier.is_empty()
        || identifier.len() > MAX_LOGIN_IDENTIFIER_BYTES
        || identifier.chars().any(char::is_control)
    {
        return Err(envelope(
            state,
            &AppError::validation("invalid credential throttle identity"),
        )
        .into_response());
    }
    let source_identity = throttle_client(headers, &state.trusted_proxies, peer);
    // Three independent dimensions prevent source rotation from bypassing
    // account controls and prevent an attacker from exhausting one account's
    // quota from consuming the source-wide budget for every other account.
    // No raw address, email, token or principal identifier reaches Redis.
    for (key, capacity, refill_per_sec) in
        credential_throttle_dimensions(&source_identity, identifier)
    {
        match state
            .throttle_store
            .take(&key, capacity, refill_per_sec)
            .await
        {
            Ok(true) => {}
            Ok(false) => return Ok(false),
            Err(error) => {
                tracing::error!(error = %error, "credential throttle backend failed closed");
                let (_, body) = envelope(
                    state,
                    &AppError::persistence("rate-limit service is temporarily unavailable"),
                );
                return Err((StatusCode::SERVICE_UNAVAILABLE, body).into_response());
            }
        }
    }
    Ok(true)
}

// ------------------------------------------------------------ helpers

/// Wave 2 error rendering: the shared registry decides status/reportability,
/// `app.debug` adds redacted detail and per-code renderers contribute meta —
/// one choke point for every auth-plane error.
fn envelope(state: &AppState, err: &AppError) -> (StatusCode, Json<serde_json::Value>) {
    state.error_json(err)
}

fn unauthenticated() -> AppError {
    AppError::unauthenticated()
}

/// Equalized-timing dummy under the CURRENT `[identity]` factors: built once
/// per boot on first use, so an unknown principal or missing credential pays
/// the same argon2 work factor as a real converged-password check (docs/06
/// "login timing equalization" — it holds after a factor change too).
pub(crate) fn dummy_hash(state: &AppState) -> String {
    state
        .dummy_hash
        .get_or_init(|| {
            hash_password_with(
                &state.password_params,
                &CredentialValue::new("kelson-dummy-password-for-timing"),
            )
            .expect("argon2 works")
        })
        .clone()
}

fn validate_email(email: &str) -> Result<String, AppError> {
    let email = email.trim().to_lowercase();
    let at = email.find('@').filter(|i| *i > 0);
    let dot = email.rfind('.');
    if email.len() > 254 || at.is_none() || dot.is_none_or(|d| d <= at.unwrap_or(0) + 1) {
        return Err(AppError::validation("email must be a valid address"));
    }
    Ok(email)
}

/// Wave 7 P6: register and password-reset enforce the configured
/// `[auth.password_policy]` (the same policy the `password` rule composable
/// reads), plus the hard 128-byte size cap the policy does not carry.
fn validate_password(
    password: &str,
    policy: &eghil_validation::PasswordPolicy,
) -> Result<(), AppError> {
    if password.len() > 128 {
        return Err(AppError::validation(
            "password must be 128 characters or fewer",
        ));
    }
    if let Some(failure) = policy.failure(password) {
        return Err(AppError::validation(format!("password {failure}")));
    }
    Ok(())
}

/// Tenant selector: explicit uuid, the literal `dev`, or the environment
/// default. Prod has no default (callers must be explicit).
pub(crate) fn resolve_tenant(state: &AppState, raw: Option<&str>) -> Result<TenantId, AppError> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => state
            .default_tenant_id
            .ok_or_else(|| AppError::validation("tenant is required in this environment")),
        Some(value) => {
            if let Ok(id) = uuid::Uuid::parse_str(value) {
                return Ok(TenantId::from_uuid(id));
            }
            if value == "dev" {
                return state.default_tenant_id.ok_or_else(|| {
                    AppError::validation("tenant 'dev' is not configured in this environment")
                });
            }
            Err(AppError::validation("tenant must be a uuid or 'dev'"))
        }
    }
}

/// Public registration is a tenant-authority operation because this endpoint
/// creates an ACTIVE membership edge. Arbitrary self-service tenant selection
/// is limited to isolated Dev/Test environments. Staging/Prod require a
/// separate tenant-controlled invitation or enrollment workflow; an
/// arbitrary caller-supplied tenant UUID is never proof of authority.
fn resolve_registration_tenant(
    env: &eghil_config::Environment,
    default_tenant: Option<TenantId>,
    raw: Option<&str>,
) -> Result<TenantId, AppError> {
    if !matches!(
        env,
        eghil_config::Environment::Dev | eghil_config::Environment::Test
    ) {
        return Err(AppError::denied(
            "public self-service registration cannot grant tenant membership outside dev/test; use a tenant-issued invitation",
        ));
    }
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        None => default_tenant
            .ok_or_else(|| AppError::validation("tenant is required in this environment")),
        Some("dev") => default_tenant.ok_or_else(|| {
            AppError::validation("tenant 'dev' is not configured in this environment")
        }),
        Some(value) => uuid::Uuid::parse_str(value)
            .map(TenantId::from_uuid)
            .map_err(|_| AppError::validation("tenant must be a uuid or 'dev'")),
    }
}

/// Install (or refresh) the principal's access snapshot so the policy engine
/// can authorize subsequent dispatches without re-hydration. Wave 1: the
/// field-level installer is shared with the graph edge's JWT hydration path
/// (EdgeAuth), which holds the policy engine + capability list directly.
///
/// MNC-001 trust boundary: the snapshot is installed ONLY when an ACTIVE
/// membership row exists for this (principal, tenant) pair. No authenticated
/// principal enters a tenant the membership store has never granted.
pub(crate) fn install_access_snapshot(
    state: &AppState,
    principal: PrincipalId,
    tenant: TenantId,
) -> Result<(), AppError> {
    if matches!(
        state.env,
        eghil_config::Environment::Dev | eghil_config::Environment::Test
    ) {
        return install_snapshot_fields(
            &state.policy,
            &state.granted_capabilities,
            state.memberships.as_ref(),
            principal,
            tenant,
        );
    }
    let hydrator = state
        .authorization_hydrator
        .as_ref()
        .ok_or_else(|| AppError::persistence("durable authorization hydrator is not configured"))?;
    hydrator.hydrate(principal, tenant).map(|_| ())
}

/// Local-dispatch bootstrap (`kelson call`, the REPL): grant the dev/test
/// operator's membership edge when it does not exist yet. Running the CLI in
/// the environment IS the local trust act; the HTTP edge never grants here —
/// only `POST /auth/register` does.
pub(crate) fn ensure_local_membership(
    state: &AppState,
    principal: PrincipalId,
    tenant: TenantId,
) -> Result<(), AppError> {
    if state.memberships.find(principal, tenant)?.is_some() {
        return Ok(());
    }
    state.memberships.grant(eghil_identity::Membership {
        id: eghil_foundation::MembershipId::new(),
        principal_id: principal,
        tenant_id: tenant,
        status: eghil_identity::MembershipStatus::Active,
        joined_at: OffsetDateTime::now_utc(),
    })?;
    Ok(())
}

/// Field-level snapshot installer (policy engine + granted capabilities).
/// The membership bit is NOT a caller claim: it is read from the store for
/// this exact `(principal, tenant)` pair, and an inactive pair refuses the
/// install. Every caller therefore goes through the same grant-backed gate.
pub fn install_snapshot_fields(
    policy: &eghil_policy::PolicyEngine,
    granted_capabilities: &[String],
    memberships: &dyn eghil_identity::MembershipStore,
    principal: PrincipalId,
    tenant: TenantId,
) -> Result<(), AppError> {
    let membership_active = memberships.active_for(principal, tenant)?.is_some();
    if !membership_active {
        return Err(AppError::denied("no active membership for this tenant"));
    }
    policy.install_snapshot(AccessSnapshot {
        principal_id: principal,
        tenant_id: tenant,
        membership_active,
        capabilities: granted_capabilities.iter().cloned().collect(),
        // No scope grants are hydrated by this installer; an empty set is
        // intentional default-deny, never an invented root/tenant-wide grant.
        capability_condition_sets: std::collections::BTreeMap::new(),
        valid_until: None,
        scope_paths: std::collections::BTreeSet::new(),
        authorization_revision: policy.revision(),
        feature_revision: policy.current_feature_revision(),
        module_revision: policy.current_module_revision(),
        computed_at: OffsetDateTime::now_utc(),
    });
    Ok(())
}

#[derive(Debug, Serialize)]
struct AuthData {
    principal_id: String,
    tenant_id: String,
    mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    token: Option<String>,
}
// ------------------------------------------------------------ endpoints

#[derive(Debug, Deserialize)]
struct RegisterBody {
    email: String,
    password: String,
    #[serde(default)]
    tenant: Option<String>,
    /// "token" also issues a PAT alongside the session.
    #[serde(default)]
    mode: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LoginBody {
    /// Email identity (phone identities later).
    identifier: String,
    password: String,
    #[serde(default)]
    tenant: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    /// Wave 4 Phase 7 remember-me (docs/19 L220): prolongs the issued
    /// cookie to `SessionPolicy::remember_ttl` (30 days) and records
    /// `remember: true` in the session bag.
    #[serde(default)]
    remember: bool,
}

#[derive(Debug, Deserialize)]
struct ResetRequestBody {
    email: String,
}

#[derive(Debug, Deserialize)]
struct ResetCompleteBody {
    token: String,
    password: String,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me))
        .route("/auth/confirm", post(confirm))
        .route("/auth/password-reset/request", post(reset_request))
        .route("/auth/password-reset/complete", post(reset_complete))
        .route(
            "/auth/email-verification/request",
            post(verification_request),
        )
        .route(
            "/auth/email-verification/confirm",
            post(verification_confirm),
        )
        .with_state(state)
}

fn principal_json(p: &Principal) -> serde_json::Value {
    serde_json::json!({
        "principal_id": p.id.to_string(),
        "email": p.email,
        "email_verified_at": p.email_verified_at.map(|t| {
            t.format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default()
        }),
        "status": match p.status {
            PrincipalStatus::Active => "active",
            PrincipalStatus::Suspended => "suspended",
            PrincipalStatus::Deleted => "deleted",
        },
    })
}

/// Complete the credential handshake shared by register + login: snapshot
/// install, then session cookie and/or PAT issuance. `remember` (login only)
/// prolongs the cookie to the policy's remember window and records the flag
/// in the session bag (Wave 4 Phase 7).
fn finish_login(
    state: &AppState,
    principal: PrincipalId,
    tenant: TenantId,
    want_token: bool,
    remember: bool,
    incoming: Option<&ResolvedSession>,
) -> Result<(AuthData, Option<axum::http::HeaderValue>), AppError> {
    install_access_snapshot(state, principal, tenant)?;
    // Session-fixation defense: any session the client presented BEFORE
    // authenticating (possibly attacker-planted) is destroyed before the
    // fresh authenticated session id is issued.
    if let Some(mw) = &state.sessions {
        if let Some(resolved) = incoming {
            mw.manager.destroy(&resolved.session.id)?;
        }
    }
    let mut data = AuthData {
        principal_id: principal.to_string(),
        tenant_id: tenant.to_string(),
        mode: "session",
        token: None,
    };
    let mut cookie = None;
    if let Some(mw) = &state.sessions {
        let session = mw.manager.start(principal, Some(tenant), mw.now())?;
        let post_create = (|| -> Result<(), AppError> {
            if remember {
                // Bag first: the cookie value is id-only, so ordering is free.
                mw.manager
                    .put(&session.id, "remember", serde_json::json!(true))?;
                cookie =
                    Some(mw.issue_cookie_with_max_age(&session, mw.manager.policy().remember_ttl)?);
            } else {
                cookie = Some(mw.issue_cookie(&session)?);
            }
            if want_token {
                // LF-056: PAT abilities are always derived from server-side
                // grants. If issuance fails, the just-created session is
                // destroyed before returning an error; no half-login remains.
                let issued = state.tokens.issue_with_abilities(
                    principal,
                    eghil_tokens::TokenPurpose::Api,
                    PAT_TTL,
                    Some(format!("tenant:{}", tenant)),
                    state.granted_capabilities.clone(),
                )?;
                data.mode = "session+token";
                data.token = Some(issued.plaintext);
            }
            Ok(())
        })();
        if let Err(error) = post_create {
            // Fail closed on cleanup failure too: the caller must not receive
            // a normal login error while an authenticated server session may
            // still be live.
            mw.manager.destroy(&session.id).map_err(|_| {
                AppError::internal("login failed and newly created session could not be revoked")
            })?;
            return Err(error);
        }
    } else {
        let issued = state.tokens.issue(
            principal,
            eghil_tokens::TokenPurpose::Api,
            PAT_TTL,
            Some(format!("tenant:{}", tenant)),
        )?;
        data.mode = "token";
        data.token = Some(issued.plaintext);
    }
    Ok((data, cookie))
}

/// MNC-005 (enumeration half): what registration reports.
///
/// One shape for every address — the body carries nothing that varies with
/// whether the account existed a moment ago (no principal id, no token, no
/// cookie). Dev/test fetch their verification token from
/// `POST /auth/verify-request`, which is enumeration-safe on its own terms.
#[derive(Debug, Serialize)]
struct RegisterData {
    sent: bool,
}

/// MNC-005: issue the address's verification token and hand the mail to the
/// runtime — OFF the response path.
///
/// The handler never awaits this: SMTP latency and transport failure stay
/// out of the answer, so the mail channel cannot become a second oracle (a
/// slow send for a taken address would have said so on its own). Failure is
/// logged and changes nothing — the caller has already been told the same
/// thing either way, and `POST /auth/verify-request` re-issues on demand.
///
/// Both sides of the register branch queue this: the address owner gets the
/// same mail and the same work happens, whichever branch ran.
fn queue_verification_mail(state: &AppState, email: &str, principal: PrincipalId) {
    let issued = match state.tokens.issue(
        principal,
        eghil_tokens::TokenPurpose::Verify,
        VERIFY_TTL,
        None,
    ) {
        Ok(issued) => issued,
        Err(error) => {
            // Server-side only: the response is already on its uniform way.
            tracing::warn!(target: "auth::mail", %email, %error, "verification token not issued");
            return;
        }
    };
    let Some(port) = state.mail.clone() else {
        tracing::debug!(target: "auth::mail", %email, "no mail port configured; verification not delivered");
        return;
    };
    let msg = eghil_notifications::NotifyMessage {
        channel: eghil_notifications::Channel::Email,
        to: email.to_string(),
        template: format!(
            "Confirm this address is yours.\n\n\
             Verification token (single use, valid {} minutes):\n\n{}",
            VERIFY_TTL.whole_minutes(),
            issued.plaintext
        ),
        vars: std::collections::BTreeMap::new(),
        tenant_id: state.default_tenant_id,
        locale: None,
    };
    let subject = String::from("Verify your email address");
    tokio::spawn(async move {
        match tokio::task::spawn_blocking(move || port.send(&msg, &subject)).await {
            Ok(Ok(())) => tracing::info!(target: "auth::mail", "verification mail delivered"),
            Ok(Err(error)) => {
                tracing::warn!(target: "auth::mail", %error, "verification mail delivery failed")
            }
            Err(error) => {
                tracing::warn!(target: "auth::mail", %error, "verification mail task failed")
            }
        }
    });
}

/// MNC-005 (enumeration half): registration answers ONE answer.
///
/// The old contract spoke the answer out loud: a fresh address landed
/// `200` with a session, a taken one landed `409 "an account with this
/// email already exists"` — and instantly, where the create path paid an
/// Argon2 hash, so the clock said it even if the body had not. Three
/// channels, one account oracle.
///
/// Now every caller-controlled input is settled BEFORE the branch (a bad
/// password, malformed address or unknown tenant answers identically
/// either way), the Argon2 work is paid once on BOTH sides, the mail
/// leaves off the response path, and the answer is a single
/// `202 Accepted` carrying the same body and no session — the session is
/// what `/auth/login` issues, and that step reveals nothing the caller
/// did not already know. Registration is two steps now; only the first is
/// free of information.
async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<axum::extract::Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    Json(body): Json<RegisterBody>,
) -> impl IntoResponse {
    if !state.registration_open {
        let err = AppError::denied("registration is disabled in this environment");
        return envelope(&state, &err).into_response();
    }
    // MNC-005: registration pays the SAME credential throttle as login,
    // keyed per email. Without it, `/auth/register` ran one Argon2 hash per
    // unauthenticated request — a free CPU-DoS amplifier (and an account-
    // creation spawner). Throttled attempts never reach the hash.
    match credential_throttle_allowed(
        &state,
        &headers,
        peer.map(|value| value.0 .0.ip()),
        &body.email,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => {
            return envelope(
                &state,
                &AppError::cap_limit("too many registration attempts; retry later"),
            )
            .into_response()
        }
        Err(response) => return response,
    }
    let accepted = (|| -> Result<PrincipalId, AppError> {
        // Everything the CALLER controls settles here — before the branch,
        // so validation itself can never tell a taken address from a free
        // one by answering differently.
        let email = validate_email(&body.email)?;
        validate_password(&body.password, &state.password_policy)?;
        let tenant = resolve_registration_tenant(
            &state.env,
            state.default_tenant_id,
            body.tenant.as_deref(),
        )?;
        // The hash is computed ONCE, before the branch: the free-address
        // path stores it, the taken-address path pays the same Argon2 work
        // and drops it (the dummy-hash equalization login already uses,
        // under the CURRENT `[identity]` factors). What remains after the
        // branch is store work — milliseconds against Argon2's, and the
        // same kind on both sides.
        let hash = hash_password_with(
            &state.password_params,
            &CredentialValue::new(&body.password),
        )?;
        tracing::debug!(
            target: "auth::register",
            mode = body.mode.as_deref().unwrap_or("session"),
            "registration settled its inputs"
        );
        let now = OffsetDateTime::now_utc();
        let (owner, existing) = match state.principals.by_email(&email)? {
            Some(existing) => (existing, true),
            None => {
                let principal = state.principals.create(Principal {
                    id: PrincipalId::new(),
                    status: PrincipalStatus::Active,
                    email: Some(email.clone()),
                    phone: None,
                    email_verified_at: None,
                    created_at: now,
                })?;
                state.credentials.create(eghil_identity::Credential {
                    id: uuid::Uuid::now_v7(),
                    principal_id: principal.id,
                    kind: eghil_identity::CredentialKind::PasswordArgon2,
                    secret_hash: CredentialValue::new(hash),
                    created_at: now,
                    expires_at: None,
                })?;
                // MNC-001: self-service registration CREATES the membership
                // edge into the (dev/default) tenant it names — the only
                // HTTP path that grants. Later logins are gated on it.
                state.memberships.grant(eghil_identity::Membership {
                    id: eghil_foundation::MembershipId::new(),
                    principal_id: principal.id,
                    tenant_id: tenant,
                    status: eghil_identity::MembershipStatus::Active,
                    joined_at: now,
                })?;
                (principal, false)
            }
        };
        queue_verification_mail(&state, &email, owner.id);
        // The two branches may differ in the SERVER'S log — ops needs that
        // truth. They may not differ anywhere the caller can see.
        tracing::info!(
            target: "auth::register",
            principal = %owner.id,
            existing,
            "registration request accepted"
        );
        Ok(owner.id)
    })();
    match accepted {
        Ok(_principal) => (
            StatusCode::ACCEPTED,
            Json(
                serde_json::to_value(Envelope::ok(RegisterData { sent: true })).unwrap_or_default(),
            ),
        )
            .into_response(),
        // An infrastructure failure on the create path still answers as
        // itself: none of these branches on whether the address existed
        // (the branch only runs when it did not), so no error here is an
        // existence signal.
        Err(err) => envelope(&state, &err).into_response(),
    }
}

async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<axum::extract::Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    session: Option<axum::extract::Extension<ResolvedSession>>,
    Json(body): Json<LoginBody>,
) -> impl IntoResponse {
    let identifier = body.identifier.trim().to_lowercase();
    match credential_throttle_allowed(
        &state,
        &headers,
        peer.map(|value| value.0 .0.ip()),
        &identifier,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => {
            return envelope(
                &state,
                &AppError::cap_limit("too many login attempts; retry later"),
            )
            .into_response()
        }
        Err(response) => return response,
    }
    let result = (|| -> Result<(AuthData, Option<axum::http::HeaderValue>), AppError> {
        if body.password.len() > 128 {
            let _ = eghil_identity::verify_password(
                &CredentialValue::new(&body.password),
                &dummy_hash(&state),
            );
            return Err(unauthenticated());
        }
        let principal = match state.principals.by_email(&identifier)? {
            Some(p) => p,
            None => {
                // Equalized timing: verify against a dummy hash so unknown
                // principals do not answer faster than bad passwords.
                let _ = eghil_identity::verify_password(
                    &CredentialValue::new(&body.password),
                    &dummy_hash(&state),
                );
                return Err(unauthenticated());
            }
        };
        let credential = match state.credentials.password_for(principal.id)? {
            Some(c) => c,
            None => {
                let _ = eghil_identity::verify_password(
                    &CredentialValue::new(&body.password),
                    &dummy_hash(&state),
                );
                return Err(unauthenticated());
            }
        };
        // A corrupt verifier row is a DATA problem, but the edge must not turn
        // it into a distinguishable answer: a 500 here would tell an attacker
        // that the account EXISTS (an unknown account answers 401). Log it,
        // answer the uniform 401.
        let verified = match verify_credential(&credential, &CredentialValue::new(&body.password)) {
            Ok(verified) => verified,
            Err(err) => {
                tracing::warn!(
                    error = %err.public_message,
                    "the stored verifier could not be read; refusing uniformly"
                );
                let _ = eghil_identity::verify_password(
                    &CredentialValue::new(&body.password),
                    &dummy_hash(&state),
                );
                false
            }
        };
        if !verified {
            return Err(unauthenticated());
        }
        if !principal.is_valid() {
            return Err(unauthenticated());
        }
        let tenant = resolve_tenant(&state, body.tenant.as_deref())?;
        // MNC-001 trust boundary: a verified credential is NOT a tenant
        // entry right — entry needs an ACTIVE membership edge. Answer the
        // same uniform 401 as a bad password so a non-member of a tenant
        // learns nothing, and install no snapshot.
        if state
            .memberships
            .active_for(principal.id, tenant)?
            .is_none()
        {
            return Err(unauthenticated());
        }
        // Wave 7 P5 — argon2 rehash-on-login: the stored verifier's factors
        // are embedded in its PHC string; when they drift from the current
        // `[identity]` config, this successful login re-hashes the password
        // and swaps the verifier. Best effort on purpose: an upgrade hiccup
        // never blocks an authenticated login — the next login retries the
        // same healing step.
        if let Some(stored) = eghil_identity::password_params_of(credential.secret_hash.expose()) {
            if stored != state.password_params {
                let healed = hash_password_with(
                    &state.password_params,
                    &CredentialValue::new(&body.password),
                )
                .map(CredentialValue::new)
                .and_then(|fresh| state.credentials.replace_password_hash(principal.id, fresh));
                if let Err(err) = healed {
                    tracing::warn!(
                        %err,
                        "argon2 rehash-on-login failed; the verifier upgrades on the next login"
                    );
                }
            }
        }
        finish_login(
            &state,
            principal.id,
            tenant,
            body.mode.as_deref() == Some("token"),
            body.remember,
            session.as_deref(),
        )
    })();
    match result {
        Ok((data, cookie)) => {
            let mut res = (
                StatusCode::OK,
                Json(serde_json::to_value(Envelope::ok(data)).unwrap_or_default()),
            )
                .into_response();
            if let Some(cookie) = cookie {
                res.headers_mut().append(header::SET_COOKIE, cookie);
            }
            res
        }
        Err(err) => envelope(&state, &err).into_response(),
    }
}

async fn logout(
    State(state): State<AppState>,
    headers: HeaderMap,
    session: Option<axum::extract::Extension<ResolvedSession>>,
) -> impl IntoResponse {
    let mut cleared = None;
    let mut failure: Option<AppError> = None;

    if let Some(resolved) = session {
        if let Some(mw) = &state.sessions {
            match mw.manager.destroy(&resolved.session.id) {
                Ok(()) => cleared = mw.clear_cookie().ok(),
                Err(error) => {
                    // Do not claim logout when the server-side credential may
                    // still be live. The browser cookie is still cleared as a
                    // best effort below.
                    tracing::error!(%error, "session logout could not revoke server-side session");
                    cleared = mw.clear_cookie().ok();
                    failure = Some(error);
                }
            }
        }
    }

    if let Some(token) = crate::graph_routes::bearer_token(&headers) {
        let revoke_result = match state.tokens.verify(eghil_tokens::TokenPurpose::Api, token) {
            Ok(auth_token) => state.tokens.revoke(auth_token.id),
            Err(pat_error)
                if matches!(
                    pat_error.category,
                    eghil_foundation::ErrorCategory::Authentication
                        | eghil_foundation::ErrorCategory::Authorization
                ) =>
            {
                // A syntactically invalid/unknown PAT may be a JWT. Only
                // credential-rejection errors fall through; persistence or
                // internal failures must never be converted into success.
                match state.jwt.as_deref() {
                    Some(jwt) => match jwt.verify(token) {
                        Ok(claims) => jwt.revoke(&claims),
                        Err(jwt_error)
                            if matches!(
                                jwt_error.category,
                                eghil_foundation::ErrorCategory::Authentication
                                    | eghil_foundation::ErrorCategory::Authorization
                            ) =>
                        {
                            Ok(())
                        }
                        Err(jwt_error) => Err(jwt_error),
                    },
                    None => Ok(()),
                }
            }
            Err(error) => Err(error),
        };
        if let Err(error) = revoke_result {
            tracing::error!(%error, "bearer logout could not revoke credential");
            failure.get_or_insert(error);
        }
    }

    if cleared.is_none() && state.sessions.is_some() {
        cleared = state
            .sessions
            .as_ref()
            .and_then(|mw| mw.clear_cookie().ok());
    }

    let mut response = if let Some(error) = failure.as_ref() {
        let (status, body) = state.error_json(error);
        (status, body).into_response()
    } else {
        (
            StatusCode::OK,
            Json(
                serde_json::to_value(Envelope::ok(serde_json::json!({ "logged_out": true })))
                    .unwrap_or_default(),
            ),
        )
            .into_response()
    };
    if let Some(cookie) = cleared {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

async fn me(
    State(state): State<AppState>,
    headers: HeaderMap,
    session: Option<axum::extract::Extension<ResolvedSession>>,
) -> impl IntoResponse {
    let result = (|| -> Result<serde_json::Value, AppError> {
        let (principal_id, tenant_id) =
            crate::graph_routes::resolve_identity(&state, &headers, session.as_deref())?;
        let principal = state
            .principals
            .by_id(principal_id)?
            .ok_or_else(unauthenticated)?;
        // Wave 4 Phase 7: report the remember-me bag flag (false without a
        // session — bearer-only callers never have one).
        let remember = session
            .as_deref()
            .map(|resolved| resolved.session.remembered())
            .unwrap_or(false);
        Ok(serde_json::json!({
            "principal": principal_json(&principal),
            "tenant_id": tenant_id.map(|t| t.to_string()),
            "remember": remember,
        }))
    })();
    match result {
        Ok(data) => (
            StatusCode::OK,
            Json(serde_json::to_value(Envelope::ok(data)).unwrap_or_default()),
        )
            .into_response(),
        Err(err) => envelope(&state, &err).into_response(),
    }
}

// ------------------------------------------- password-confirm (Wave 4 P7)

#[derive(Debug, Deserialize)]
struct ConfirmBody {
    password: String,
}

/// Wave 4 Phase 7 (docs/19 L221): re-verify the CURRENT password and stamp
/// `confirmed_at` into the session bag; `confirmed`-chained routes then
/// admit for `auth.confirm_timeout_secs` (default 15 min). Session cookie
/// required — a bearer-only principal has no bag to stamp, so the gate stays
/// fail-closed for them.
async fn confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<axum::extract::Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    session: Option<axum::extract::Extension<ResolvedSession>>,
    Json(body): Json<ConfirmBody>,
) -> impl IntoResponse {
    let Some(resolved_session) = session.as_ref() else {
        let err = unauthenticated();
        return envelope(&state, &err).into_response();
    };
    let throttle_identity = resolved_session.session.principal.to_string();
    match credential_throttle_allowed(
        &state,
        &headers,
        peer.map(|value| value.0 .0.ip()),
        &throttle_identity,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => {
            return envelope(
                &state,
                &AppError::cap_limit("too many confirmation attempts; retry later"),
            )
            .into_response()
        }
        Err(response) => return response,
    }
    let result = (|| -> Result<serde_json::Value, AppError> {
        let resolved = session.ok_or_else(unauthenticated)?;
        let mw = state.sessions.as_ref().ok_or_else(unauthenticated)?;
        let principal_id = resolved.session.principal;
        let credential = state
            .credentials
            .password_for(principal_id)?
            .ok_or_else(unauthenticated)?;
        if !verify_credential(&credential, &CredentialValue::new(&body.password))? {
            return Err(unauthenticated());
        }
        let now = OffsetDateTime::now_utc();
        mw.manager.put(
            &resolved.session.id,
            "confirmed_at",
            serde_json::json!(now
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default()),
        )?;
        Ok(serde_json::json!({ "confirmed": true }))
    })();
    match result {
        Ok(data) => (
            StatusCode::OK,
            Json(serde_json::to_value(Envelope::ok(data)).unwrap_or_default()),
        )
            .into_response(),
        Err(err) => envelope(&state, &err).into_response(),
    }
}

#[derive(Debug, Serialize)]
struct ResetRequestData {
    sent: bool,
    /// Dev/test only (non-prod): the plaintext — the mail channel delivers
    /// the same token (Row 19).
    #[serde(skip_serializing_if = "Option::is_none")]
    dev_token: Option<String>,
}

/// Row 19: deliver a token mail through the edge's configured mail port
/// (`AppState::mail`, the `[mail]` failover chain built at boot). SMTP is
/// blocking, so the send runs on the blocking pool and the handler awaits
/// it — the sync mailer posture: the response never precedes delivery, so
/// a failed send surfaces to the caller's retry instead of being lost.
/// Delivery failure never changes the response: the request stays
/// enumeration-safe (a transport error must not reveal whether the account
/// exists). With no port configured the token simply is not delivered —
/// dev/test keep the `dev_token` surface.
async fn deliver_token_mail(state: &AppState, to: &str, subject: &str, body: &str) {
    let Some(port) = state.mail.clone() else {
        tracing::debug!(target: "auth::mail", %to, "no mail port configured; token not delivered");
        return;
    };
    let msg = eghil_notifications::NotifyMessage {
        channel: eghil_notifications::Channel::Email,
        to: to.to_string(),
        template: body.to_string(),
        vars: std::collections::BTreeMap::new(),
        tenant_id: state.default_tenant_id,
        locale: None,
    };
    let subject = subject.to_string();
    match tokio::task::spawn_blocking(move || port.send(&msg, &subject)).await {
        Ok(Ok(())) => tracing::info!(target: "auth::mail", %to, "token mail delivered"),
        Ok(Err(error)) => {
            tracing::warn!(target: "auth::mail", %to, %error, "token mail delivery failed")
        }
        Err(error) => {
            tracing::warn!(target: "auth::mail", %to, %error, "token mail delivery task failed")
        }
    }
}

async fn reset_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<axum::extract::Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    Json(body): Json<ResetRequestBody>,
) -> impl IntoResponse {
    let email = body.email.trim().to_lowercase();
    let mut dev_token = None;
    // Enumeration-safe and email-bomb resistant: throttled and unknown
    // identities produce the same public response.
    let allowed = match credential_throttle_allowed(
        &state,
        &headers,
        peer.map(|value| value.0 .0.ip()),
        &email,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    if allowed {
        if let Ok(Some(principal)) = state.principals.by_email(&email) {
            if let Ok(issued) = state.tokens.issue(
                principal.id,
                eghil_tokens::TokenPurpose::Reset,
                RESET_TTL,
                None,
            ) {
                let body_text = format!(
                    "Someone requested a password reset for this address.\n\n\
                 Reset token (single use, valid {} minutes):\n\n{}\n\n\
                 If you did not request this, ignore this message.",
                    RESET_TTL.whole_minutes(),
                    issued.plaintext
                );
                deliver_token_mail(&state, &email, "Reset your password", &body_text).await;
                if !state.env.is_prod() && !matches!(state.env, eghil_config::Environment::Staging) {
                    dev_token = Some(issued.plaintext);
                }
            }
        }
    }
    (
        StatusCode::OK,
        Json(
            serde_json::to_value(Envelope::ok(ResetRequestData {
                sent: true,
                dev_token,
            }))
            .unwrap_or_default(),
        ),
    )
        .into_response()
}

/// Close every credential that was issued under the OLD password, after a
/// successful reset.
///
/// Three kinds of credential can outlive a password change, and all are a
/// takeover path when the reset was prompted by a compromise:
///
/// - API tokens (PATs) are individually revoked;
/// - stateless JWTs are invalidated by advancing the issuer/subject cutoff;
/// - server-side sessions are deleted for the principal.
///
/// Revocations happen before the password replacement. Any failed revocation
/// aborts the reset so the handler never reports success while a prior
/// credential may remain usable. Partial revocation is intentionally safe:
/// it can force reauthentication but cannot preserve the compromised access.
fn revoke_credentials_after_reset(
    state: &AppState,
    principal: eghil_foundation::PrincipalId,
) -> Result<(), AppError> {
    // Credential reset fails closed: never report success if a previously
    // issued bearer token or server-side session could not be revoked. Some
    // already-revoked tokens may remain revoked if a later operation fails;
    // this is a safe availability trade-off.
    let tokens = state.tokens.list(principal)?;
    for token in tokens {
        state.tokens.revoke(token.id)?;
    }
    if let Some(jwt) = state.jwt.as_deref() {
        // Stateless bearer tokens are not present in the PAT table. Advance
        // the issuer/subject revocation threshold before changing the password.
        jwt.revoke_subject(&principal.to_string())?;
    }
    if let Some(sessions) = &state.sessions {
        sessions
            .manager
            .store()
            .delete_principal_sessions(principal)?;
    }
    Ok(())
}

async fn reset_complete(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<axum::extract::Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    Json(body): Json<ResetCompleteBody>,
) -> impl IntoResponse {
    let throttle_key = format!("reset:{}", eghil_tokens::sha256_hex(&body.token));
    match credential_throttle_allowed(
        &state,
        &headers,
        peer.map(|value| value.0 .0.ip()),
        &throttle_key,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => {
            return envelope(
                &state,
                &AppError::cap_limit("too many password reset attempts; retry later"),
            )
            .into_response()
        }
        Err(response) => return response,
    }
    let result = (|| -> Result<serde_json::Value, AppError> {
        // Wave 7 P6: the policy gates before anything is spent — a weak
        // password never consumes the reset token (re-requesting is the
        // user's only recovery step otherwise).
        validate_password(&body.password, &state.password_policy)?;
        let token = state
            .tokens
            .consume(eghil_tokens::TokenPurpose::Reset, &body.token)?;
        let hash = hash_password_with(
            &state.password_params,
            &CredentialValue::new(&body.password),
        )?;
        // Revoke old bearer credentials and sessions before committing the
        // replacement password. If revocation fails, the password remains
        // unchanged and the caller must obtain a fresh reset token. This is
        // safer than returning success while a stolen credential survives.
        revoke_credentials_after_reset(&state, token.principal_id)?;
        state
            .credentials
            .replace_password_hash(token.principal_id, CredentialValue::new(hash))?;
        Ok(serde_json::json!({ "changed": true }))
    })();
    match result {
        Ok(data) => (
            StatusCode::OK,
            Json(serde_json::to_value(Envelope::ok(data)).unwrap_or_default()),
        )
            .into_response(),
        Err(err) => envelope(&state, &err).into_response(),
    }
}

// ----------------------------------------------------- email verification (B-23)

#[derive(Debug, Deserialize)]
struct VerifyRequestBody {
    email: String,
}

#[derive(Debug, Deserialize)]
struct VerifyConfirmBody {
    token: String,
}

#[derive(Debug, Serialize)]
struct VerifyRequestData {
    sent: bool,
    /// Dev/test only (non-prod): the plaintext — the mail channel delivers
    /// the same token (Row 19).
    #[serde(skip_serializing_if = "Option::is_none")]
    dev_token: Option<String>,
}

/// B-23 step 1: issue a single-use email verification token and deliver it
/// through the configured mail port (Row 19); dev/test also surfaces it
/// directly. Enumeration-safe: always reports sent.
async fn verification_request(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<axum::extract::Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    Json(body): Json<VerifyRequestBody>,
) -> impl IntoResponse {
    let email = body.email.trim().to_lowercase();
    let mut dev_token = None;
    // Verification requests can otherwise be used to flood an address with
    // email. The same public response is retained for throttled identities.
    let allowed = match credential_throttle_allowed(
        &state,
        &headers,
        peer.map(|value| value.0 .0.ip()),
        &email,
    )
    .await
    {
        Ok(allowed) => allowed,
        Err(response) => return response,
    };
    if allowed {
        if let Ok(Some(principal)) = state.principals.by_email(&email) {
            if let Ok(issued) = state.tokens.issue(
                principal.id,
                eghil_tokens::TokenPurpose::Verify,
                VERIFY_TTL,
                None,
            ) {
                let body_text = format!(
                    "Confirm this address is yours.\n\n\
                 Verification token (single use, valid {} minutes):\n\n{}",
                    VERIFY_TTL.whole_minutes(),
                    issued.plaintext
                );
                deliver_token_mail(&state, &email, "Verify your email address", &body_text).await;
                if !state.env.is_prod() && !matches!(state.env, eghil_config::Environment::Staging) {
                    dev_token = Some(issued.plaintext);
                }
            }
        }
    }
    (
        StatusCode::OK,
        Json(
            serde_json::to_value(Envelope::ok(VerifyRequestData {
                sent: true,
                dev_token,
            }))
            .unwrap_or_default(),
        ),
    )
        .into_response()
}

/// B-23 step 2: redeem the token once and record contact proof on the
/// principal. Fails on unknown/expired/already-used tokens.
async fn verification_confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    peer: Option<axum::extract::Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>>,
    Json(body): Json<VerifyConfirmBody>,
) -> impl IntoResponse {
    let throttle_key = format!("verify:{}", eghil_tokens::sha256_hex(&body.token));
    match credential_throttle_allowed(
        &state,
        &headers,
        peer.map(|value| value.0 .0.ip()),
        &throttle_key,
    )
    .await
    {
        Ok(true) => {}
        Ok(false) => {
            return envelope(
                &state,
                &AppError::cap_limit("too many verification attempts; retry later"),
            )
            .into_response()
        }
        Err(response) => return response,
    }
    let result = (|| -> Result<serde_json::Value, AppError> {
        let token = state
            .tokens
            .consume(eghil_tokens::TokenPurpose::Verify, &body.token)?;
        state.principals.mark_email_verified(token.principal_id)?;
        Ok(serde_json::json!({ "verified": true }))
    })();
    match result {
        Ok(data) => (
            StatusCode::OK,
            Json(serde_json::to_value(Envelope::ok(data)).unwrap_or_default()),
        )
            .into_response(),
        Err(err) => envelope(&state, &err).into_response(),
    }
}

#[cfg(test)]
mod kf09_registration_tenant_tests {
    use super::*;

    #[test]
    fn production_self_service_registration_cannot_grant_tenant_membership() {
        let tenant = TenantId::new();
        for requested in [
            None,
            Some("dev"),
            Some("00000000-0000-7000-8000-000000000001"),
        ] {
            assert!(
                resolve_registration_tenant(
                    &eghil_config::Environment::Prod,
                    Some(tenant),
                    requested
                )
                .is_err(),
                "production registration must require an invitation-backed enrollment path",
            );
        }
        assert!(
            resolve_registration_tenant(&eghil_config::Environment::Staging, Some(tenant), None)
                .is_err(),
            "staging must not use the development self-enrollment path",
        );
    }

    #[test]
    fn credential_throttle_dimensions_are_independent_and_privacy_preserving() {
        let first = credential_throttle_dimensions("peer:192.0.2.10", "Alice@example.test");
        let same_identity =
            credential_throttle_dimensions("peer:198.51.100.7", "alice@example.test");
        let same_source = credential_throttle_dimensions("peer:192.0.2.10", "bob@example.test");

        assert_eq!(
            first[0].0, same_identity[0].0,
            "account identity bucket survives source rotation"
        );
        assert_ne!(
            first[1].0, same_identity[1].0,
            "source bucket remains source-specific"
        );
        assert_ne!(
            first[2].0, same_identity[2].0,
            "pair bucket binds source and identity"
        );
        assert_eq!(
            first[1].0, same_source[1].0,
            "source bucket is shared across sprayed account names"
        );
        assert_ne!(
            first[0].0, same_source[0].0,
            "different account identities remain separate"
        );
        for (key, _, _) in first {
            assert!(!key.contains("192.0.2.10"));
            assert!(!key.contains("Alice@example.test"));
        }
    }

    #[test]
    fn development_registration_is_bound_to_the_configured_tenant() {
        let tenant = TenantId::new();
        assert_eq!(
            resolve_registration_tenant(&eghil_config::Environment::Dev, Some(tenant), None)
                .unwrap(),
            tenant,
        );
        assert_eq!(
            resolve_registration_tenant(&eghil_config::Environment::Test, Some(tenant), Some("dev"))
                .unwrap(),
            tenant,
        );
        let explicit = uuid::Uuid::now_v7();
        assert_eq!(
            resolve_registration_tenant(
                &eghil_config::Environment::Test,
                Some(tenant),
                Some(&explicit.to_string())
            )
            .unwrap(),
            TenantId::from_uuid(explicit),
        );
    }
}
