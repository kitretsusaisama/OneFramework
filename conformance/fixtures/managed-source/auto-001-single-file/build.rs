//! Generate the managed-source wrapper under Cargo's OUT_DIR.
//!
//! The fixture owns no registration code and no Kelson imports in `src/app.rs`;
//! the wrapper is the only generated file and is never written back to source.

fn main() {
    for path in ["module.toml", "managed.toml", "src/app.rs"] {
        println!("cargo:rerun-if-changed={path}");
    }
    let manifest_dir = std::path::PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by Cargo"),
    );
    let out_dir =
        std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by Cargo"));
    eghil_codegen::managed::write(&manifest_dir, &out_dir)
        .expect("managed-source generation must succeed");
}
