//! Wave 2 HTTP caching (19-PARITY "Request/response layer"): a per-route
//! `Cache-Control` builder plus ETag generation with conditional-GET
//! (304) handling.
//!
//! ETags here are strong validators over the exact bytes we served
//! (`"<sha256 hex>"`, quoted per RFC 9110 §8.8.3). They are transport
//! validators, not integrity proofs — the response body is not signed.

use sha2::{Digest, Sha256};

/// Builder for a `Cache-Control` header value.
///
/// Directives are only ever emitted through this type, so a route's policy
/// comes out as a canonical `directive, key=value` list rather than a raw
/// string assembled by hand at the edge.
#[derive(Debug, Clone, Default)]
pub struct CacheControlBuilder {
    directives: Vec<String>,
}

impl CacheControlBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// `Cache-Control: public`
    pub fn public(mut self) -> Self {
        self.directives.push("public".into());
        self
    }

    /// `Cache-Control: private`
    pub fn private(mut self) -> Self {
        self.directives.push("private".into());
        self
    }

    /// `Cache-Control: no-store` (never store a copy).
    pub fn no_store(mut self) -> Self {
        self.directives.push("no-store".into());
        self
    }

    /// `Cache-Control: no-cache` (revalidate before reuse).
    pub fn no_cache(mut self) -> Self {
        self.directives.push("no-cache".into());
        self
    }

    /// `Cache-Control: immutable`.
    pub fn immutable(mut self) -> Self {
        self.directives.push("immutable".into());
        self
    }

    /// `max-age=<secs>`.
    pub fn max_age(mut self, secs: u64) -> Self {
        self.directives.push(format!("max-age={secs}"));
        self
    }

    /// `s-max-age=<secs>` (shared caches).
    pub fn s_max_age(mut self, secs: u64) -> Self {
        self.directives.push(format!("s-max-age={secs}"));
        self
    }

    /// `stale-while-revalidate=<secs>`.
    pub fn stale_while_revalidate(mut self, secs: u64) -> Self {
        self.directives
            .push(format!("stale-while-revalidate={secs}"));
        self
    }

    /// Finish the header value. An empty builder yields the empty string
    /// (the caller then simply does not set the header).
    pub fn build(self) -> String {
        self.directives.join(", ")
    }
}

/// Strong ETag over a response body: `"<sha256 hex>"`.
pub fn etag_for(body: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(body);
    let digest = hasher.finalize();
    let mut etag = String::with_capacity(66);
    etag.push('"');
    for byte in digest {
        etag.push(char::from_digit(u32::from(byte >> 4), 16).expect("hex digit"));
        etag.push(char::from_digit(u32::from(byte & 0x0f), 16).expect("hex digit"));
    }
    etag.push('"');
    etag
}

/// Strong ETag for a versioned model resource. Unlike a body hash, this tag
/// remains tied to the persisted revision used by the database CAS, so a
/// mutation can validate the same token it later pins into `WHERE version = n`.
pub fn etag_for_revision(model: &str, id: &str, revision: i64) -> String {
    let material = format!("kelson-resource-etag-v1\n{model}\n{id}\n{revision}");
    let digest = etag_for(material.as_bytes());
    let digest = digest.trim_matches('"');
    format!("\"kr1.{revision}.{digest}\"")
}

/// Parsed entity tag (weak validators are not suitable for `If-Match`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct EntityTag<'a> {
    weak: bool,
    opaque: &'a str,
}

/// Parse the RFC entity-tag list grammar without splitting commas inside the
/// quoted opaque tag. Invalid syntax fails closed instead of being partially
/// interpreted.
fn parse_entity_tag_list(raw: &str) -> Option<Option<Vec<EntityTag<'_>>>> {
    let raw = raw.trim();
    if raw == "*" {
        return Some(None);
    }
    if raw.is_empty() {
        return None;
    }
    let bytes = raw.as_bytes();
    let mut tags = Vec::new();
    let mut index = 0usize;
    loop {
        while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
            index += 1;
        }
        let weak = bytes.get(index..index + 2) == Some(&b"W/"[..]);
        if weak {
            index += 2;
        }
        if bytes.get(index) != Some(&b'"') {
            return None;
        }
        index += 1;
        let start = index;
        while index < bytes.len() && bytes[index] != b'"' {
            let byte = bytes[index];
            // etagc = %x21 / %x23-7E / obs-text; DQUOTE and controls are invalid.
            if !(byte == 0x21 || (0x23..=0x7e).contains(&byte) || byte >= 0x80) {
                return None;
            }
            index += 1;
        }
        if index >= bytes.len() {
            return None;
        }
        let opaque = std::str::from_utf8(&bytes[start..index]).ok()?;
        tags.push(EntityTag { weak, opaque });
        index += 1;
        while index < bytes.len() && matches!(bytes[index], b' ' | b'\t') {
            index += 1;
        }
        if index == bytes.len() {
            break;
        }
        if bytes[index] != b',' {
            return None;
        }
        index += 1;
        if index == bytes.len() {
            return None;
        }
    }
    Some(Some(tags))
}

fn single_entity_tag(raw: &str) -> Option<EntityTag<'_>> {
    match parse_entity_tag_list(raw)? {
        Some(mut tags) if tags.len() == 1 => Some(tags.remove(0)),
        _ => None,
    }
}

/// RFC 9110 §13.1.2 `If-None-Match` evaluation against our ETag. This uses
/// weak comparison as required for cache validation. `*` matches an existing
/// representation; malformed lists never match.
pub fn if_none_match_hits(if_none_match: &str, etag: &str) -> bool {
    let Some(current) = single_entity_tag(etag) else {
        return false;
    };
    match parse_entity_tag_list(if_none_match) {
        Some(None) => true,
        Some(Some(candidates)) => candidates
            .iter()
            .any(|candidate| candidate.opaque == current.opaque),
        None => false,
    }
}

/// RFC 9110 §13.1.1 strong comparison for a mutation's `If-Match` header.
/// Weak entity tags never match. `*` succeeds only while a representation
/// exists. Missing-header policy is left to [`evaluate_if_match`].
pub fn if_match_satisfied(if_match: &str, current_etag: &str, representation_exists: bool) -> bool {
    match parse_entity_tag_list(if_match) {
        Some(None) => representation_exists,
        Some(Some(candidates)) => {
            let Some(current) = single_entity_tag(current_etag) else {
                return false;
            };
            !current.weak
                && candidates
                    .iter()
                    .any(|candidate| !candidate.weak && candidate.opaque == current.opaque)
        }
        None => false,
    }
}

/// HTTP precondition result for APIs that require optimistic concurrency.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IfMatchError {
    /// The endpoint requires a caller-supplied precondition (HTTP 428).
    Required,
    /// Supplied validator is not a strong validator for this resource, or the
    /// database compare-and-swap later discovers that its revision is stale (HTTP 412).
    Failed,
    /// Header syntax is invalid (HTTP 400).
    Malformed,
}

/// Validate the single strong revision validator accepted by versioned
/// mutation routes and recover its expected database revision. This validates
/// the tag's model/id binding without comparing it to the *current* revision;
/// the engine's idempotency gate must run before the handler's CAS so a retry
/// can replay a completed mutation with its original If-Match token.
pub fn revision_from_if_match(
    supplied: Option<&str>,
    model: &str,
    id: &str,
) -> Result<i64, IfMatchError> {
    let supplied = supplied.ok_or(IfMatchError::Required)?;
    let tag = single_entity_tag(supplied).ok_or(IfMatchError::Malformed)?;
    if tag.weak {
        return Err(IfMatchError::Failed);
    }
    let mut pieces = tag.opaque.split('.');
    if pieces.next() != Some("kr1") {
        return Err(IfMatchError::Failed);
    }
    let revision = pieces
        .next()
        .and_then(|value| value.parse::<i64>().ok())
        .filter(|value| *value > 0)
        .ok_or(IfMatchError::Failed)?;
    let supplied_digest = pieces.next().ok_or(IfMatchError::Failed)?;
    if pieces.next().is_some()
        || supplied_digest.len() != 64
        || !supplied_digest.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(IfMatchError::Failed);
    }
    let material = format!("kelson-resource-etag-v1\n{model}\n{id}\n{revision}");
    let expected_digest = etag_for(material.as_bytes());
    if expected_digest.trim_matches('"') != supplied_digest {
        return Err(IfMatchError::Failed);
    }
    Ok(revision)
}

/// Enforce an `If-Match` precondition. A successful result means the handler
/// may continue; it does not replace the database's atomic version predicate.
pub fn evaluate_if_match(
    supplied: Option<&str>,
    current_etag: &str,
    representation_exists: bool,
    required: bool,
) -> Result<(), IfMatchError> {
    let Some(supplied) = supplied else {
        return if required {
            Err(IfMatchError::Required)
        } else {
            Ok(())
        };
    };
    if parse_entity_tag_list(supplied).is_none() {
        return Err(IfMatchError::Malformed);
    }
    if if_match_satisfied(supplied, current_etag, representation_exists) {
        Ok(())
    } else {
        Err(IfMatchError::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_emits_a_canonical_list() {
        let value = CacheControlBuilder::new()
            .public()
            .max_age(60)
            .stale_while_revalidate(30)
            .build();
        assert_eq!(value, "public, max-age=60, stale-while-revalidate=30");
    }

    #[test]
    fn builder_no_store_never_pairs_with_a_lifetime() {
        assert_eq!(CacheControlBuilder::new().no_store().build(), "no-store");
        assert_eq!(CacheControlBuilder::new().build(), "");
    }

    #[test]
    fn etag_is_quoted_and_stable() {
        let etag = etag_for(b"hello");
        assert!(etag.starts_with('"') && etag.ends_with('"'), "{etag}");
        assert_eq!(etag, etag_for(b"hello"));
        assert_ne!(etag, etag_for(b"hello!"));
        // SHA-256 hex.
        assert_eq!(etag.len(), 2 + 64, "{etag}");
    }

    #[test]
    fn revision_etag_is_stable_and_changes_for_every_resource_revision() {
        let first = etag_for_revision("Appointment", "018f0000-0000-7000-8000-000000000001", 7);
        assert_eq!(
            first,
            etag_for_revision("Appointment", "018f0000-0000-7000-8000-000000000001", 7)
        );
        assert_ne!(
            first,
            etag_for_revision("Appointment", "018f0000-0000-7000-8000-000000000001", 8)
        );
        assert_ne!(
            first,
            etag_for_revision("Order", "018f0000-0000-7000-8000-000000000001", 7)
        );
        assert_ne!(
            first,
            etag_for_revision("Appointment", "018f0000-0000-7000-8000-000000000002", 7)
        );
    }

    #[test]
    fn revision_if_match_recovers_only_a_strong_tag_bound_to_model_and_id() {
        let id = "018f0000-0000-7000-8000-000000000001";
        let tag = etag_for_revision("Appointment", id, 7);
        assert_eq!(revision_from_if_match(Some(&tag), "Appointment", id), Ok(7));
        assert_eq!(
            revision_from_if_match(Some(&tag), "Order", id),
            Err(IfMatchError::Failed)
        );
        assert_eq!(
            revision_from_if_match(Some(&format!("W/{tag}")), "Appointment", id),
            Err(IfMatchError::Failed)
        );
        assert_eq!(
            revision_from_if_match(Some("*"), "Appointment", id),
            Err(IfMatchError::Malformed)
        );
        assert_eq!(
            revision_from_if_match(Some(&format!("{tag}, {tag}")), "Appointment", id),
            Err(IfMatchError::Malformed)
        );
    }

    #[test]
    fn if_none_match_accepts_lists_and_weak_tags() {
        let etag = etag_for(b"payload");
        assert!(if_none_match_hits(&etag, &etag));
        assert!(if_none_match_hits(&format!("W/{etag}"), &etag));
        assert!(if_none_match_hits(&format!("\"other\", {etag}"), &etag));
        assert!(if_none_match_hits("*", &etag));
        assert!(!if_none_match_hits("\"other\"", &etag));
        assert!(!if_none_match_hits("", &etag));
    }
}

#[cfg(test)]
mod kf11_precondition_tests {
    use super::*;

    #[test]
    fn if_match_requires_strong_validator_match() {
        let etag = etag_for(b"version-7");
        assert!(if_match_satisfied(&etag, &etag, true));
        assert!(if_match_satisfied("*", &etag, true));
        assert!(!if_match_satisfied("*", &etag, false));
        assert!(!if_match_satisfied(&format!("W/{etag}"), &etag, true));
        assert!(!if_match_satisfied("\"other\"", &etag, true));
    }

    #[test]
    fn if_none_match_uses_weak_comparison_and_parses_quoted_commas() {
        let etag = "\"opaque,with,comma\"";
        assert!(if_none_match_hits("W/\"opaque,with,comma\"", etag));
        assert!(if_none_match_hits("\"other\", \"opaque,with,comma\"", etag));
        assert!(!if_none_match_hits("\"opaque,with,comma\"junk", etag));
    }

    #[test]
    fn missing_and_stale_preconditions_are_distinct() {
        let etag = etag_for(b"row");
        assert_eq!(
            evaluate_if_match(None, &etag, true, true),
            Err(IfMatchError::Required)
        );
        assert_eq!(
            evaluate_if_match(Some("\"stale\""), &etag, true, true),
            Err(IfMatchError::Failed)
        );
        assert_eq!(evaluate_if_match(Some(&etag), &etag, true, true), Ok(()));
        assert_eq!(evaluate_if_match(None, &etag, true, false), Ok(()));
    }
    #[test]
    fn malformed_if_match_is_distinct_from_a_stale_revision() {
        assert_eq!(
            evaluate_if_match(Some(r#""unterminated"#), r#""valid""#, true, true),
            Err(IfMatchError::Malformed)
        );
        assert_eq!(
            evaluate_if_match(Some(r#""other""#), r#""valid""#, true, true),
            Err(IfMatchError::Failed)
        );
        assert_eq!(
            evaluate_if_match(None, r#""valid""#, true, true),
            Err(IfMatchError::Required)
        );
    }
}
