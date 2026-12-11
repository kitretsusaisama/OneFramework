//! D25: an authored spec is untrusted input, and the framework — not the
//! author — decides whether it may ship.
//!
//! The demo is the consumer, so this is where the claim is proven: a spec an
//! author produced must compile into the REAL platform graph, and a spec that
//! does not must be refused by the REAL graph gates. The gate is not a second
//! opinion next to the framework; it is the framework's own rules.
//!
//! The spec below is the output of
//! `kelson ai:spec "book an appointment with a patient email and a date"`
//! (the authoring seam and its gate live in `kelson-codegen` and the console;
//! the runtime may not depend on the tooling class, so the fixture is
//! inlined here and the framework's answer to it is proven against the real
//! graph).

/// The authored spec, verbatim.
const AUTHORED_SPEC: &str = r#"
[module]
name = "book-an-appointment"
version = "0.1.0"
api = 1
maturity = "L0"
plane = "tenant"
description = "AI-authored spec: create"

[capabilities]
"create" = { profile = "COMMAND", inputs = ["email", "date", "patient"] }

[dependencies]
contracts = []

[[routes]]
method = "POST"
path = "/api/v1/book-an-appointment"
operation = "create"
capability = "create"
name = "create"

[[routes]]
method = "GET"
path = "/book-an-appointment"
operation = "create"
capability = "create"
name = "book-an-appointment-page"
plane = "web"
response = "html"
view = "pages.book-an-appointment-form"
public = true

[[validation]]
operation = "create"
field = "email"
rules = ["required", "email"]

[[validation]]
operation = "create"
field = "date"
rules = ["required", "date"]

[[validation]]
operation = "create"
field = "patient"
rules = ["required", "max:120"]
"#;

/// An authored spec compiles into the real graph: the operation is
/// published, the fields are enforced, and the module is addressable.
#[test]
fn an_authored_spec_compiles_into_the_real_graph() {
    let manifest = eghil_registry::ModuleManifest::from_toml(AUTHORED_SPEC)
        .expect("the authored manifest parses");
    let graph = eghil_registry::PlatformGraph::compile(vec![manifest])
        .expect("the authored module compiles into the graph");

    let module = graph.modules.first().expect("the module is in the graph");
    assert!(
        module.capabilities.contains_key("create"),
        "the operation the spec declared is published"
    );
    assert_eq!(
        module.validation.len(),
        3,
        "every field the spec declared is enforced by the edge"
    );
    assert!(
        graph
            .operations
            .contains_key(&format!("{}.create", module.name())),
        "the operation is addressable in the graph"
    );
}

/// The framework refuses an unknown rule in an authored spec: the rule
/// grammar is the framework's, and it is applied at graph compile time.
#[test]
fn an_unknown_rule_in_an_authored_spec_is_refused() {
    let tampered = AUTHORED_SPEC.replace(
        "rules = [\"required\", \"email\"]",
        "rules = [\"required\", \"email\", \"teleport:yes\"]",
    );
    let manifest = eghil_registry::ModuleManifest::from_toml(&tampered)
        .expect("the manifest shape still parses");
    let violations = eghil_registry::PlatformGraph::compile(vec![manifest])
        .expect_err("the graph refuses the unknown rule");
    assert!(
        violations
            .iter()
            .any(|violation| violation.code.contains("VALIDATION-RULE")),
        "{violations:?}"
    );
}

/// A field the spec declares but the operation's shape does not is refused
/// by the shape gate (GRAPH-VALIDATION-FIELD) rather than shipped.
#[test]
fn a_field_outside_the_declared_shape_is_refused() {
    let tampered = AUTHORED_SPEC.replace(
        "inputs = [\"email\", \"date\", \"patient\"]",
        "inputs = [\"email\", \"date\"]",
    );
    let manifest = eghil_registry::ModuleManifest::from_toml(&tampered)
        .expect("the manifest shape still parses");
    let violations = eghil_registry::PlatformGraph::compile(vec![manifest])
        .expect_err("the graph refuses a field outside the declared shape");
    assert!(
        violations
            .iter()
            .any(|violation| violation.code.contains("VALIDATION-FIELD")),
        "{violations:?}"
    );
}
