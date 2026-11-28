//! Route table registration and dispatch resolution.

use super::filter::FilterFn;
use super::handler::RouteHandlerFn;
use super::route_matcher::RouteMatcher;
use std::sync::Arc;

pub struct RouteEntry {
    pub pattern: String,
    pub method: String,
    pub handler: Arc<RouteHandlerFn>,
}

#[derive(Default)]
pub struct RouteTable {
    routes: Vec<RouteEntry>,
    #[allow(dead_code)]
    filters: Vec<Arc<FilterFn>>,
}

impl RouteTable {
    pub fn new() -> Self {
        Self {
            routes: Vec::new(),
            filters: Vec::new(),
        }
    }

    pub fn add_route<F>(
        &mut self,
        method: impl Into<String>,
        pattern: impl Into<String>,
        handler: F,
    ) where
        F: Fn(serde_json::Value) -> super::handler::RouteFuture + Send + Sync + 'static,
    {
        self.try_add_route(method, pattern, handler)
            .expect("invalid or duplicate route registration");
    }

    pub fn try_add_route<F>(
        &mut self,
        method: impl Into<String>,
        pattern: impl Into<String>,
        handler: F,
    ) -> Result<(), String>
    where
        F: Fn(serde_json::Value) -> super::handler::RouteFuture + Send + Sync + 'static,
    {
        let method = method.into().to_ascii_uppercase();
        let pattern = pattern.into();
        if method.is_empty()
            || !method.bytes().all(|b| {
                b.is_ascii_uppercase() || b.is_ascii_digit() || b"-!#$%&'*+.^_`|~".contains(&b)
            })
            || !valid_route_pattern(&pattern)
        {
            return Err("route method or absolute path is invalid".to_string());
        }
        if self
            .routes
            .iter()
            .any(|entry| entry.method.eq_ignore_ascii_case(&method) && entry.pattern == pattern)
        {
            return Err(format!("duplicate route registration: {method} {pattern}"));
        }
        self.routes.push(RouteEntry {
            pattern,
            method,
            handler: Arc::new(Box::new(handler)),
        });
        Ok(())
    }

    pub fn find_route(&self, method: &str, path: &str) -> Option<Arc<RouteHandlerFn>> {
        // Exact routes always win, independent of declaration order.
        if let Some(entry) = self
            .routes
            .iter()
            .find(|entry| entry.method.eq_ignore_ascii_case(method) && entry.pattern == path)
        {
            return Some(entry.handler.clone());
        }

        // Among prefix wildcards, the longest segment-boundary prefix wins.
        self.routes
            .iter()
            .filter(|entry| {
                entry.method.eq_ignore_ascii_case(method)
                    && RouteMatcher::matches(&entry.pattern, path)
            })
            .max_by_key(|entry| entry.pattern.len())
            .map(|entry| entry.handler.clone())
    }
}

/// This declarative route table supports exact paths and one terminal `*`
/// wildcard. Parameter extraction belongs to the runtime RadixRouter; keeping
/// the compile-time table grammar narrower prevents two matchers disagreeing.
fn valid_route_pattern(pattern: &str) -> bool {
    if pattern == "/" {
        return true;
    }
    if pattern.is_empty()
        || !pattern.starts_with('/')
        || pattern.len() > 8192
        || pattern
            .chars()
            .any(|ch| matches!(ch, '?' | '#' | '\\' | '\0'))
    {
        return false;
    }
    let parts: Vec<&str> = pattern.split('/').collect();
    if parts
        .iter()
        .skip(1)
        .any(|part| part.is_empty() || *part == "." || *part == "..")
    {
        return false;
    }
    let wildcards: Vec<usize> = parts
        .iter()
        .enumerate()
        .filter_map(|(i, part)| (*part == "*").then_some(i))
        .collect();
    wildcards.is_empty() || (wildcards.len() == 1 && wildcards[0] == parts.len() - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn handler() -> impl Fn(Value) -> super::super::handler::RouteFuture + Send + Sync + 'static {
        |_value| Box::pin(async { Ok(Value::Null) })
    }

    #[test]
    fn exact_and_most_specific_wildcard_routes_win() {
        let mut table = RouteTable::new();
        table.add_route("GET", "/assets/*", handler());
        table.add_route("GET", "/assets/css/*", handler());
        table.add_route("GET", "/assets/css/app.css", handler());
        assert!(table.find_route("GET", "/assets/css/app.css").is_some());
        assert!(table.find_route("GET", "/assets/css/theme.css").is_some());
        assert!(table.find_route("GET", "/assets/js/app.js").is_some());
        assert!(table.find_route("GET", "/assets-evil/app.js").is_none());
    }

    #[test]
    fn malformed_route_patterns_are_rejected() {
        let mut table = RouteTable::new();
        assert!(table.try_add_route("GET", "/assets/*", handler()).is_ok());
        assert!(table
            .try_add_route("GET", "/assets/*/tail", handler())
            .is_err());
        assert!(table
            .try_add_route("GET", "/assets//secret", handler())
            .is_err());
        assert!(table.try_add_route("G ET", "/health", handler()).is_err());
        assert!(table.try_add_route("GET", "/../secret", handler()).is_err());
    }

    #[test]
    fn exact_duplicate_registration_is_rejected() {
        let mut table = RouteTable::new();
        assert!(table.try_add_route("GET", "/health", handler()).is_ok());
        assert!(table.try_add_route("get", "/health", handler()).is_err());
    }
}
