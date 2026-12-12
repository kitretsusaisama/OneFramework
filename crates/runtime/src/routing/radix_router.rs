//! Lock-free high-performance Radix Trie Router for dynamic zero-rebuild request routing.

use kernel::error::AppError;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// An extracted route parameter from a matched path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param<'a> {
    pub key: String,
    pub value: &'a str,
}

/// The result of a successful route match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteMatch<'a> {
    pub handler_id: String,
    pub params: Vec<Param<'a>>,
}

/// An immutable, lock-free snapshot of the route table pinned to a runtime generation.
#[derive(Debug, Clone)]
pub struct RouteSnapshot {
    inner: Arc<RadixRouter>,
    generation: u64,
}

impl RouteSnapshot {
    pub fn new(router: RadixRouter, generation: u64) -> Self {
        Self {
            inner: Arc::new(router),
            generation,
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn lookup<'a>(&self, method: &str, path: &'a str) -> Option<RouteMatch<'a>> {
        self.inner.lookup(method, path)
    }

    pub fn generate_url(&self, name: &str, params: &[(&str, &str)]) -> Result<String, AppError> {
        self.inner.generate_url(name, params)
    }

    pub fn router(&self) -> &RadixRouter {
        &self.inner
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum NodeType {
    Static,
    Param(String),
    CatchAll(String),
}

#[derive(Debug, Clone)]
struct Node {
    prefix: String,
    node_type: NodeType,
    handler_id: Option<String>,
    children: Vec<Node>,
}

impl Node {
    fn new(prefix: String, node_type: NodeType) -> Self {
        Self {
            prefix,
            node_type,
            handler_id: None,
            children: Vec::new(),
        }
    }
}

/// A high-performance lock-free Radix Trie router.
///
/// Features:
/// - Exact static segment prefix matching.
/// - Dynamic parameters (`/users/:user_id/posts/:post_id`).
/// - Catch-all wildcards (`/assets/*filepath`).
/// - Independent routing tries per HTTP verb (`GET`, `POST`, `PUT`, `DELETE`, etc.).
/// - Named routes with reverse URL generation.
/// - Hierarchical route groups with prefix inheritance.
#[derive(Debug, Clone, Default)]
pub struct RadixRouter {
    trees: HashMap<String, Node>,
    named_routes: HashMap<String, (String, String)>,
    // Canonical method+shape keys prevent duplicate or ambiguous registrations
    // such as `/users/:id` and `/users/:name` from depending on insertion order.
    registered_patterns: HashMap<String, String>,
}

impl RadixRouter {
    pub fn new() -> Self {
        Self {
            trees: HashMap::new(),
            named_routes: HashMap::new(),
            registered_patterns: HashMap::new(),
        }
    }

    /// Produces an immutable, atomically reference-counted snapshot pinned to a runtime generation.
    pub fn snapshot(&self, generation: u64) -> RouteSnapshot {
        RouteSnapshot::new(self.clone(), generation)
    }

    /// Adds a route for a given HTTP method and path pattern.
    ///
    /// Invalid or duplicate registrations fail loudly rather than silently
    /// replacing a previously published handler. Dynamic compilers should use
    /// `try_insert` and surface the structured error to their caller.
    pub fn insert(&mut self, method: &str, path: &str, handler_id: impl Into<String>) {
        self.try_insert(method, path, handler_id)
            .expect("invalid or duplicate route registration");
    }

    /// Fallible route registration for control-plane and dynamic configuration.
    pub fn try_insert(
        &mut self,
        method: &str,
        path: &str,
        handler_id: impl Into<String>,
    ) -> Result<(), AppError> {
        let method = Self::validate_method(method)?;
        let canonical = Self::canonical_pattern(path)?;
        let key = format!("{method} {canonical}");
        if let Some(previous) = self.registered_patterns.get(&key) {
            return Err(AppError::conflict(format!(
                "Route pattern '{path}' conflicts with existing route '{previous}' for {method}"
            )));
        }

        let root = self
            .trees
            .entry(method.clone())
            .or_insert_with(|| Node::new(String::new(), NodeType::Static));
        Self::insert_into(root, path, handler_id.into());
        self.registered_patterns.insert(key, path.to_string());
        Ok(())
    }

    /// Explicitly replaces the handler for an already-registered exact route.
    /// This is the only supported in-place update path; immutable snapshots
    /// taken before the replacement retain their previous handler.
    pub fn try_replace(
        &mut self,
        method: &str,
        path: &str,
        handler_id: impl Into<String>,
    ) -> Result<(), AppError> {
        let method = Self::validate_method(method)?;
        let canonical = Self::canonical_pattern(path)?;
        let key = format!("{method} {canonical}");
        if !self.registered_patterns.contains_key(&key) {
            return Err(AppError::not_found(format!(
                "Cannot replace unregistered route {method} {path}"
            )));
        }
        let root = self
            .trees
            .get_mut(&method)
            .ok_or_else(|| AppError::internal("route registration index is inconsistent"))?;
        if !Self::replace_in(root, &Self::split_path(path), 0, handler_id.into()) {
            return Err(AppError::internal(
                "route tree is inconsistent with registration index",
            ));
        }
        Ok(())
    }

    fn replace_in(current: &mut Node, segments: &[&str], depth: usize, handler_id: String) -> bool {
        if depth == segments.len() {
            if current.handler_id.is_none() {
                return false;
            }
            current.handler_id = Some(handler_id);
            return true;
        }
        let segment = segments[depth];
        let child = current
            .children
            .iter_mut()
            .find(|child| match &child.node_type {
                NodeType::Static => child.prefix == segment,
                NodeType::Param(name) => segment.starts_with(':') && &segment[1..] == name,
                NodeType::CatchAll(name) => segment.starts_with('*') && &segment[1..] == name,
            });
        match child {
            Some(child) => Self::replace_in(child, segments, depth + 1, handler_id),
            None => false,
        }
    }

    /// Adds a named route for reverse URL generation.
    pub fn insert_named(
        &mut self,
        name: &str,
        method: &str,
        path: &str,
        handler_id: impl Into<String>,
    ) {
        self.try_insert_named(name, method, path, handler_id)
            .expect("invalid or duplicate named route registration");
    }

    pub fn try_insert_named(
        &mut self,
        name: &str,
        method: &str,
        path: &str,
        handler_id: impl Into<String>,
    ) -> Result<(), AppError> {
        if name.is_empty()
            || name.len() > 128
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            return Err(AppError::validation("Named route identifier is invalid"));
        }
        if self.named_routes.contains_key(name) {
            return Err(AppError::conflict(format!(
                "Named route '{name}' is already registered"
            )));
        }
        let method = Self::validate_method(method)?;
        self.try_insert(&method, path, handler_id)?;
        self.named_routes
            .insert(name.to_string(), (method, path.to_string()));
        Ok(())
    }

    fn validate_method(method: &str) -> Result<String, AppError> {
        let method = method.to_ascii_uppercase();
        if method.is_empty()
            || method.len() > 16
            || !method.bytes().all(|b| {
                b.is_ascii_uppercase() || b.is_ascii_digit() || b"-!#$%&'*+.^_`|~".contains(&b)
            })
        {
            return Err(AppError::validation("HTTP method is invalid"));
        }
        Ok(method)
    }

    fn canonical_pattern(path: &str) -> Result<String, AppError> {
        if path.is_empty()
            || !path.starts_with('/')
            || path.chars().any(|ch| matches!(ch, '?' | '#' | '\\' | '\0'))
        {
            return Err(AppError::validation(
                "Route path must be an absolute canonical path",
            ));
        }
        let segments = Self::split_path(path);
        let mut canonical = Vec::with_capacity(segments.len());
        let mut names = BTreeSet::new();
        for (index, segment) in segments.iter().enumerate() {
            if *segment == "." || *segment == ".." || segment.is_empty() {
                return Err(AppError::validation(
                    "Route path contains a dot or empty segment",
                ));
            }
            if let Some(name) = segment.strip_prefix(':') {
                if name.is_empty()
                    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    || !names.insert(name)
                {
                    return Err(AppError::validation(
                        "Route parameter name is invalid or duplicated",
                    ));
                }
                canonical.push(":".to_string());
            } else if let Some(name) = segment.strip_prefix('*') {
                if index + 1 != segments.len()
                    || name.is_empty()
                    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    || !names.insert(name)
                {
                    return Err(AppError::validation(
                        "Catch-all parameter must be unique and final",
                    ));
                }
                canonical.push("*".to_string());
            } else {
                if segment.starts_with(':')
                    || segment.starts_with('*')
                    || segment.contains('%')
                    || segment.bytes().any(|b| b.is_ascii_control())
                {
                    return Err(AppError::validation("Static route segment is invalid"));
                }
                canonical.push((*segment).to_string());
            }
        }
        Ok(format!("/{}", canonical.join("/")))
    }

    /// Shortcut for registering a GET route.
    pub fn get(&mut self, path: &str, handler_id: impl Into<String>) {
        self.insert("GET", path, handler_id);
    }

    /// Shortcut for registering a POST route.
    pub fn post(&mut self, path: &str, handler_id: impl Into<String>) {
        self.insert("POST", path, handler_id);
    }

    /// Shortcut for registering a PUT route.
    pub fn put(&mut self, path: &str, handler_id: impl Into<String>) {
        self.insert("PUT", path, handler_id);
    }

    /// Shortcut for registering a PATCH route.
    pub fn patch(&mut self, path: &str, handler_id: impl Into<String>) {
        self.insert("PATCH", path, handler_id);
    }

    /// Shortcut for registering a DELETE route.
    pub fn delete(&mut self, path: &str, handler_id: impl Into<String>) {
        self.insert("DELETE", path, handler_id);
    }

    /// Create a scoped route group with common path prefix.
    pub fn group<F>(&mut self, prefix: &str, f: F)
    where
        F: FnOnce(&mut RouteGroup<'_>),
    {
        let mut group = RouteGroup {
            router: self,
            prefix: prefix.to_string(),
        };
        f(&mut group);
    }

    /// Generate a URL for a named route substituting route parameters.
    pub fn generate_url(&self, name: &str, params: &[(&str, &str)]) -> Result<String, AppError> {
        let (_, template) = self.named_routes.get(name).ok_or_else(|| {
            AppError::not_found(format!("Route '{name}' not found in router registry"))
        })?;

        let mut param_map: HashMap<&str, &str> = HashMap::new();
        for (key, value) in params {
            if param_map.insert(*key, *value).is_some() {
                return Err(AppError::validation(format!(
                    "Duplicate route parameter '{key}' for route '{name}'"
                )));
            }
        }

        let segments = Self::split_path(template);
        let mut resolved = Vec::new();
        let mut consumed = BTreeSet::new();

        for seg in segments {
            if let Some(param_key) = seg.strip_prefix(':') {
                let val = param_map.get(param_key).ok_or_else(|| {
                    AppError::validation(format!(
                        "Missing required route parameter '{param_key}' for route '{name}'"
                    ))
                })?;
                consumed.insert(param_key);
                resolved.push(Self::encode_path_segment(val)?);
            } else if let Some(wildcard_key) = seg.strip_prefix('*') {
                let val = param_map.get(wildcard_key).ok_or_else(|| {
                    AppError::validation(format!(
                        "Missing required wildcard parameter '{wildcard_key}' for route '{name}'"
                    ))
                })?;
                consumed.insert(wildcard_key);
                resolved.push(Self::encode_wildcard_path(val)?);
            } else {
                resolved.push(seg.to_string());
            }
        }

        if let Some(unused) = param_map.keys().find(|key| !consumed.contains(**key)) {
            return Err(AppError::validation(format!(
                "Unexpected route parameter '{unused}' for route '{name}'"
            )));
        }

        Ok(format!("/{}", resolved.join("/")))
    }

    fn encode_path_segment(value: &str) -> Result<String, AppError> {
        if value.is_empty() || value == "." || value == ".." {
            return Err(AppError::validation(
                "Route parameter must be a non-empty path segment",
            ));
        }
        let mut encoded = String::with_capacity(value.len());
        for byte in value.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    encoded.push(byte as char);
                }
                _ => encoded.push_str(&format!("%{byte:02X}")),
            }
        }
        Ok(encoded)
    }

    fn encode_wildcard_path(value: &str) -> Result<String, AppError> {
        if value.is_empty()
            || value.starts_with('/')
            || value.ends_with('/')
            || value.contains('\\')
        {
            return Err(AppError::validation(
                "Wildcard route parameter must be a relative path",
            ));
        }
        let mut encoded = Vec::new();
        for segment in value.split('/') {
            if segment.is_empty() || segment == "." || segment == ".." {
                return Err(AppError::validation(
                    "Wildcard route parameter contains an invalid segment",
                ));
            }
            encoded.push(Self::encode_path_segment(segment)?);
        }
        Ok(encoded.join("/"))
    }

    fn insert_into(mut current: &mut Node, path: &str, handler_id: String) {
        let segments = Self::split_path(path);
        for segment in segments {
            if segment.starts_with(':') {
                let param_name = segment.strip_prefix(':').unwrap_or(segment).to_string();
                let child_idx =
                    match current.children.iter().position(
                        |c| matches!(&c.node_type, NodeType::Param(p) if p == &param_name),
                    ) {
                        Some(idx) => idx,
                        None => {
                            current
                                .children
                                .push(Node::new(String::new(), NodeType::Param(param_name)));
                            current.children.len() - 1
                        }
                    };
                current = &mut current.children[child_idx];
            } else if segment.starts_with('*') {
                let wildcard_name = segment.strip_prefix('*').unwrap_or(segment).to_string();
                let child_idx = match current.children.iter().position(
                    |c| matches!(&c.node_type, NodeType::CatchAll(w) if w == &wildcard_name),
                ) {
                    Some(idx) => idx,
                    None => {
                        current
                            .children
                            .push(Node::new(String::new(), NodeType::CatchAll(wildcard_name)));
                        current.children.len() - 1
                    }
                };
                current = &mut current.children[child_idx];
                break;
            } else {
                let child_idx = match current
                    .children
                    .iter()
                    .position(|c| c.node_type == NodeType::Static && c.prefix == segment)
                {
                    Some(idx) => idx,
                    None => {
                        current
                            .children
                            .push(Node::new(segment.to_string(), NodeType::Static));
                        current.children.len() - 1
                    }
                };
                current = &mut current.children[child_idx];
            }
        }
        current.handler_id = Some(handler_id);
    }

    /// Returns every handler identifier referenced by any route. Publication
    /// uses this to reject a generation whose executable closure is incomplete.
    pub fn handler_ids(&self) -> BTreeSet<String> {
        fn collect(node: &Node, ids: &mut BTreeSet<String>) {
            if let Some(handler_id) = &node.handler_id {
                ids.insert(handler_id.clone());
            }
            for child in &node.children {
                collect(child, ids);
            }
        }

        let mut ids = BTreeSet::new();
        for root in self.trees.values() {
            collect(root, &mut ids);
        }
        ids
    }

    /// Looks up a route by HTTP method and incoming path.
    pub fn lookup<'a>(&self, method: &str, path: &'a str) -> Option<RouteMatch<'a>> {
        if !path.starts_with('/')
            || path.chars().any(|ch| matches!(ch, '?' | '#' | '\\' | '\0'))
            || path
                .split('/')
                .any(|segment| segment == "." || segment == "..")
        {
            return None;
        }
        let root = self.trees.get(&method.to_ascii_uppercase())?;
        let segments = Self::split_path(path);
        let mut params = Vec::new();

        if Self::match_node(root, &segments, 0, path, &mut params) {
            let handler_id = Self::resolve_handler(root, &segments, 0)?;
            Some(RouteMatch { handler_id, params })
        } else {
            None
        }
    }

    fn match_node<'a>(
        current: &Node,
        segments: &[&'a str],
        depth: usize,
        full_path: &'a str,
        params: &mut Vec<Param<'a>>,
    ) -> bool {
        if depth == segments.len() {
            return current.handler_id.is_some();
        }

        let segment = segments[depth];

        // 1. Static match
        for child in &current.children {
            if child.node_type == NodeType::Static
                && child.prefix == segment
                && Self::match_node(child, segments, depth + 1, full_path, params)
            {
                return true;
            }
        }

        // 2. Param match
        for child in &current.children {
            if let NodeType::Param(name) = &child.node_type {
                params.push(Param {
                    key: name.clone(),
                    value: segment,
                });
                if Self::match_node(child, segments, depth + 1, full_path, params) {
                    return true;
                }
                params.pop();
            }
        }

        // 3. Catch-all match
        for child in &current.children {
            if let NodeType::CatchAll(name) = &child.node_type {
                // The matched segments are slices of `full_path`. Capture the
                // suffix directly instead of joining into a leaked allocation.
                // This preserves the public borrowed-parameter API and makes
                // catch-all lookups allocation-free and leak-free.
                let base = full_path.as_ptr() as usize;
                let current = segment.as_ptr() as usize;
                let Some(offset) = current.checked_sub(base) else {
                    return false;
                };
                let Some(tail) = full_path.get(offset..) else {
                    return false;
                };
                params.push(Param {
                    key: name.clone(),
                    value: tail,
                });
                return child.handler_id.is_some();
            }
        }

        false
    }

    fn resolve_handler(current: &Node, segments: &[&str], depth: usize) -> Option<String> {
        if depth == segments.len() {
            return current.handler_id.clone();
        }

        let segment = segments[depth];

        for child in &current.children {
            if child.node_type == NodeType::Static && child.prefix == segment {
                if let Some(h) = Self::resolve_handler(child, segments, depth + 1) {
                    return Some(h);
                }
            }
        }

        for child in &current.children {
            if let NodeType::Param(_) = &child.node_type {
                if let Some(h) = Self::resolve_handler(child, segments, depth + 1) {
                    return Some(h);
                }
            }
        }

        for child in &current.children {
            if let NodeType::CatchAll(_) = &child.node_type {
                return child.handler_id.clone();
            }
        }

        None
    }

    fn split_path(path: &str) -> Vec<&str> {
        path.split('/').filter(|s| !s.is_empty()).collect()
    }
}

/// A scoped route group builder inheriting a shared path prefix.
pub struct RouteGroup<'a> {
    router: &'a mut RadixRouter,
    prefix: String,
}

impl<'a> RouteGroup<'a> {
    pub fn get(&mut self, path: &str, handler_id: impl Into<String>) {
        let full_path = Self::join_paths(&self.prefix, path);
        self.router.get(&full_path, handler_id);
    }

    pub fn post(&mut self, path: &str, handler_id: impl Into<String>) {
        let full_path = Self::join_paths(&self.prefix, path);
        self.router.post(&full_path, handler_id);
    }

    pub fn put(&mut self, path: &str, handler_id: impl Into<String>) {
        let full_path = Self::join_paths(&self.prefix, path);
        self.router.put(&full_path, handler_id);
    }

    pub fn patch(&mut self, path: &str, handler_id: impl Into<String>) {
        let full_path = Self::join_paths(&self.prefix, path);
        self.router.patch(&full_path, handler_id);
    }

    pub fn delete(&mut self, path: &str, handler_id: impl Into<String>) {
        let full_path = Self::join_paths(&self.prefix, path);
        self.router.delete(&full_path, handler_id);
    }

    pub fn insert_named(
        &mut self,
        name: &str,
        method: &str,
        path: &str,
        handler_id: impl Into<String>,
    ) {
        let full_path = Self::join_paths(&self.prefix, path);
        self.router
            .insert_named(name, method, &full_path, handler_id);
    }

    pub fn group<F>(&mut self, prefix: &str, f: F)
    where
        F: FnOnce(&mut RouteGroup<'_>),
    {
        let nested_prefix = Self::join_paths(&self.prefix, prefix);
        let mut sub_group = RouteGroup {
            router: self.router,
            prefix: nested_prefix,
        };
        f(&mut sub_group);
    }

    fn join_paths(p1: &str, p2: &str) -> String {
        let p1_clean = p1.trim_end_matches('/');
        let p2_clean = p2.trim_start_matches('/');
        if p1_clean.is_empty() {
            format!("/{p2_clean}")
        } else if p2_clean.is_empty() {
            p1_clean.to_string()
        } else {
            format!("{p1_clean}/{p2_clean}")
        }
    }
}
