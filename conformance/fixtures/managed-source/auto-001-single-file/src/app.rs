// User-authored managed source. Deliberately has no Kelson imports and no
// route registration: the generated wrapper supplies the framework surface and
// calls the handler named by `module.toml`.
//
// Item-level `///` docs work through `include!`; a file-level `//!` comment is
// one of the known include! limits recorded by the W12 spike.

/// The one injected service.
#[derive(Default)]
pub struct GreetingService {
    /// Empty by default; a real service would carry configuration here.
    suffix: String,
}

impl GreetingService {
    pub fn greet(&self, name: &str) -> String {
        format!("Hello, {name}!{}", self.suffix)
    }
}

/// The route handler named by `operation = "greet"`.
pub fn greet(service: &GreetingService) -> String {
    service.greet("world")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_is_usable_without_framework_imports() {
        assert_eq!(GreetingService::default().greet("kelson"), "Hello, kelson!");
    }
}
