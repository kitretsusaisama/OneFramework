//! A typed JSON path.
//!
//! # Why a type and not a string
//!
//! Both engines take a JSON path as an **operator argument**, not a bind:
//! Postgres writes `doc #> '{preferences,notifications}'` and MySQL writes
//! `JSON_EXTRACT(doc, '$.preferences.notifications')`. Neither can accept the
//! path as a `?` parameter, so the path is the one part of a JSON query that
//! reaches SQL as text.
//!
//! A free string there would be an injection hole by construction — an
//! attacker-supplied key would end the literal and become SQL. So the path is
//! a validated, structured value:
//!
//! * it is a sequence of [`Segment`]s (a key, or an array index);
//! * a key is `[A-Za-z0-9_-]`, at most [`MAX_KEY_LENGTH`] characters —
//!   the same conservative charset the identifier rule uses, minus `.` `[` `]`
//!   because those are the path's own separators;
//! * nothing else can be represented, so nothing else can be rendered.
//!
//! The two renderings are derived from the same segments, which is what makes
//! "the same logical path" true on both engines instead of a claim.

use eghil_foundation::AppError;

/// Longest key a path segment may carry.
pub const MAX_KEY_LENGTH: usize = 64;

/// The most segments one path may carry (a bound, not a hope: a path deeper
/// than this is a schema design problem, not a query).
pub const MAX_DEPTH: usize = 16;

/// One step in a JSON path.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Segment {
    /// An object key.
    Key(String),
    /// An array index.
    Index(u32),
}

/// A validated JSON path: at least one segment, at most [`MAX_DEPTH`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct JsonPath {
    segments: Vec<Segment>,
}

impl JsonPath {
    /// Parse a dotted path: `a.b[0].c`.
    ///
    /// The grammar is deliberately tiny. `a.b` and `a[2].b` are accepted; a
    /// leading dot, an empty segment (`a..b`), an unterminated bracket
    /// (`a[`), a non-numeric index, a key outside `[A-Za-z0-9_-]`, a path
    /// longer than [`MAX_DEPTH`], and any quote, semicolon, comment marker or
    /// whitespace are all refused.
    ///
    /// # Errors
    ///
    /// Every refusal is a validation error naming what was wrong — never a
    /// silent drop, because a dropped segment would change which value the
    /// query reads.
    pub fn parse(raw: impl AsRef<str>) -> Result<Self, AppError> {
        let raw = raw.as_ref();
        if raw.is_empty() {
            return Err(AppError::validation("a JSON path cannot be empty"));
        }
        // A cheap, loud guard first: none of these can ever be part of a path,
        // and refusing them up front means the segment parser below never has
        // to reason about quoting.
        for forbidden in ['\'', '"', '`', ';', '#', '\\', ' ', '\t', '\n', '\r'] {
            if raw.contains(forbidden) {
                return Err(AppError::validation(format!(
                    "a JSON path cannot contain {forbidden:?} (got {raw:?})"
                )));
            }
        }
        if raw.contains("--") || raw.contains("/*") || raw.contains("*/") {
            return Err(AppError::validation(format!(
                "a JSON path cannot contain a comment marker (got {raw:?})"
            )));
        }

        let mut segments = Vec::new();
        for part in raw.split('.') {
            if part.is_empty() {
                return Err(AppError::validation(format!(
                    "a JSON path cannot carry an empty segment (got {raw:?})"
                )));
            }
            // A segment is `key` optionally followed by one or more `[n]`.
            let (key, mut rest) = match part.find('[') {
                Some(at) => (&part[..at], &part[at..]),
                None => (part, ""),
            };
            if key.is_empty() {
                return Err(AppError::validation(format!(
                    "a JSON path segment cannot start with '[' (got {raw:?})"
                )));
            }
            segments.push(Segment::Key(validate_key(key, raw)?));
            while !rest.is_empty() {
                let body = rest.strip_prefix('[').ok_or_else(|| {
                    AppError::validation(format!("a JSON path index must follow '[' (got {raw:?})"))
                })?;
                let close = body.find(']').ok_or_else(|| {
                    AppError::validation(format!("a JSON path index is unterminated (got {raw:?})"))
                })?;
                let digits = &body[..close];
                let index: u32 = digits.parse().map_err(|_| {
                    AppError::validation(format!(
                        "a JSON path index must be an unsigned integer (got {digits:?})"
                    ))
                })?;
                segments.push(Segment::Index(index));
                rest = &body[close + 1..];
            }
        }

        if segments.len() > MAX_DEPTH {
            return Err(AppError::validation(format!(
                "a JSON path may carry at most {MAX_DEPTH} segments (got {})",
                segments.len()
            )));
        }
        Ok(Self { segments })
    }

    /// The segments.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// The Postgres form: a `text[]` literal in braces, e.g. `{a,b,0}`.
    ///
    /// Rendered as a quoted literal because it IS an operator argument. Every
    /// key is already constrained to `[A-Za-z0-9_-]`, so no brace in the
    /// output can have come from input.
    pub fn render_postgres_array(&self) -> String {
        let parts: Vec<String> = self
            .segments
            .iter()
            .map(|s| match s {
                Segment::Key(k) => k.clone(),
                Segment::Index(i) => i.to_string(),
            })
            .collect();
        format!("{{{}}}", parts.join(","))
    }

    /// The MySQL form: a `$.a.b[0]` document path.
    pub fn render_mysql(&self) -> String {
        let mut out = String::from("$");
        for segment in &self.segments {
            match segment {
                Segment::Key(k) => {
                    out.push('.');
                    out.push_str(k);
                }
                Segment::Index(i) => {
                    out.push('[');
                    out.push_str(&i.to_string());
                    out.push(']');
                }
            }
        }
        out
    }

    /// The dotted display form (`a.b[0]`), for telemetry and error messages.
    pub fn display(&self) -> String {
        let mut out = String::new();
        for (index, segment) in self.segments.iter().enumerate() {
            match segment {
                Segment::Key(k) => {
                    if index > 0 {
                        out.push('.');
                    }
                    out.push_str(k);
                }
                Segment::Index(i) => {
                    out.push('[');
                    out.push_str(&i.to_string());
                    out.push(']');
                }
            }
        }
        out
    }
}

fn validate_key(key: &str, whole: &str) -> Result<String, AppError> {
    if key.len() > MAX_KEY_LENGTH {
        return Err(AppError::validation(format!(
            "a JSON path key may be at most {MAX_KEY_LENGTH} characters (got {key:?} in {whole:?})"
        )));
    }
    if !key
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(AppError::validation(format!(
            "a JSON path key must be [A-Za-z0-9_-] (got {key:?} in {whole:?})"
        )));
    }
    Ok(key.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotted_keys_and_indices_parse_and_render_per_engine() {
        let path = JsonPath::parse("preferences.notifications[2].email").expect("valid");
        assert_eq!(
            path.segments(),
            &[
                Segment::Key("preferences".into()),
                Segment::Key("notifications".into()),
                Segment::Index(2),
                Segment::Key("email".into()),
            ]
        );
        assert_eq!(
            path.render_postgres_array(),
            "{preferences,notifications,2,email}"
        );
        assert_eq!(path.render_mysql(), "$.preferences.notifications[2].email");
        assert_eq!(path.display(), "preferences.notifications[2].email");
    }

    #[test]
    fn a_single_key_renders_both_forms() {
        let path = JsonPath::parse("active").expect("valid");
        assert_eq!(path.render_postgres_array(), "{active}");
        assert_eq!(path.render_mysql(), "$.active");
    }

    #[test]
    fn hostile_paths_are_refused() {
        for bad in [
            "",
            ".a",
            "a.",
            "a..b",
            "a[",
            "a[x]",
            "a[0",
            // An injection attempt through the path: the quote that would end
            // the literal, and the separator that would start a new statement.
            "a.b' OR tautology-test",
            "a;DROP TABLE users",
            "a b",
            "a\"b",
            "a--b",
            "a/*b*/",
            "ключ",
            "a\0b",
        ] {
            assert!(
                JsonPath::parse(bad).is_err(),
                "{bad:?} must be refused, not rendered"
            );
        }
    }

    #[test]
    fn depth_and_key_length_are_bounded() {
        let deep = (0..=MAX_DEPTH)
            .map(|i| format!("k{i}"))
            .collect::<Vec<_>>()
            .join(".");
        assert!(JsonPath::parse(&deep).is_err(), "depth bound is enforced");

        let exactly = (0..MAX_DEPTH)
            .map(|i| format!("k{i}"))
            .collect::<Vec<_>>()
            .join(".");
        assert!(JsonPath::parse(&exactly).is_ok(), "{MAX_DEPTH} is allowed");

        let long = "a".repeat(MAX_KEY_LENGTH + 1);
        assert!(JsonPath::parse(&long).is_err(), "key length is bounded");
        let at_limit = "a".repeat(MAX_KEY_LENGTH);
        assert!(JsonPath::parse(&at_limit).is_ok());
    }

    #[test]
    fn nested_brackets_are_parsed_in_order() {
        let path = JsonPath::parse("a[0][1].b").expect("valid");
        assert_eq!(
            path.segments(),
            &[
                Segment::Key("a".into()),
                Segment::Index(0),
                Segment::Index(1),
                Segment::Key("b".into()),
            ]
        );
        assert_eq!(path.render_mysql(), "$.a[0][1].b");
        assert_eq!(path.render_postgres_array(), "{a,0,1,b}");
    }
}
