//! The SDK-006 fixture's only source file.
//!
//! It names the fused package's own modules (`kelson::eghil_models`), so a
//! build after the upgrade proves the rewritten dependency actually resolves
//! and exports what the consumer code uses — a green `kelson upgrade --apply`
//! that produced an unbuildable project would not pass this test.

use kelson::eghil_models::{FieldDef, FieldType, ModelDef};

pub fn appointment_model() -> ModelDef {
    ModelDef::new("Appointment", "appointments").field(FieldDef::new("id", FieldType::Uuid))
}

pub fn framework_version() -> &'static str {
    kelson::KELSON_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_upgraded_project_builds_against_the_fused_package() {
        assert!(!framework_version().is_empty());
        let model = appointment_model();
        assert!(!model.fields.is_empty());
    }
}
