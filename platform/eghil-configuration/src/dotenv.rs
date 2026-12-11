//! Immutable .env loading and deterministic layering (`P7.1.2`, 11-SPEC §19).
//!
//! Layering order (lowest -> highest):
//! `Defaults <- File <- Dotenv (.env, dev/test only) <- DotenvEnv (.env.<env>, dev/test only) <- ProcessEnv`
//!
//! Zero process-env mutations: `.env` files are parsed into an owned
//! [`ResolvedConfig`] / `BTreeMap` overlay so process environment is never mutated.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eghil_foundation::AppError;

use crate::redaction::redact_key_value;

/// Configuration precedence layers in ascending priority order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    Defaults = 0,
    File = 1,
    Dotenv = 2,
    DotenvEnv = 3,
    ProcessEnv = 4,
}

impl Layer {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Defaults => "defaults",
            Self::File => "file",
            Self::Dotenv => "dotenv",
            Self::DotenvEnv => "dotenv_env",
            Self::ProcessEnv => "process_env",
        }
    }
}

/// Owned, immutable-after-build configuration resolution table tracking which
/// [`Layer`] supplied each winning key (`MNC-P7-2`).
#[derive(Debug, Default, Clone)]
pub struct ResolvedConfig {
    entries: BTreeMap<String, (String, Layer)>,
}

impl ResolvedConfig {
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply entries at `layer`; higher-priority layers overwrite lower ones.
    pub fn apply_layer<I>(&mut self, layer: Layer, pairs: I)
    where
        I: IntoIterator<Item = (String, String)>,
    {
        for (k, v) in pairs {
            let should_write = match self.entries.get(&k) {
                Some((_, existing)) => layer >= *existing,
                None => true,
            };
            if should_write {
                self.entries.insert(k, (v, layer));
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(|(v, _)| v.as_str())
    }

    pub fn layer_of(&self, key: &str) -> Option<Layer> {
        self.entries.get(key).map(|(_, l)| *l)
    }

    /// Redacted layer trace for `--print-config --resolved` (`MNC-P7-2`).
    pub fn redacted_trace(&self) -> Vec<String> {
        self.entries
            .iter()
            .map(|(k, (v, l))| format!("{k}={} [layer={}]", redact_key_value(k, v), l.as_str()))
            .collect()
    }
}

/// Mode guard (`ARC-008`, `P7.1.2c`): `.env*` auto-loading is allowed only in
/// `development`/`dev`/`test` unless an explicit `--env-file` override is given.
pub fn should_autoload_dotenv(env_name: &str, explicit_env_file: bool) -> bool {
    if explicit_env_file {
        return true;
    }
    matches!(
        env_name.to_ascii_lowercase().as_str(),
        "dev" | "development" | "test" | "local"
    )
}

/// Parse .env content: KEY=VALUE per line, optional quotes, export prefix,
/// comments, CRLF tolerant. Malformed lines are skipped, never fatal.
pub fn parse_dotenv(raw: &str) -> Vec<(String, String)> {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut out = Vec::new();
    for line in raw.lines() {
        let line = line.trim().trim_matches('\u{feff}').trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            continue;
        }
        let value = unquote(value.trim());
        out.push((key.to_string(), value));
    }
    out
}

fn unquote(value: &str) -> String {
    let bytes = value.as_bytes();
    if bytes.len() >= 2 {
        let (first, last) = (bytes[0], bytes[bytes.len() - 1]);
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            let inner = &value[1..value.len() - 1];
            return inner.to_string();
        }
    }
    match value.split_once(" #") {
        Some((head, _)) => head.trim().to_string(),
        None => value.to_string(),
    }
}

/// Parse one `.env` file into an owned `BTreeMap` without mutating `std::env`.
pub fn load_dotenv_map(path: &Path) -> Result<BTreeMap<String, String>, AppError> {
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let raw = std::fs::read_to_string(path)
        .map_err(|e| AppError::validation(format!("cannot read {}: {e}", path.display())))?;
    let mut map = BTreeMap::new();
    for (k, v) in parse_dotenv(&raw) {
        map.insert(k, v);
    }
    Ok(map)
}

/// The directory a config path lives in (for locating `.env` siblings).
pub fn config_dir_of(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_shapes() {
        let raw = "\u{feff}NAME=kelson
# comment
export EGHIL_FLAG=on
QUOTED=\"hello world\"
SINGLE='keep #hash'
INLINE=value # trailing

BAD LINE
=novalue
";
        let pairs = parse_dotenv(raw);
        let get = |k: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(get("NAME").unwrap(), "kelson");
        assert_eq!(get("EGHIL_FLAG").unwrap(), "on");
        assert_eq!(get("QUOTED").unwrap(), "hello world");
        assert_eq!(get("SINGLE").unwrap(), "keep #hash");
        assert_eq!(get("INLINE").unwrap(), "value");
        assert!(get("BAD LINE").is_none());
    }

    #[test]
    fn quoted_values_keep_interior() {
        let pairs = parse_dotenv("K=\"a=b #notcomment\"\n");
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].1, "a=b #notcomment");
    }

    /// P7.1.2b: exhaustive 2^5 = 32 layer-presence precedence matrix.
    #[test]
    fn exhaustive_32_case_precedence_matrix() {
        let layers = [
            (Layer::Defaults, "defaults"),
            (Layer::File, "file"),
            (Layer::Dotenv, "dotenv"),
            (Layer::DotenvEnv, "dotenv_env"),
            (Layer::ProcessEnv, "process_env"),
        ];
        for mask in 0u8..32 {
            let mut resolved = ResolvedConfig::new();
            let mut expected: Option<(Layer, &str)> = None;
            for (bit, (layer, val)) in layers.iter().enumerate() {
                if (mask & (1 << bit)) != 0 {
                    resolved.apply_layer(*layer, [("KEY".to_string(), (*val).to_string())]);
                    expected = Some((*layer, *val));
                }
            }
            match expected {
                Some((exp_layer, exp_val)) => {
                    assert_eq!(resolved.get("KEY"), Some(exp_val), "mask={mask:#07b}");
                    assert_eq!(
                        resolved.layer_of("KEY"),
                        Some(exp_layer),
                        "mask={mask:#07b}"
                    );
                }
                None => assert_eq!(resolved.get("KEY"), None),
            }
        }
    }

    /// ARC-008 / P7.1.2c: prod refuses auto-loading `.env` unless explicit override.
    #[test]
    fn arc_008_mode_guard_blocks_dotenv_in_prod_unless_explicit() {
        assert!(should_autoload_dotenv("dev", false));
        assert!(should_autoload_dotenv("development", false));
        assert!(should_autoload_dotenv("test", false));
        assert!(!should_autoload_dotenv("prod", false));
        assert!(!should_autoload_dotenv("production", false));
        assert!(should_autoload_dotenv("production", true));
    }

    #[test]
    fn resolved_trace_redacts_secrets_and_url_passwords() {
        let mut resolved = ResolvedConfig::new();
        resolved.apply_layer(
            Layer::Dotenv,
            [
                ("EGHIL_APP_KEY".into(), "CANARY_RAW_KEY".into()),
                (
                    "DATABASE_URL".into(),
                    "postgres://user:CANARY_DB_PW@localhost/db".into(),
                ),
                ("APP_NAME".into(), "kelson".into()),
            ],
        );
        let trace = resolved.redacted_trace().join("\n");
        assert!(!trace.contains("CANARY_RAW_KEY"));
        assert!(!trace.contains("CANARY_DB_PW"));
        assert!(trace.contains("<redacted:EGHIL_APP_KEY>"));
        assert!(trace.contains("postgres://user:[REDACTED]@localhost/db"));
        assert!(trace.contains("APP_NAME=kelson [layer=dotenv]"));
    }
}
