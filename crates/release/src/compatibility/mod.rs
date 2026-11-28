pub mod compatibility_engine;
pub mod migration_check;
pub mod schema_compatibility;
pub mod version_matrix;

pub use compatibility_engine::{CompatibilityEngine, CompatibilityStatus, SecurityAdvisoryBlock};
pub use migration_check::{MigrationChecker, MigrationStep};
pub use schema_compatibility::{
    CompatibilityMode, MigrationPhase, SchemaCompatibilityChecker, SchemaDefinition,
    SchemaEvolutionError,
};
pub use version_matrix::{VersionCompatibilityRule, VersionMatrix};
