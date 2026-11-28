//! A domain module reached through the ordinary relative `mod domain;` path.

/// The one injected service. `#[derive(Default)]` is a macro use that resolves
/// without any framework import.
#[derive(Default)]
pub struct GreetingService {
    /// Empty by default; a real service would carry configuration here.
    suffix: String,
}

impl GreetingService {
    /// A small domain operation, kept separate from the route handler.
    pub fn greet(&self, name: &str) -> String {
        format!("{name}{}", self.suffix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_domain_module_tests_itself() {
        assert_eq!(GreetingService::default().greet("domain"), "domain");
    }
}
