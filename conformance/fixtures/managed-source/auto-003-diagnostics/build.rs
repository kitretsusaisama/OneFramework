//! Generate the wrapper even for the negative fixture; the compile error must
//! come from the user source, not from build-script validation.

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
        .expect("managed-source generation must succeed before rustc sees the user error");
}
