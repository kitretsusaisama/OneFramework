//! KF11 bounded and unambiguous HTTP ingress policy.
//!
//! This module runs before route extraction. It rejects ambiguous security
//! headers, malformed request targets and oversized metadata before a handler
//! can parse a body or resolve application data. It deliberately does not
//! authenticate a principal or select a tenant: those remain host-owned
//! middleware responsibilities and must execute before validation/dispatch.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderName, Request, Response, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::IntoResponse;
use eghil_foundation::AppError;

use crate::Envelope;

const SECURITY_SINGLETON_HEADERS: &[&str] = &[
    "authorization",
    "connection",
    "content-length",
    "content-type",
    "forwarded",
    "host",
    "origin",
    "idempotency-key",
    "if-match",
    "if-modified-since",
    "if-none-match",
    "if-range",
    "if-unmodified-since",
    "proxy-authorization",
    "traceparent",
    "upgrade",
    "via",
    "x-forwarded-for",
    "x-forwarded-host",
    "x-forwarded-port",
    "x-forwarded-proto",
    "x-real-ip",
    "x-request-id",
];

/// Hard bounds applied to the HTTP request metadata before route extraction.
#[derive(Debug, Clone)]
pub struct IngressLimits {
    pub max_request_target_bytes: usize,
    pub max_path_bytes: usize,
    pub max_query_bytes: usize,
    pub max_header_count: usize,
    pub max_header_bytes: usize,
    pub max_body_bytes: usize,
    pub max_idempotency_key_bytes: usize,
}

impl Default for IngressLimits {
    fn default() -> Self {
        Self {
            max_request_target_bytes: 8 * 1024,
            max_path_bytes: 4 * 1024,
            max_query_bytes: 4 * 1024,
            max_header_count: 100,
            max_header_bytes: 32 * 1024,
            max_body_bytes: 1024 * 1024,
            max_idempotency_key_bytes: 128,
        }
    }
}

/// Deprecation metadata for one supported API version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiDeprecation {
    /// RFC 9745 date form, e.g. `@1798761600`.
    pub deprecated: String,
    /// RFC 8594 HTTP-date when the version is scheduled for removal.
    pub sunset: Option<String>,
    /// Absolute or relative successor API URL.
    pub successor: Option<String>,
}

/// Explicit URL-version policy. Unversioned `/api/...` paths are rejected;
/// browser/web routes outside `/api/` are unaffected.
#[derive(Debug, Clone)]
pub struct ApiVersionPolicy {
    pub current: String,
    pub supported: BTreeSet<String>,
    pub deprecated: BTreeMap<String, ApiDeprecation>,
}

impl Default for ApiVersionPolicy {
    fn default() -> Self {
        Self {
            current: "v1".to_owned(),
            supported: BTreeSet::from(["v1".to_owned()]),
            deprecated: BTreeMap::new(),
        }
    }
}

impl ApiVersionPolicy {
    /// Validate the policy at host composition time. The current version must
    /// be supported, and all header values must be safe to place on the wire.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !is_api_version(&self.current) || !self.supported.contains(&self.current) {
            return Err("current API version must be present in the supported set");
        }
        if self.supported.iter().any(|v| !is_api_version(v)) {
            return Err("supported API versions must use vN notation");
        }
        for (version, policy) in &self.deprecated {
            if !self.supported.contains(version) || !is_api_version(version) {
                return Err("deprecated API versions must also be supported");
            }
            let valid_deprecation_date = policy
                .deprecated
                .strip_prefix('@')
                .is_some_and(|v| !v.is_empty() && v.parse::<i64>().is_ok());
            let valid_sunset = policy
                .sunset
                .as_ref()
                .is_none_or(|value| valid_http_date(value));
            let valid_successor = policy.successor.as_ref().is_none_or(|v| {
                safe_header_fragment(v) && (v.starts_with("/api/") || v.starts_with("https://"))
            });
            if !valid_deprecation_date || !valid_sunset || !valid_successor {
                return Err("API deprecation metadata contains an invalid date, successor or unsafe header value");
            }
        }
        Ok(())
    }
}

/// Aggregate ingress configuration supplied to [`crate::Admission`].
#[derive(Debug, Clone, Default)]
pub struct IngressConfig {
    pub limits: IngressLimits,
    pub api: ApiVersionPolicy,
}

/// Version selected from an explicitly versioned API route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiVersion(pub String);

/// Validated `Idempotency-Key` value. The key is still only a lookup identity;
/// the Engine remains responsible for tenant/operation/payload binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestIdempotencyKey(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IngressViolation {
    pub status: StatusCode,
    pub message: &'static str,
}

impl IngressViolation {
    fn bad_request(message: &'static str) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message,
        }
    }

    fn too_large(message: &'static str) -> Self {
        Self {
            status: StatusCode::PAYLOAD_TOO_LARGE,
            message,
        }
    }

    fn uri_too_long(message: &'static str) -> Self {
        Self {
            status: StatusCode::URI_TOO_LONG,
            message,
        }
    }

    fn headers_too_large(message: &'static str) -> Self {
        Self {
            status: StatusCode::REQUEST_HEADER_FIELDS_TOO_LARGE,
            message,
        }
    }
}

/// Inspect metadata without consuming the request body. The caller must still
/// apply extractor-level `DefaultBodyLimit` and route-specific upload limits.
pub fn inspect_request(
    method: &axum::http::Method,
    uri: &Uri,
    headers: &HeaderMap,
    config: &IngressConfig,
) -> Result<Option<ApiVersion>, IngressViolation> {
    let target = uri.to_string();
    let path = uri.path();
    let query = uri.query().unwrap_or_default();
    let limits = &config.limits;

    if target.len() > limits.max_request_target_bytes {
        return Err(IngressViolation::uri_too_long(
            "request target exceeds the configured limit",
        ));
    }
    if path.len() > limits.max_path_bytes || query.len() > limits.max_query_bytes {
        return Err(IngressViolation::uri_too_long(
            "request path or query exceeds the configured limit",
        ));
    }
    if headers.iter().count() > limits.max_header_count {
        return Err(IngressViolation::headers_too_large(
            "request contains too many header fields",
        ));
    }
    let header_bytes = headers.iter().fold(0usize, |total, (name, value)| {
        total
            .saturating_add(name.as_str().len())
            .saturating_add(value.as_bytes().len())
    });
    if header_bytes > limits.max_header_bytes {
        return Err(IngressViolation::headers_too_large(
            "request headers exceed the configured byte limit",
        ));
    }

    for name in SECURITY_SINGLETON_HEADERS {
        let name = HeaderName::from_bytes(name.as_bytes()).expect("static header name");
        if headers.get_all(&name).iter().count() > 1 {
            return Err(IngressViolation::bad_request(
                "duplicate security-sensitive request header",
            ));
        }
    }

    validate_request_id(headers)?;
    validate_traceparent(headers)?;
    if !(method == axum::http::Method::OPTIONS && path == "*") {
        validate_path(path)?;
    }
    validate_query(query)?;
    validate_content_length(headers, limits.max_body_bytes)?;
    validate_transfer_encoding(headers)?;
    validate_content_type(headers)?;
    validate_idempotency_key(headers, limits.max_idempotency_key_bytes)?;

    let api_version = select_api_version(path, &config.api)?;
    let _ = method; // Method is accepted explicitly so method-aware policies can be added without reparsing.
    Ok(api_version)
}

fn validate_request_id(headers: &HeaderMap) -> Result<(), IngressViolation> {
    let Some(value) = headers.get("x-request-id") else {
        return Ok(());
    };
    let raw = value
        .to_str()
        .map_err(|_| IngressViolation::bad_request("x-request-id is not valid ASCII"))?;
    let parsed = uuid::Uuid::parse_str(raw)
        .map_err(|_| IngressViolation::bad_request("x-request-id must be a canonical UUID"))?;
    if raw.len() != 36 || !parsed.hyphenated().to_string().eq_ignore_ascii_case(raw) {
        return Err(IngressViolation::bad_request(
            "x-request-id must be a canonical UUID",
        ));
    }
    Ok(())
}

fn validate_traceparent(headers: &HeaderMap) -> Result<(), IngressViolation> {
    let Some(value) = headers.get("traceparent") else {
        return Ok(());
    };
    let raw = value
        .to_str()
        .map_err(|_| IngressViolation::bad_request("traceparent is not valid ASCII"))?;
    if crate::trace_id_from_traceparent(raw).is_none() {
        return Err(IngressViolation::bad_request(
            "traceparent is malformed or uses an unsupported version",
        ));
    }
    Ok(())
}

fn validate_content_length(
    headers: &HeaderMap,
    max_body_bytes: usize,
) -> Result<(), IngressViolation> {
    let Some(value) = headers.get(header::CONTENT_LENGTH) else {
        return Ok(());
    };
    let raw = value
        .to_str()
        .map_err(|_| IngressViolation::bad_request("content-length is malformed"))?;
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(IngressViolation::bad_request(
            "content-length must be an unsigned decimal integer",
        ));
    }
    let length = raw
        .parse::<u64>()
        .map_err(|_| IngressViolation::bad_request("content-length is out of range"))?;
    if length > max_body_bytes as u64 {
        return Err(IngressViolation::too_large(
            "request body exceeds the configured limit",
        ));
    }
    Ok(())
}

fn validate_transfer_encoding(headers: &HeaderMap) -> Result<(), IngressViolation> {
    let values = headers.get_all(header::TRANSFER_ENCODING);
    if values.iter().count() > 1 {
        return Err(IngressViolation::bad_request(
            "multiple transfer-encoding fields are not allowed",
        ));
    }
    let Some(value) = values.iter().next() else {
        return Ok(());
    };
    let raw = value
        .to_str()
        .map_err(|_| IngressViolation::bad_request("transfer-encoding is malformed"))?;
    if headers.contains_key(header::CONTENT_LENGTH) {
        return Err(IngressViolation::bad_request(
            "content-length and transfer-encoding cannot be combined",
        ));
    }
    if !raw.trim().eq_ignore_ascii_case("chunked") {
        return Err(IngressViolation::bad_request(
            "unsupported transfer-encoding",
        ));
    }
    Ok(())
}

fn validate_content_type(headers: &HeaderMap) -> Result<(), IngressViolation> {
    let Some(value) = headers.get(header::CONTENT_TYPE) else {
        return Ok(());
    };
    let raw = value
        .to_str()
        .map_err(|_| IngressViolation::bad_request("content-type is malformed"))?;
    if raw.contains(',') || !valid_media_type(raw) {
        return Err(IngressViolation::bad_request(
            "content-type is ambiguous or malformed",
        ));
    }
    let media = raw.split(';').next().unwrap_or_default().trim();
    if media.eq_ignore_ascii_case("multipart/form-data") {
        let boundary = raw.split(';').skip(1).any(|parameter| {
            parameter
                .trim()
                .split_once('=')
                .is_some_and(|(name, value)| {
                    name.trim().eq_ignore_ascii_case("boundary")
                        && !value.trim().trim_matches('"').is_empty()
                })
        });
        if !boundary {
            return Err(IngressViolation::bad_request(
                "multipart/form-data requires a non-empty boundary",
            ));
        }
    }
    Ok(())
}

fn valid_media_type(raw: &str) -> bool {
    let mut parts = raw.split(';');
    let media = parts.next().unwrap_or_default().trim();
    let Some((kind, subtype)) = media.split_once('/') else {
        return false;
    };
    if !is_token(kind) || !is_token(subtype) {
        return false;
    }
    let mut names = BTreeSet::new();
    for parameter in parts {
        let parameter = parameter.trim();
        let Some((name, value)) = parameter.split_once('=') else {
            return false;
        };
        let name = name.trim();
        let value = value.trim();
        if !is_token(name) || value.is_empty() || !names.insert(name.to_ascii_lowercase()) {
            return false;
        }
        if value.starts_with('"') {
            let bytes = value.as_bytes();
            if bytes.len() < 2
                || bytes.last() != Some(&b'"')
                || bytes[1..bytes.len() - 1]
                    .iter()
                    .any(|b| *b == b'"' || *b < 0x20 || *b == 0x7f)
            {
                return false;
            }
        } else if !is_token(value) {
            return false;
        }
    }
    true
}

fn is_token(raw: &str) -> bool {
    !raw.is_empty()
        && raw.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(
                    b,
                    b'!' | b'#'
                        | b'$'
                        | b'%'
                        | b'&'
                        | b'\''
                        | b'*'
                        | b'+'
                        | b'-'
                        | b'.'
                        | b'^'
                        | b'_'
                        | b'`'
                        | b'|'
                        | b'~'
                )
        })
}

fn validate_idempotency_key(headers: &HeaderMap, max_bytes: usize) -> Result<(), IngressViolation> {
    let Some(value) = headers.get("idempotency-key") else {
        return Ok(());
    };
    let raw = value
        .to_str()
        .map_err(|_| IngressViolation::bad_request("idempotency-key is not valid ASCII"))?;
    if raw.is_empty() || raw.len() > max_bytes || !raw.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return Err(IngressViolation::bad_request(
            "idempotency-key must contain 1 to the configured maximum visible ASCII bytes",
        ));
    }
    Ok(())
}

fn validate_path(path: &str) -> Result<(), IngressViolation> {
    if path.contains('\\') || path.contains('\0') || !path.starts_with('/') {
        return Err(IngressViolation::bad_request(
            "request path is not canonical",
        ));
    }
    for segment in path.split('/') {
        let decoded = decode_percent_segment(segment)?;
        if decoded == "."
            || decoded == ".."
            || decoded.contains('/')
            || decoded.contains('\\')
            || decoded.contains('\0')
        {
            return Err(IngressViolation::bad_request(
                "request path contains an ambiguous or prohibited segment",
            ));
        }
    }
    Ok(())
}

fn validate_query(query: &str) -> Result<(), IngressViolation> {
    const SINGLETON_QUERY_KEYS: &[&str] = &[
        "callback",
        "cursor",
        "limit",
        "offset",
        "page",
        "per_page",
        "redirect",
        "return_to",
        "sort",
        "tenant",
        "tenant_id",
        "url",
    ];
    let mut seen = BTreeSet::new();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let raw_key = pair.split_once('=').map(|(key, _)| key).unwrap_or(pair);
        let key = decode_query_component(raw_key)?;
        let lower_key = key.to_ascii_lowercase();
        if SINGLETON_QUERY_KEYS
            .iter()
            .any(|candidate| *candidate == lower_key)
            && !seen.insert(lower_key)
        {
            return Err(IngressViolation::bad_request(
                "query contains a duplicate security-sensitive parameter",
            ));
        }
        // Validate every escape in the complete pair, not only its key. Encoded
        // controls can be interpreted differently by proxies and handlers.
        decode_query_component(pair)?;
    }
    Ok(())
}

fn decode_query_component(raw: &str) -> Result<String, IngressViolation> {
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let byte = if bytes[i] == b'%' {
            if i + 2 >= bytes.len()
                || !bytes[i + 1].is_ascii_hexdigit()
                || !bytes[i + 2].is_ascii_hexdigit()
            {
                return Err(IngressViolation::bad_request(
                    "query contains malformed percent encoding",
                ));
            }
            let value =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
                    .map_err(|_| {
                        IngressViolation::bad_request("query contains malformed percent encoding")
                    })?;
            i += 3;
            value
        } else {
            let value = if bytes[i] == b'+' { b' ' } else { bytes[i] };
            i += 1;
            value
        };
        if byte < 0x20 || byte == 0x7f {
            return Err(IngressViolation::bad_request(
                "query contains a prohibited control byte",
            ));
        }
        decoded.push(byte);
    }
    String::from_utf8(decoded)
        .map_err(|_| IngressViolation::bad_request("query contains invalid UTF-8 encoding"))
}

fn decode_percent_segment(segment: &str) -> Result<String, IngressViolation> {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len()
                || !bytes[i + 1].is_ascii_hexdigit()
                || !bytes[i + 2].is_ascii_hexdigit()
            {
                return Err(IngressViolation::bad_request(
                    "path contains malformed percent encoding",
                ));
            }
            let value =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
                    .map_err(|_| {
                        IngressViolation::bad_request("path contains malformed percent encoding")
                    })?;
            if value == b'%' {
                return Err(IngressViolation::bad_request(
                    "double-encoded path segments are not allowed",
                ));
            }
            decoded.push(value);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(decoded)
        .map_err(|_| IngressViolation::bad_request("path contains invalid UTF-8 encoding"))
}

fn select_api_version(
    path: &str,
    policy: &ApiVersionPolicy,
) -> Result<Option<ApiVersion>, IngressViolation> {
    if !path.starts_with("/api/") {
        return Ok(None);
    }
    let version = path.split('/').nth(2).unwrap_or_default();
    if !is_api_version(version) || !policy.supported.contains(version) {
        return Err(IngressViolation::bad_request(
            "API version is missing or unsupported",
        ));
    }
    Ok(Some(ApiVersion(version.to_owned())))
}

fn is_api_version(version: &str) -> bool {
    version
        .strip_prefix('v')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) && n != "0")
}

fn safe_header_fragment(value: &str) -> bool {
    !value.is_empty() && value.len() <= 1024 && value.bytes().all(|b| (0x20..=0x7e).contains(&b))
}

fn valid_http_date(value: &str) -> bool {
    // `parse` is deprecated in favour of `parse_borrowed`, which needs an explicit
    // format version. The description here is version-independent, so the
    // deprecation is silenced at this one call rather than pinning a version the
    // format does not use.
    #[allow(deprecated)]
    let Ok(format) = time::format_description::parse(
        "[weekday repr:short], [day padding:zero] [month repr:short] [year] [hour]:[minute]:[second] GMT",
    ) else {
        return false;
    };
    time::PrimitiveDateTime::parse(value, &format).is_ok()
}

/// Middleware enforcing [`IngressConfig`] and emitting version/correlation
/// metadata after the inner host/router/authentication chain returns.
pub(crate) async fn ingress_fn(
    axum::extract::State(config): axum::extract::State<IngressConfig>,
    mut request: Request<Body>,
    next: Next,
) -> Response<Body> {
    let started = Instant::now();
    let method = request.method().clone();
    let request_id = request
        .extensions()
        .get::<eghil_foundation::RequestId>()
        .map(ToString::to_string)
        .unwrap_or_else(|| "unavailable".to_owned());
    let trace_id = request
        .extensions()
        .get::<eghil_foundation::TraceId>()
        .map(ToString::to_string)
        .unwrap_or_else(|| "root".to_owned());
    let version = match inspect_request(&method, request.uri(), request.headers(), &config) {
        Ok(version) => version,
        Err(violation) => {
            let error = AppError::validation(violation.message);
            let response = (
                violation.status,
                axum::Json(Envelope::<serde_json::Value>::error(&error)),
            )
                .into_response();
            tracing::warn!(
                method = %method,
                status = response.status().as_u16(),
                elapsed_ms = started.elapsed().as_millis() as u64,
                request_id = %request_id,
                trace_id = %trace_id,
                reason = violation.message,
                "http request rejected at ingress"
            );
            return response;
        }
    };
    if let Some(version) = version.clone() {
        request.extensions_mut().insert(version);
    }
    let idempotency_key = request
        .headers()
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    if let Some(key) = idempotency_key {
        request.extensions_mut().insert(RequestIdempotencyKey(key));
    }
    let mut response = next.run(request).await;
    if let Some(version) = version {
        if let Ok(value) = version.0.parse() {
            response.headers_mut().insert("x-api-version", value);
        }
        if let Some(deprecation) = config.api.deprecated.get(&version.0) {
            if let Some(sunset) = &deprecation.sunset {
                if let Ok(value) = sunset.parse() {
                    response.headers_mut().insert("sunset", value);
                }
            }
            if let Some(successor) = &deprecation.successor {
                if let Ok(value) = format!("<{successor}>; rel=\"successor-version\"").parse() {
                    response.headers_mut().insert(header::LINK, value);
                }
            }
            if let Ok(value) = deprecation.deprecated.parse() {
                response.headers_mut().insert("deprecation", value);
            }
        }
    }
    tracing::info!(
        method = %method,
        status = response.status().as_u16(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        request_id = %request_id,
        trace_id = %trace_id,
        api_version = response.headers().get("x-api-version").and_then(|v| v.to_str().ok()).unwrap_or("none"),
        "http request completed"
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderValue, Method};

    fn inspect(uri: &str, pairs: &[(&str, &str)]) -> Result<Option<ApiVersion>, IngressViolation> {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.append(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        inspect_request(
            &Method::POST,
            &uri.parse().unwrap(),
            &headers,
            &IngressConfig::default(),
        )
    }

    #[test]
    fn accepts_supported_version_and_unversioned_web_routes() {
        assert_eq!(
            inspect("/api/v1/items", &[]).unwrap(),
            Some(ApiVersion("v1".into()))
        );
        assert_eq!(inspect("/dashboard", &[]).unwrap(), None);
    }

    #[test]
    fn rejects_missing_or_unsupported_api_version() {
        assert!(inspect("/api/items", &[]).is_err());
        assert!(inspect("/api/v99/items", &[]).is_err());
    }

    #[test]
    fn rejects_duplicate_security_sensitive_headers() {
        let result = inspect(
            "/api/v1/items",
            &[("authorization", "Bearer a"), ("authorization", "Bearer b")],
        );
        assert_eq!(result.unwrap_err().status, StatusCode::BAD_REQUEST);
    }

    #[test]
    fn rejects_smuggling_and_malformed_length_values() {
        assert!(inspect(
            "/api/v1/items",
            &[("content-length", "2"), ("transfer-encoding", "chunked")]
        )
        .is_err());
        assert!(inspect("/api/v1/items", &[("content-length", "2x")]).is_err());
        assert!(inspect(
            "/api/v1/items",
            &[("content-length", "1"), ("content-length", "1")]
        )
        .is_err());
    }

    #[test]
    fn rejects_ambiguous_path_and_bad_percent_encoding() {
        for path in [
            "/api/v1/../admin",
            "/api/v1/%2e%2e/admin",
            "/api/v1/a%2fb",
            "/api/v1/%252e%252e",
            "/api/v1/%GG",
        ] {
            assert!(inspect(path, &[]).is_err(), "accepted {path}");
        }
    }

    #[test]
    fn validates_content_type_and_multipart_boundary() {
        assert!(inspect("/api/v1/upload", &[("content-type", "application/json")]).is_ok());
        assert!(inspect(
            "/api/v1/upload",
            &[("content-type", "application/json, text/plain")]
        )
        .is_err());
        assert!(inspect("/api/v1/upload", &[("content-type", "multipart/form-data")]).is_err());
        assert!(inspect(
            "/api/v1/upload",
            &[("content-type", "multipart/form-data; boundary=abc")]
        )
        .is_ok());
    }

    #[test]
    fn rejects_oversized_multipart_content_length_before_parsing() {
        let result = inspect(
            "/api/v1/upload",
            &[
                ("content-type", "multipart/form-data; boundary=abc"),
                ("content-length", "1048577"),
            ],
        );
        assert_eq!(result.unwrap_err().status, StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[test]
    fn rejects_duplicate_conditional_request_headers() {
        assert!(inspect(
            "/api/v1/items",
            &[("if-match", "\"v1\""), ("if-match", "\"v2\"")]
        )
        .is_err());
        assert!(inspect(
            "/api/v1/items",
            &[("if-none-match", "*"), ("if-none-match", "\"v1\"")]
        )
        .is_err());
    }

    #[test]
    fn rejects_invalid_idempotency_keys_and_trace_context() {
        assert!(inspect("/api/v1/items", &[("idempotency-key", "has space")]).is_err());
        assert!(inspect("/api/v1/items", &[("idempotency-key", "good-key.1")]).is_ok());
        assert!(inspect("/api/v1/items", &[("traceparent", "00-short")]).is_err());
    }

    #[test]
    fn api_version_deprecation_configuration_is_validated() {
        let mut config = IngressConfig::default();
        config.api.deprecated.insert(
            "v1".into(),
            ApiDeprecation {
                deprecated: "@1798761600".into(),
                sunset: Some("Fri, 01 Jan 2027 00:00:00 GMT".into()),
                successor: Some("/api/v2".into()),
            },
        );
        assert!(config.api.validate().is_ok());
        config.api.current = "v2".into();
        assert!(config.api.validate().is_err());
    }
    #[test]
    fn rejects_duplicate_sensitive_query_keys_even_when_percent_encoded() {
        assert!(inspect("/api/v1/items?tenant=a&tenant=b", &[]).is_err());
        assert!(inspect("/api/v1/items?page=1&%70age=2", &[]).is_err());
        assert!(inspect("/api/v1/items?q=one&q=two", &[]).is_ok());
        assert!(inspect("/api/v1/items?q=%0d%0aInjected", &[]).is_err());
    }

    #[test]
    fn validates_http_sunset_date_and_safe_successor() {
        let mut policy = ApiVersionPolicy::default();
        policy.deprecated.insert(
            "v1".into(),
            ApiDeprecation {
                deprecated: "@1798761600".into(),
                sunset: Some("Wed, 21 Oct 2026 07:28:00 GMT".into()),
                successor: Some("/api/v2".into()),
            },
        );
        assert!(policy.validate().is_ok());
        policy.deprecated.get_mut("v1").unwrap().sunset = Some("not-a-date".into());
        assert!(policy.validate().is_err());
    }
}
