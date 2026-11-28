//! A nested module reached through `#[path = "nested/deep.rs"]`.

/// The value the handler greets.
pub const NAME: &str = "multi-file";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_module_is_compiled_from_its_declared_location() {
        assert_eq!(NAME, "multi-file");
    }
}
