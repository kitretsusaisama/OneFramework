//! URL and path pattern matching.

pub struct RouteMatcher;

impl RouteMatcher {
    /// Exact match or segment-boundary prefix wildcard match.
    ///
    /// `/assets/*` matches `/assets/a.css` and `/assets/nested/a.css`, but it
    /// does not match `/assets-evil/a.css` or `/assets2`.
    pub fn matches(pattern: &str, path: &str) -> bool {
        if pattern == path {
            return true;
        }
        if let Some(prefix) = pattern.strip_suffix("/*") {
            if prefix.is_empty() {
                return path.starts_with('/') && path.len() > 1;
            }
            return path
                .strip_prefix(prefix)
                .map(|suffix| suffix.starts_with('/') && suffix.len() > 1)
                .unwrap_or(false);
        }
        false
    }
}


#[cfg(test)]
mod tests {
    use super::RouteMatcher;

    #[test]
    fn wildcard_matches_only_complete_path_segments() {
        assert!(RouteMatcher::matches("/assets/*", "/assets/app.css"));
        assert!(RouteMatcher::matches("/assets/*", "/assets/css/app.css"));
        assert!(!RouteMatcher::matches("/assets/*", "/assets-evil/app.css"));
        assert!(!RouteMatcher::matches("/assets/*", "/assets2"));
        assert!(!RouteMatcher::matches("/assets/*", "/assets/"));
        assert!(RouteMatcher::matches("/*", "/health"));
    }
}
