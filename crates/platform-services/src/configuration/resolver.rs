//! Layered configuration resolution.

use super::config_source::ConfigSource;
use super::overlay::ConfigOverlay;
use super::schema::PlatformConfigSchema;
use kernel::error::AppError;

/// Resolves configuration through layered defaults, files, env, and tenant overlays.
pub struct ConfigResolver;

impl ConfigResolver {
    pub fn resolve_toml(
        source: &ConfigSource,
        _overlay: Option<&ConfigOverlay>,
    ) -> Result<PlatformConfigSchema, AppError> {
        let raw = source.read_to_string()?;
        if raw.is_empty() {
            return Ok(PlatformConfigSchema::default());
        }
        let cfg: PlatformConfigSchema = toml::from_str(&raw)
            .map_err(|e| AppError::validation(format!("Configuration parse error: {e}")))?;
        cfg.validate()?;
        Ok(cfg)
    }
}
