//! Configuration schemas, sources, overlays, and resolution.

pub mod config_source;
pub mod overlay;
pub mod resolver;
pub mod schema;

pub use config_source::ConfigSource;
pub use overlay::ConfigOverlay;
pub use resolver::ConfigResolver;
pub use schema::PlatformConfigSchema;
