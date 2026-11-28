// Multi-file user source. No Kelson imports and no route registration: the
// generated wrapper includes this file and resolves its module tree in place.
//
// This fixture exercises nested modules, `#[path]`, `cfg`, derive/macro use,
// visibility and test modules. Item-level `///` docs work through `include!`;
// file-level `//!` docs are the known include! limit recorded by the spike.

mod domain;
mod handlers;

#[path = "nested/deep.rs"]
mod deep;

pub use domain::GreetingService;
pub use handlers::hello;

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn nested_and_path_modules_resolve_through_the_wrapper() {
        assert_eq!(crate::deep::NAME, "multi-file");
        assert_eq!(hello(&GreetingService::default()), "Hello, multi-file!");
    }
}
