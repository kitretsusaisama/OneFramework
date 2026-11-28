//! A sibling module that uses crate paths, a local macro and cfg.

use crate::deep::NAME;
use crate::domain::GreetingService;

macro_rules! greeting_template {
    () => {
        "Hello, {}!"
    };
}

/// The route handler named by `operation = "hello"`.
pub fn hello(service: &GreetingService) -> String {
    format!(greeting_template!(), service.greet(NAME))
}

/// A `cfg`-disabled item: the attribute must be respected, not evaluated away
/// by a source rewrite.
#[cfg(any())]
pub fn never_compiled() -> &'static str {
    "disabled"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_handler_sees_the_crate_root_module() {
        assert_eq!(hello(&GreetingService::default()), "Hello, multi-file!");
    }
}
