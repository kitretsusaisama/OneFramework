//! HTTP request normalization, path traversal sanitization, and resource bound validation.

use kernel::error::AppError;

/// Configuration for request normalization and size boundaries.
#[derive(Debug, Clone)]
pub struct NormalizerConfig {
    pub max_path_length: usize,
    pub max_query_length: usize,
    pub max_headers_count: usize,
    pub max_headers_bytes: usize,
    pub max_body_bytes: usize,
}

impl Default for NormalizerConfig {
    fn default() -> Self {
        Self {
            max_path_length: 2048,
            max_query_length: 4096,
            max_headers_count: 100,
            max_headers_bytes: 32 * 1024,
            max_body_bytes: 10 * 1024 * 1024, // 10 MB default
        }
    }
}

/// Normalizer for HTTP requests, enforcing strict RFC 3986 path normalization,
/// anti-traversal security boundaries, and header/query/body size limits.
pub struct RequestNormalizer;

impl RequestNormalizer {
    /// Normalizes an incoming origin-form request path using a single strict
    /// policy shared by router and static-file admission.
    ///
    /// Repeated separators are collapsed for compatibility. Dot segments,
    /// backslashes, malformed percent escapes, encoded path separators,
    /// encoded percent signs (double-encoding), controls and NUL are rejected.
    /// The function never resolves traversal by rewriting the request target.
    pub fn normalize_path(raw_path: &str) -> Result<String, AppError> {
        Self::normalize_path_with_limit(raw_path, 2048)
    }

    pub fn normalize_path_with_limit(raw_path: &str, max_len: usize) -> Result<String, AppError> {
        if raw_path.is_empty() {
            return Ok("/".to_string());
        }
        if raw_path.len() > max_len {
            return Err(AppError::validation(format!(
                "Request path length {} exceeds limit of {}",
                raw_path.len(),
                max_len
            )));
        }
        if !raw_path.starts_with('/') {
            return Err(AppError::validation(
                "Request path must use origin-form and start with '/'",
            ));
        }
        if raw_path.bytes().any(|b| b == 0 || b < 0x20 || b == 0x7f) {
            return Err(AppError::validation(
                "Control byte detected in request path",
            ));
        }
        if raw_path.contains('\\') || raw_path.contains('?') || raw_path.contains('#') {
            return Err(AppError::validation(
                "Request path contains a forbidden separator or delimiter",
            ));
        }

        // Validate every escape. Encoded slash/backslash/percent are rejected
        // because a downstream decode could reinterpret the route boundary or
        // create a second decoding pass.
        let bytes = raw_path.as_bytes();
        let mut decoded_segment = Vec::new();
        let mut segments: Vec<&str> = Vec::new();
        let mut segment_start = 1usize;
        let mut i = 1usize;
        while i < bytes.len() {
            match bytes[i] {
                b'/' => {
                    let raw_segment = &raw_path[segment_start..i];
                    if !raw_segment.is_empty() {
                        if raw_segment == "." || raw_segment == ".." {
                            return Err(AppError::validation(
                                "Dot-segment traversal is not accepted",
                            ));
                        }
                        if decoded_segment == b"." || decoded_segment == b".." {
                            return Err(AppError::validation(
                                "Encoded dot-segment traversal is not accepted",
                            ));
                        }
                        if std::str::from_utf8(&decoded_segment).is_err() {
                            return Err(AppError::validation(
                                "Path segment is not valid UTF-8 after decoding",
                            ));
                        }
                        segments.push(raw_segment);
                    }
                    decoded_segment.clear();
                    segment_start = i + 1;
                    i += 1;
                }
                b'%' => {
                    if i + 2 >= bytes.len() {
                        return Err(AppError::validation(
                            "Malformed percent escape in request path",
                        ));
                    }
                    let hi = Self::hex_value(bytes[i + 1]).ok_or_else(|| {
                        AppError::validation("Malformed percent escape in request path")
                    })?;
                    let lo = Self::hex_value(bytes[i + 2]).ok_or_else(|| {
                        AppError::validation("Malformed percent escape in request path")
                    })?;
                    let decoded = (hi << 4) | lo;
                    if matches!(decoded, b'/' | b'\\' | b'%' | 0)
                        || decoded < 0x20
                        || decoded == 0x7f
                    {
                        return Err(AppError::validation(
                            "Encoded path separator, percent or control byte is not accepted",
                        ));
                    }
                    decoded_segment.push(decoded);
                    i += 3;
                }
                byte => {
                    decoded_segment.push(byte);
                    i += 1;
                }
            }
        }
        let raw_segment = &raw_path[segment_start..];
        if !raw_segment.is_empty() {
            if raw_segment == "."
                || raw_segment == ".."
                || decoded_segment == b"."
                || decoded_segment == b".."
            {
                return Err(AppError::validation(
                    "Dot-segment traversal is not accepted",
                ));
            }
            if std::str::from_utf8(&decoded_segment).is_err() {
                return Err(AppError::validation(
                    "Path segment is not valid UTF-8 after decoding",
                ));
            }
            segments.push(raw_segment);
        }

        let mut normalized = if segments.is_empty() {
            "/".to_string()
        } else {
            format!("/{}", segments.join("/"))
        };
        if raw_path.ends_with('/') && normalized != "/" {
            normalized.push('/');
        }
        Ok(normalized)
    }

    fn hex_value(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }

    /// Validates and normalizes an HTTP verb/method into uppercase ASCII.
    pub fn normalize_method(raw_method: &str) -> Result<String, AppError> {
        let upper = raw_method.to_ascii_uppercase();
        match upper.as_str() {
            "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "HEAD" | "OPTIONS" => Ok(upper),
            other => {
                if other.is_empty()
                    || other.len() > 16
                    || !other.bytes().all(|b| {
                        b.is_ascii_uppercase()
                            || b.is_ascii_digit()
                            || b"-!#$%&'*+.^_`|~".contains(&b)
                    })
                {
                    Err(AppError::validation(format!(
                        "Invalid HTTP method '{raw_method}'"
                    )))
                } else {
                    Ok(upper)
                }
            }
        }
    }

    /// Validates query string size and character boundaries.
    pub fn validate_query(query: &str, max_bytes: usize) -> Result<(), AppError> {
        if query.len() > max_bytes {
            return Err(AppError::validation(format!(
                "Query string length {} exceeds maximum allowed {}",
                query.len(),
                max_bytes
            )));
        }
        if query.contains('\0') {
            return Err(AppError::validation("Null byte detected in query string"));
        }
        Ok(())
    }

    /// Validates request header count and total byte length.
    pub fn validate_headers(
        count: usize,
        total_bytes: usize,
        max_count: usize,
        max_bytes: usize,
    ) -> Result<(), AppError> {
        if count > max_count {
            return Err(AppError::validation(format!(
                "Header count {count} exceeds limit of {max_count}"
            )));
        }
        if total_bytes > max_bytes {
            return Err(AppError::validation(format!(
                "Total header size {total_bytes} bytes exceeds limit of {max_bytes} bytes"
            )));
        }
        Ok(())
    }
}
