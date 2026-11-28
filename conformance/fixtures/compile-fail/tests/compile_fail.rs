//! Compile-fail conformance suite (TST-07 / ARCH-002 / MNC-P1-6).

#[test]
#[ignore = "blocked: P2.2.1 Secret redaction & facade type-state"]
fn compile_fail_fixtures() {
    let t = trybuild::TestCases::new();
    t.compile_fail("tests/fail/secret_debug_leaks.rs");
    t.compile_fail("tests/fail/host_import_not_granted.rs");
    t.pass("tests/pass/modelstore_requires_tenant_arg.rs");
}

