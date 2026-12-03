//! Axum ingress bridge for the serving plane (feature `http`).
//!
//! Transport only: parse the wire request, resolve a verified principal, pin a
//! generation through [`ServingPlane::handle`], and render the result. The
//! generation pin is acquired inside the plane, once per request, so route,
//! policy, config and flag reads cannot mix generations.

use super::{
    PrincipalIssuer, ResponseBody, ServingPlane, ServingRequest, ServingResponse, VerifiedPrincipal,
};
use crate::request::RequestNormalizer;
use axum::body::to_bytes;
use axum::extract::{Request, State};
pub use axum::http::HeaderMap;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use kernel::error::{code, AppError, ErrorCategory};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;

/// Resolves a verified principal from transport credentials.
///
/// Implementations authenticate and verify membership, then mint the result
/// through the [`PrincipalIssuer`] they are handed. That issuer is the plane's
/// own authority: a resolver can only exist at the ingress boundary, and no
/// other code path can construct a [`VerifiedPrincipal`] (RF15).
pub trait PrincipalResolver: Send + Sync {
    fn resolve(&self, issuer: &PrincipalIssuer, headers: &HeaderMap) -> Option<VerifiedPrincipal>;
}

/// Anonymous resolver: no principal. Protected operations fail closed.
pub struct Anonymous;

impl PrincipalResolver for Anonymous {
    fn resolve(
        &self,
        _issuer: &PrincipalIssuer,
        _headers: &HeaderMap,
    ) -> Option<VerifiedPrincipal> {
        None
    }
}

#[derive(Clone)]
struct HttpState {
    plane: Arc<ServingPlane>,
    resolver: Arc<dyn PrincipalResolver>,
    config: ServingHttpConfig,
}

/// Explicit resource budgets for the embedded serving bridge. Edge proxy
/// limits must be equal to or stricter than these values; they are not a
/// replacement for streaming enforcement at this process boundary.
#[derive(Debug, Clone)]
pub struct ServingHttpConfig {
    pub max_body_bytes: usize,
    pub max_header_count: usize,
    pub max_header_bytes: usize,
    pub max_path_bytes: usize,
    pub max_query_bytes: usize,
    pub max_query_pairs: usize,
    /// Maximum time spent consuming a request body, independent of its byte cap.
    pub body_timeout_ms: u64,
}

impl Default for ServingHttpConfig {
    fn default() -> Self {
        Self {
            max_body_bytes: 1024 * 1024,
            max_header_count: 100,
            max_header_bytes: 32 * 1024,
            max_path_bytes: 2048,
            max_query_bytes: 4096,
            max_query_pairs: 100,
            body_timeout_ms: 30_000,
        }
    }
}

impl ServingHttpConfig {
    fn validate(&self) -> Result<(), AppError> {
        if self.max_body_bytes == 0 || self.max_body_bytes > 100 * 1024 * 1024 {
            return Err(AppError::validation(
                "HTTP body limit must be between 1 byte and 100 MiB",
            ));
        }
        if self.max_header_count == 0
            || self.max_header_count > 512
            || self.max_header_bytes == 0
            || self.max_header_bytes > 256 * 1024
            || self.max_path_bytes == 0
            || self.max_path_bytes > 16 * 1024
            || self.max_query_bytes == 0
            || self.max_query_bytes > 64 * 1024
            || self.max_query_pairs == 0
            || self.max_query_pairs > 4096
            || !(100..=120_000).contains(&self.body_timeout_ms)
        {
            return Err(AppError::validation(
                "HTTP ingress limits are outside the supported safety bounds",
            ));
        }
        Ok(())
    }
}

/// Builds an axum router whose fallback dispatches through the serving plane.
pub fn into_router(plane: Arc<ServingPlane>, resolver: Arc<dyn PrincipalResolver>) -> Router {
    try_into_router(plane, resolver, ServingHttpConfig::default())
        .expect("built-in HTTP serving limits are valid")
}

/// Fallible constructor used by deployments with explicitly reviewed limits.
pub fn try_into_router(
    plane: Arc<ServingPlane>,
    resolver: Arc<dyn PrincipalResolver>,
    config: ServingHttpConfig,
) -> Result<Router, AppError> {
    config.validate()?;
    let state = HttpState {
        plane,
        resolver,
        config,
    };
    Ok(Router::new().fallback(dispatch).with_state(state))
}

/// Binds a real TCP listener and spawns the server, returning the bound address.
/// The supervisor receives the serving result from the join handle; transport
/// failures are not swallowed or converted into an opaque task panic.
pub async fn spawn(
    plane: Arc<ServingPlane>,
    resolver: Arc<dyn PrincipalResolver>,
    addr: SocketAddr,
) -> Result<(SocketAddr, tokio::task::JoinHandle<Result<(), AppError>>), AppError> {
    spawn_with_config(plane, resolver, addr, ServingHttpConfig::default()).await
}

pub async fn spawn_with_config(
    plane: Arc<ServingPlane>,
    resolver: Arc<dyn PrincipalResolver>,
    addr: SocketAddr,
    config: ServingHttpConfig,
) -> Result<(SocketAddr, tokio::task::JoinHandle<Result<(), AppError>>), AppError> {
    spawn_with_shutdown(plane, resolver, addr, config, std::future::pending()).await
}

/// Server variant with explicit graceful-shutdown signal. Production hosts
/// should connect this future to their lifecycle supervisor and await the
/// returned task before releasing the listener's surrounding resources.
pub async fn spawn_with_shutdown<F>(
    plane: Arc<ServingPlane>,
    resolver: Arc<dyn PrincipalResolver>,
    addr: SocketAddr,
    config: ServingHttpConfig,
    shutdown: F,
) -> Result<(SocketAddr, tokio::task::JoinHandle<Result<(), AppError>>), AppError>
where
    F: Future<Output = ()> + Send + 'static,
{
    let app = try_into_router(plane, resolver, config)?;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| AppError::internal(format!("bind {addr}: {e}")))?;
    let local = listener
        .local_addr()
        .map_err(|e| AppError::internal(format!("local_addr: {e}")))?;
    let handle = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown)
            .await
            .map_err(|error| AppError::internal(format!("KELSON HTTP server failed: {error}")))
    });
    Ok((local, handle))
}

async fn dispatch(State(state): State<HttpState>, req: Request) -> Response {
    let (parts, body) = req.into_parts();

    // Validate headers count and size
    let total_header_bytes = parts.headers.iter().fold(0usize, |total, (key, value)| {
        total
            .saturating_add(key.as_str().len())
            .saturating_add(value.as_bytes().len())
            .saturating_add(4) // conservative field-line delimiter/accounting
    });
    if let Err(e) = RequestNormalizer::validate_headers(
        parts.headers.len(),
        total_header_bytes,
        state.config.max_header_count,
        state.config.max_header_bytes,
    ) {
        return error_response(e, 0);
    }

    // Reject duplicate security-sensitive fields instead of relying on an
    // intermediary-specific merge rule (request smuggling / auth confusion).
    for name in [
        header::HOST,
        header::CONTENT_LENGTH,
        header::CONTENT_TYPE,
        header::AUTHORIZATION,
        header::TRANSFER_ENCODING,
    ] {
        if parts.headers.get_all(name).iter().count() > 1 {
            return error_response(
                AppError::validation("Duplicate security-sensitive HTTP header"),
                0,
            );
        }
    }
    if parts.headers.contains_key(header::CONTENT_LENGTH)
        && parts.headers.contains_key(header::TRANSFER_ENCODING)
    {
        return error_response(
            AppError::validation("Content-Length and Transfer-Encoding cannot be combined"),
            0,
        );
    }
    if let Some(content_length) = parts.headers.get(header::CONTENT_LENGTH) {
        let parsed = match content_length
            .to_str()
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
        {
            Some(value) => value,
            None => return error_response(AppError::validation("Invalid Content-Length"), 0),
        };
        if parsed > state.config.max_body_bytes {
            return error_response(
                AppError::cap_limit("Request body exceeds the configured limit"),
                0,
            );
        }
    }

    // Method normalization and verification
    let method = match RequestNormalizer::normalize_method(parts.method.as_str()) {
        Ok(m) => m,
        Err(e) => return error_response(e, 0),
    };

    // Target path normalization and anti-traversal security boundary
    let path = match RequestNormalizer::normalize_path_with_limit(
        parts.uri.path(),
        state.config.max_path_bytes,
    ) {
        Ok(p) => p,
        Err(e) => return error_response(e, 0),
    };

    // Query validation
    let raw_query = parts.uri.query().unwrap_or_default();
    if let Err(e) = RequestNormalizer::validate_query(raw_query, state.config.max_query_bytes) {
        return error_response(e, 0);
    }
    let query = match parse_query(raw_query, state.config.max_query_pairs) {
        Ok(query) => query,
        Err(error) => return error_response(error, 0),
    };
    let accepts_html = parts
        .headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .map(|a| a.contains("text/html"))
        .unwrap_or(false);
    let principal = state
        .resolver
        .resolve(&state.plane.principal_issuer(), &parts.headers);
    let content_type = parts
        .headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();

    let body_read = tokio::time::timeout(
        std::time::Duration::from_millis(state.config.body_timeout_ms),
        to_bytes(body, state.config.max_body_bytes),
    )
    .await;
    let bytes = match body_read {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(_)) => {
            return error_response(
                AppError::validation(
                    "Request body could not be read within the configured byte limit",
                ),
                0,
            )
        }
        Err(_) => {
            return error_response(
                AppError::new(
                    code::DEADLINE_EXCEEDED,
                    "Request body read deadline exceeded",
                    ErrorCategory::Internal,
                ),
                0,
            )
        }
    };
    let body_value = if bytes.is_empty() {
        Value::Null
    } else if content_type == "application/json" || content_type.ends_with("+json") {
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(value) => value,
            Err(_) => {
                return error_response(AppError::validation("Request body is not valid JSON"), 0)
            }
        }
    } else if content_type == "application/x-www-form-urlencoded" {
        let form = match std::str::from_utf8(&bytes) {
            Ok(raw) => raw,
            Err(_) => {
                return error_response(AppError::validation("Form body is not valid UTF-8"), 0)
            }
        };
        match parse_query(form, state.config.max_query_pairs) {
            Ok(fields) => serde_json::to_value(fields).unwrap_or(Value::Null),
            Err(error) => return error_response(error, 0),
        }
    } else {
        match String::from_utf8(bytes.to_vec()) {
            Ok(text) => Value::String(text),
            Err(_) => {
                return error_response(AppError::validation("Unsupported non-text request body"), 0)
            }
        }
    };

    let request = ServingRequest {
        method,
        path,
        params: BTreeMap::new(),
        query,
        body: body_value,
        principal,
        accepts_html,
    };

    match state.plane.handle(request).await {
        Ok(resp) => success_response(resp),
        Err(err) => {
            let generation = state.plane.current_generation();
            error_response(err, generation)
        }
    }
}

fn parse_query(raw: &str, max_pairs: usize) -> Result<BTreeMap<String, String>, AppError> {
    let mut out = BTreeMap::new();
    if raw.is_empty() {
        return Ok(out);
    }
    for (index, pair) in raw.split('&').enumerate() {
        if index >= max_pairs {
            return Err(AppError::cap_limit(
                "Query parameter count exceeds the configured limit",
            ));
        }
        if pair.is_empty() {
            return Err(AppError::validation(
                "Empty query parameter is not accepted",
            ));
        }
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = decode_query_component(raw_key)?;
        let value = decode_query_component(raw_value)?;
        if key.is_empty() {
            return Err(AppError::validation("Query parameter name cannot be empty"));
        }
        if out.insert(key.clone(), value).is_some() {
            return Err(AppError::validation(format!(
                "Duplicate query parameter '{key}' is not accepted"
            )));
        }
    }
    Ok(out)
}

fn decode_query_component(raw: &str) -> Result<String, AppError> {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                if index + 2 >= bytes.len() {
                    return Err(AppError::validation(
                        "Malformed percent escape in query parameter",
                    ));
                }
                let high = hex_value(bytes[index + 1]).ok_or_else(|| {
                    AppError::validation("Malformed percent escape in query parameter")
                })?;
                let low = hex_value(bytes[index + 2]).ok_or_else(|| {
                    AppError::validation("Malformed percent escape in query parameter")
                })?;
                let value = (high << 4) | low;
                if value == 0 || value < 0x20 || value == 0x7f {
                    return Err(AppError::validation(
                        "Control byte in query parameter is not accepted",
                    ));
                }
                decoded.push(value);
                index += 3;
            }
            byte => {
                if byte == 0 || byte < 0x20 || byte == 0x7f {
                    return Err(AppError::validation(
                        "Control byte in query parameter is not accepted",
                    ));
                }
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded)
        .map_err(|_| AppError::validation("Query parameter is not valid UTF-8"))
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn success_response(resp: ServingResponse) -> Response {
    // A handler that names an impossible status is a handler defect; rendering it
    // as 200 would publish an error-shaped body as success. `StatusCode` accepts
    // 600-999 syntactically, so the ceiling is enforced here, not by `from_u16`.
    let status = match StatusCode::from_u16(resp.status) {
        Ok(status) if status.as_u16() <= 599 => status,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    };
    let generation = resp.generation.to_string();
    let request_id = resp.correlation_id.map(|c| c.to_string());
    let mut response = match resp.body {
        ResponseBody::Json(value) => (status, axum::Json(value)).into_response(),
        ResponseBody::Html(markup) => (status, axum::response::Html(markup)).into_response(),
        ResponseBody::Redirect(location) => {
            (status, [(header::LOCATION, location)]).into_response()
        }
        ResponseBody::Empty => status.into_response(),
    };
    let headers = response.headers_mut();
    headers.insert("x-kelson-generation", generation.parse().unwrap());
    apply_response_security_headers(headers);
    stamp_request_id(headers, request_id);
    response
}

fn apply_response_security_headers(headers: &mut header::HeaderMap) {
    headers.insert(
        header::CACHE_CONTROL,
        "no-store".parse().expect("static header value"),
    );
    headers.insert(
        "x-content-type-options",
        "nosniff".parse().expect("static header value"),
    );
    headers.insert(
        "referrer-policy",
        "no-referrer".parse().expect("static header value"),
    );
}

/// Maps an error to its wire status. Deadline and cancellation are decided by
/// their stable code, not their category, so a rate-limit (also ResourceExhausted)
/// still renders 429 while a server deadline renders 504.
fn error_status(err: &AppError) -> StatusCode {
    match err.code.as_str() {
        code::CAP_LIMIT_EXCEEDED => StatusCode::PAYLOAD_TOO_LARGE,
        code::DEADLINE_EXCEEDED => StatusCode::GATEWAY_TIMEOUT,
        code::CANCELLED => StatusCode::SERVICE_UNAVAILABLE,
        _ => category_status(err.category),
    }
}

fn stamp_request_id(headers: &mut header::HeaderMap, request_id: Option<String>) {
    if let Some(id) = request_id {
        if let Ok(value) = id.parse() {
            headers.insert("x-kelson-request-id", value);
        }
    }
}

fn category_status(category: ErrorCategory) -> StatusCode {
    match category {
        ErrorCategory::Validation => StatusCode::BAD_REQUEST,
        ErrorCategory::Authentication => StatusCode::UNAUTHORIZED,
        ErrorCategory::Authorization => StatusCode::FORBIDDEN,
        ErrorCategory::NotFound => StatusCode::NOT_FOUND,
        ErrorCategory::Conflict => StatusCode::CONFLICT,
        ErrorCategory::ResourceExhausted => StatusCode::TOO_MANY_REQUESTS,
        ErrorCategory::Domain | ErrorCategory::Workflow => StatusCode::UNPROCESSABLE_ENTITY,
        ErrorCategory::Persistence | ErrorCategory::External | ErrorCategory::Internal => {
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}

fn error_response(err: AppError, generation: u64) -> Response {
    let status = error_status(&err);
    let request_id = err.correlation_id.map(|c| c.to_string());
    let public_error = err.to_public();
    let body = json!({
        "ok": false,
        "error": public_error,
    });
    let mut response = (status, axum::Json(body)).into_response();
    let headers = response.headers_mut();
    headers.insert(
        "x-kelson-generation",
        generation.to_string().parse().unwrap(),
    );
    apply_response_security_headers(headers);
    stamp_request_id(headers, request_id);
    response
}

#[cfg(test)]
mod ingress_contract_tests {
    use super::*;
    use kernel::identity::CorrelationId;

    #[test]
    fn query_decoder_decodes_form_data_and_rejects_parameter_pollution() {
        let query = parse_query("q=hello+world&tag=a%2Bb", 10).unwrap();
        assert_eq!(query.get("q").map(String::as_str), Some("hello world"));
        assert_eq!(query.get("tag").map(String::as_str), Some("a+b"));
        assert!(parse_query("role=user&role=admin", 10).is_err());
        assert!(parse_query("bad=%GG", 10).is_err());
        assert!(parse_query("=empty", 10).is_err());
        assert!(parse_query("a=1&b=2", 1).is_err());
    }

    #[test]
    fn serving_limits_reject_unbounded_or_zero_budgets() {
        let mut config = ServingHttpConfig::default();
        assert!(config.validate().is_ok());
        config.max_body_bytes = 0;
        assert!(config.validate().is_err());
        config.max_body_bytes = 101 * 1024 * 1024;
        assert!(config.validate().is_err());
    }

    /// RF11 item 5: the wire contract is a closed table, not an accident.
    #[test]
    fn every_error_category_has_one_stable_wire_status() {
        let expected = [
            (ErrorCategory::Validation, StatusCode::BAD_REQUEST),
            (ErrorCategory::Authentication, StatusCode::UNAUTHORIZED),
            (ErrorCategory::Authorization, StatusCode::FORBIDDEN),
            (ErrorCategory::NotFound, StatusCode::NOT_FOUND),
            (ErrorCategory::Conflict, StatusCode::CONFLICT),
            (ErrorCategory::Domain, StatusCode::UNPROCESSABLE_ENTITY),
            (ErrorCategory::Workflow, StatusCode::UNPROCESSABLE_ENTITY),
            (
                ErrorCategory::Persistence,
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
            (ErrorCategory::External, StatusCode::INTERNAL_SERVER_ERROR),
            (ErrorCategory::Internal, StatusCode::INTERNAL_SERVER_ERROR),
            (
                ErrorCategory::ResourceExhausted,
                StatusCode::TOO_MANY_REQUESTS,
            ),
        ];
        for (category, status) in expected {
            assert_eq!(
                category_status(category),
                status,
                "{category:?} must map to {status}"
            );
        }

        // Stable codes outrank their category: a server deadline is a 504 even
        // though it carries ResourceExhausted, and cancellation is a 503.
        assert_eq!(
            error_status(&AppError::timeout()),
            StatusCode::GATEWAY_TIMEOUT
        );
        assert_eq!(
            error_status(&AppError::cap_limit("too big")),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        let cancelled = AppError::new(
            code::CANCELLED,
            "cancelled",
            ErrorCategory::ResourceExhausted,
        );
        assert_eq!(error_status(&cancelled), StatusCode::SERVICE_UNAVAILABLE);
        // A rate limit shares its category with the deadline but not its status.
        assert_eq!(
            error_status(&AppError::new(
                "LIMIT_RATE",
                "slow down",
                ErrorCategory::ResourceExhausted
            )),
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    /// The refusal body is `{ok:false, error:PublicError}` and never carries the
    /// diagnostic message, details, or a status the handler chose arbitrarily.
    #[tokio::test]
    async fn an_error_renders_the_public_envelope_and_nothing_internal() {
        let err = AppError::internal("connection string postgres://secret@db")
            .with_details(serde_json::json!({"sql": "SELECT 1"}))
            .with_correlation(CorrelationId::new());
        let response = error_response(err, 7);

        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(response.headers()["x-kelson-generation"], "7");
        assert_eq!(response.headers()["cache-control"], "no-store");

        let body = axum::body::to_bytes(response.into_body(), 8192)
            .await
            .expect("body is readable");
        let body: Value = serde_json::from_slice(&body).expect("envelope is JSON");
        assert_eq!(body["ok"], json!(false));
        assert_eq!(body["error"]["code"], json!(code::INTERNAL));
        assert_eq!(body["error"]["category"], json!("Internal"));
        assert_eq!(
            body["error"]["message"],
            json!("An internal error occurred.")
        );
        let text = body.to_string();
        assert!(
            !text.contains("postgres://"),
            "internal message leaked: {text}"
        );
        assert!(!text.contains("SELECT 1"), "details leaked: {text}");
    }

    /// A handler that names an impossible status must not be published as 200.
    #[tokio::test]
    async fn an_out_of_range_handler_status_fails_closed() {
        let mut resp = ServingResponse::json(json!({"ok": true}));
        resp.status = 999;
        resp.generation = 3;
        let response = success_response(resp);
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(response.headers()["x-kelson-generation"], "3");
    }

    /// Each `ResponseBody` variant renders exactly one content type; a success
    /// never leaks the error envelope and never loses the generation header.
    #[tokio::test]
    async fn each_response_body_renders_one_declared_content_type() {
        async fn render(body: ResponseBody, status: u16) -> (Option<u64>, Option<String>, String) {
            let mut resp = ServingResponse::json(Value::Null);
            resp.body = body;
            resp.status = status;
            resp.generation = 5;
            let response = success_response(resp);
            let headers = response.headers().clone();
            let body = axum::body::to_bytes(response.into_body(), 8192)
                .await
                .expect("body is readable");
            (
                headers
                    .get("x-kelson-generation")
                    .and_then(|v| v.to_str().ok())
                    .map(|v| v.parse::<u64>().unwrap()),
                headers
                    .get(header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_string),
                String::from_utf8(body.to_vec()).unwrap(),
            )
        }

        let (generation, content_type, body) =
            render(ResponseBody::Json(json!({"v": 1})), 200).await;
        assert_eq!(generation, Some(5));
        assert_eq!(content_type.as_deref(), Some("application/json"));
        assert_eq!(body, r#"{"v":1}"#);

        let (_, content_type, body) = render(ResponseBody::Html("<p>x</p>".into()), 200).await;
        assert_eq!(content_type.as_deref(), Some("text/html; charset=utf-8"));
        assert_eq!(body, "<p>x</p>");

        let (_, content_type, body) = render(ResponseBody::Redirect("/next".into()), 303).await;
        assert_eq!(body, "");
        assert_ne!(content_type.as_deref(), Some("application/json"));

        let mut resp = ServingResponse::json(Value::Null);
        resp.body = ResponseBody::Redirect("/next".into());
        resp.status = 303;
        let response = success_response(resp);
        assert_eq!(response.headers()[header::LOCATION], "/next");
    }
}
