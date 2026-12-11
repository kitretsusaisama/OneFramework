//! Wave 2 asset URL helper (19-PARITY static assets): a zero-dep reader for
//! the Vite build manifest (`public/build/manifest.json`) plus the
//! root-absolute URL helper templates call through `@asset("...")`.
//!
//! The manifest maps a *source* key (`resources/css/app.css`) to the hashed
//! artifact the build emitted (`assets/app-B7f3k9Jh.css`), which is what lets
//! a fingerprinted URL be generated from the same name the developer wrote —
//! Laravel's `asset()`/`@vite` helper pair, without a build plugin.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

/// One manifest entry: `file` is the built artifact, `css` the stylesheets
/// the entry pulls in. Extra Vite keys (`imports`, `dynamicImports`,
/// `assets`, `sourcemap`) are ignored on purpose — the helper answers URLs,
/// not a module graph, and unknown fields never fail the parse.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AssetEntry {
    pub file: String,
    #[serde(default)]
    pub css: Vec<String>,
    #[serde(default, rename = "isEntry")]
    pub is_entry: bool,
    #[serde(default)]
    pub src: Option<String>,
}

/// The parsed build manifest: source key -> entry.
#[derive(Debug, Clone, Default)]
pub struct AssetManifest {
    entries: BTreeMap<String, AssetEntry>,
}

impl AssetManifest {
    /// Parse manifest JSON. A malformed build artifact is an error the boot
    /// logs and degrades from (literal `@asset` URLs) — never a silently
    /// empty manifest that ships wrong links.
    pub fn parse(raw: &str) -> Result<Self, String> {
        const MAX_MANIFEST_BYTES: usize = 4 * 1024 * 1024;
        const MAX_ENTRIES: usize = 100_000;
        const MAX_REFERENCES: usize = 500_000;
        if raw.len() > MAX_MANIFEST_BYTES {
            return Err("asset manifest exceeds the 4 MiB limit".into());
        }
        let entries: BTreeMap<String, AssetEntry> = serde_json::from_str(raw)
            .map_err(|error| format!("asset manifest is not valid JSON: {error}"))?;
        if entries.len() > MAX_ENTRIES {
            return Err("asset manifest has too many entries".into());
        }
        let mut references = 0usize;
        for (key, entry) in &entries {
            validate_asset_path(key)
                .map_err(|reason| format!("invalid asset manifest key: {reason}"))?;
            validate_asset_path(&entry.file)
                .map_err(|reason| format!("invalid asset file for {key:?}: {reason}"))?;
            for css in &entry.css {
                references = references.saturating_add(1);
                validate_asset_path(css)
                    .map_err(|reason| format!("invalid CSS asset for {key:?}: {reason}"))?;
            }
            if let Some(src) = &entry.src {
                validate_asset_path(src)
                    .map_err(|reason| format!("invalid asset source for {key:?}: {reason}"))?;
            }
        }
        if references > MAX_REFERENCES {
            return Err("asset manifest has too many CSS references".into());
        }
        Ok(Self { entries })
    }

    /// Read + parse a manifest file (Vite 4 writes `build/manifest.json`,
    /// Vite 5+ nests it at `build/.vite/manifest.json`; the caller picks).
    pub fn from_path(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        Self::parse(&raw)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entry(&self, key: &str) -> Option<&AssetEntry> {
        self.entries.get(key)
    }

    /// Stylesheets an entry pulls in, as root-absolute URLs (empty when the
    /// key is unknown or carries no CSS).
    pub fn styles(&self, key: &str) -> Vec<String> {
        self.entries
            .get(key)
            .map(|entry| entry.css.iter().map(|css| asset_url(css)).collect())
            .unwrap_or_default()
    }

    /// Root-absolute URL: a known manifest key resolves to its built file,
    /// any other key is treated as a literal `public/` path (the `asset()`
    /// half of the Laravel helper pair).
    pub fn url(&self, key: &str) -> String {
        match self.entries.get(key) {
            Some(entry) => asset_url(&entry.file),
            None => asset_url(key),
        }
    }
}

/// Root-absolute URL for a `public/` path: `css/app.css` -> `/css/app.css`,
/// `/css/app.css` stays rooted. Invalid or traversal-bearing paths fail closed
/// to `/` rather than being silently rewritten to a different asset.
///
/// A `?query` suffix is preserved and percent-encoded, not discarded: it is how
/// a template versions or parameterises one asset (`/logo.svg?v=2`,
/// `logo.svg?x=1&y=2`), and Laravel's `asset()` — the helper this one is
/// documented to pair with — passes it through the same way. Refusing it
/// outright also made the failure silent and destructive: `logo.svg?x=1&y=2`
/// came back as `/`, so an image quietly rendered with an empty URL instead of
/// the caller being told the argument was malformed.
///
/// The fragment (`#`) and the path portion are still validated: a `#` is
/// dropped rather than trusted (it never reaches the server, and a fragment in
/// an asset URL is a template bug, not a routing feature), and the path before
/// the `?` must pass the same traversal and delimiter checks as before. A path
/// with a `?` but no path portion (`"?x=1"`) fails closed.
pub fn asset_url(path: &str) -> String {
    let trimmed = path.strip_prefix('/').unwrap_or(path);
    // Split the query off first: it has its own, looser encoding rules and must
    // not be fed to the path validator (which refuses `?` by design).
    let (path_part, query_part) = match trimmed.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (trimmed, None),
    };
    // A fragment is never sent to the server; refuse it rather than emit a URL
    // that silently means something else.
    if query_part.is_some_and(|query| query.contains('#')) || path_part.contains('#') {
        return "/".to_string();
    }
    if validate_asset_path(path_part).is_err() {
        return "/".to_string();
    }
    if path_part.is_empty() {
        return "/".to_string();
    }
    let mut url = String::with_capacity(trimmed.len() + 1);
    url.push('/');
    for (index, segment) in path_part.split('/').enumerate() {
        if index > 0 {
            url.push('/');
        }
        for byte in segment.bytes() {
            match byte {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    url.push(byte as char);
                }
                _ => url.push_str(&format!("%{byte:02X}")),
            }
        }
    }
    if let Some(query) = query_part {
        if !query.is_empty() {
            url.push('?');
            // `=` and `&` are the query's structural bytes and stay literal;
            // everything outside the unreserved set is percent-encoded so the
            // value cannot inject a second directive or a new pair.
            for byte in query.bytes() {
                match byte {
                    b'A'..=b'Z'
                    | b'a'..=b'z'
                    | b'0'..=b'9'
                    | b'-'
                    | b'.'
                    | b'_'
                    | b'~'
                    | b'='
                    | b'&' => url.push(byte as char),
                    _ => url.push_str(&format!("%{byte:02X}")),
                }
            }
        }
    }
    url
}

/// Validates an asset path as a relative, URL-safe sequence of path segments.
/// A single leading slash is stripped only by the public URL helper; manifest
/// entries themselves must be relative and are checked without normalization.
fn validate_asset_path(path: &str) -> Result<(), &'static str> {
    if path.is_empty() || path.len() > 2048 {
        return Err("path is empty or exceeds 2048 bytes");
    }
    if path.starts_with('/')
        || path.ends_with('/')
        || path.contains('\\')
        || path.contains('?')
        || path.contains('#')
        || path.contains('%')
        || path.chars().any(char::is_control)
    {
        return Err("path is absolute, has an empty boundary, or contains a forbidden delimiter");
    }
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." || segment.contains(':') {
            return Err("path contains an empty, relative, or drive-like segment");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const VITE_MANIFEST: &str = r#"{
      "resources/css/app.css": {
        "file": "assets/app-B7f3k9Jh.css",
        "src": "resources/css/app.css",
        "isEntry": true
      },
      "resources/js/app.js": {
        "file": "assets/app-9xK2pQ4r.js",
        "src": "resources/js/app.js",
        "isEntry": true,
        "css": ["assets/app-B7f3k9Jh.css"],
        "imports": ["_shared-aBc123xy.js"]
      },
      "_shared-aBc123xy.js": {
        "file": "assets/shared-aBc123xy.js",
        "dynamicImports": []
      },
      "public/logo.svg": {
        "file": "assets/logo-Zq7wE3.png",
        "src": "public/logo.svg"
      }
    }"#;

    #[test]
    fn manifest_keys_resolve_to_hashed_urls() {
        let manifest = AssetManifest::parse(VITE_MANIFEST).expect("manifest parses");
        assert_eq!(manifest.len(), 4);
        assert_eq!(
            manifest.url("resources/css/app.css"),
            "/assets/app-B7f3k9Jh.css"
        );
        assert_eq!(
            manifest.url("resources/js/app.js"),
            "/assets/app-9xK2pQ4r.js"
        );
        assert_eq!(
            manifest.styles("resources/js/app.js"),
            vec!["/assets/app-B7f3k9Jh.css".to_string()]
        );
        assert!(manifest.styles("resources/css/app.css").is_empty());
        assert!(manifest.entry("resources/js/app.js").unwrap().is_entry);
        assert_eq!(
            manifest.entry("public/logo.svg").unwrap().src,
            Some("public/logo.svg".to_string())
        );
    }

    #[test]
    fn unknown_keys_fall_back_to_literal_paths() {
        let manifest = AssetManifest::parse(VITE_MANIFEST).expect("manifest parses");
        assert_eq!(manifest.url("favicon.ico"), "/favicon.ico");
        assert_eq!(manifest.url("css/site.css"), "/css/site.css");
        assert_eq!(manifest.url("/css/site.css"), "/css/site.css");
        assert_eq!(manifest.styles("nope"), Vec::<String>::new());
        // Without a manifest the helper still answers root-absolute URLs.
        assert_eq!(asset_url("css/site.css"), "/css/site.css");
        assert_eq!(asset_url(""), "/");
    }

    #[test]
    fn traversal_and_delimiter_input_fail_closed() {
        assert_eq!(asset_url("../../etc/passwd"), "/");
        assert_eq!(asset_url("/../secret"), "/");
        assert_eq!(asset_url("/a/./b/../c"), "/");
        assert_eq!(asset_url("assets%2fsecret.css"), "/");
        assert_eq!(asset_url("images/my logo.png"), "/images/my%20logo.png");
        // A fragment never reaches the server: refuse rather than emit a URL
        // that silently means something else.
        assert_eq!(asset_url("app.css#frag"), "/");
        assert_eq!(asset_url("app.css?v=1#frag"), "/");
        // A `?` with no path portion has nothing to serve.
        assert_eq!(asset_url("?x=1"), "/");
        // The path half is still validated when a query is present: keeping the
        // query must not smuggle a traversal past the check.
        assert_eq!(asset_url("../secret?x=1"), "/");
        assert_eq!(asset_url("a/../../b?x=1"), "/");
    }

    #[test]
    fn a_query_string_is_preserved_not_discarded() {
        // `@asset("logo.svg?x=1&y=2")` is how a template versions or
        // parameterises one asset. It used to come back as `/`, so the image
        // silently rendered with an empty URL; Laravel's `asset()` — the helper
        // this one documents itself as pairing with — keeps the query.
        assert_eq!(asset_url("logo.svg?x=1&y=2"), "/logo.svg?x=1&y=2");
        assert_eq!(asset_url("app.css?v=2"), "/app.css?v=2");
        assert_eq!(asset_url("/app.css?v=2"), "/app.css?v=2");
        assert_eq!(asset_url("app.css?"), "/app.css");
        // Structural bytes stay literal; everything else is encoded, so a value
        // cannot inject a second directive or a fresh pair.
        assert_eq!(asset_url("a.css?q=a b"), "/a.css?q=a%20b");
        assert_eq!(asset_url("a.css?q=a<b"), "/a.css?q=a%3Cb");
    }

    #[test]
    fn manifest_rejects_traversal_and_empty_files() {
        let invalid = r#"{"resources/app.js":{"file":"../../secret.js"}}"#;
        assert!(AssetManifest::parse(invalid).is_err());
        let empty_file = r#"{"resources/app.js":{"file":""}}"#;
        assert!(AssetManifest::parse(empty_file).is_err());
    }

    #[test]
    fn malformed_manifest_is_an_error_not_an_empty_map() {
        let error = AssetManifest::parse("{ not json").expect_err("garbage refuses");
        assert!(error.contains("valid JSON"), "{error}");
        let error = AssetManifest::from_path(Path::new("/does/not/exist.json"))
            .expect_err("missing file refuses");
        assert!(error.contains("cannot read"), "{error}");
        assert!(AssetManifest::default().is_empty());
    }
}
