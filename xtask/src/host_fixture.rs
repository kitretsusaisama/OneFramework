//! `cargo xtask host-fixture` (W18, ADR 0031 §4): the out-of-tree proof of
//! the consumable surface.
//!
//! The fixture at `conformance/host-fixture` is excluded from the workspace
//! and its manifest names the facade and nothing else. This command has two
//! halves: the scan refuses a source that reaches past the facade (a pre-W16
//! alias name or an internal workspace crate), then the fixture's own tests
//! run from its own manifest, booting through `ApplicationHost` and asserting
//! the reserved host paths. A break here is a break of the published surface,
//! not of an internal crate, which is why the fixture is not a member.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::surface;

pub const CODE: &str = "HOST-FIXTURE-LEAK";
pub const FIXTURE_DIR: &str = "conformance/host-fixture";
/// The fixture's own package name: not a workspace member.
const FIXTURE_PACKAGE: &str = "eghil-host-fixture";
/// The one dependency the fixture may name: the facade crate.
const FACADE_KEY: &str = "eghil";

/// The sources the scan reads: every manifest and Rust file below the
/// fixture, never build output or the generated lock file. Shared with
/// `sdk_fixture` (ADR 0032 §4), which governs the same shape of proof.
pub(crate) fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if name == "target" {
                continue;
            }
            collect(&path, out);
        } else if name == "Cargo.toml" || name.ends_with(".rs") {
            out.push(path);
        }
    }
}

/// The names a facade-only consumer cannot carry: a pre-W16 alias spelling or
/// an internal workspace crate, in its package spelling or its Rust spelling.
fn name_leaks(text: &str, members: &BTreeMap<String, String>) -> Vec<String> {
    let mut leaks = Vec::new();
    // ADR-0054 retired `kelson`/`keel`; a facade-only fixture that still names
    // them is naming a package that no longer exists.
    //
    // Matched as whole name tokens, never as substrings: "eghil-testkit" ends in
    // "kit", and a naive `contains("keel")` would flag every correct manifest.
    let retired = text
        // Split on every separator, including `-` and `_`: a retired name can
        // appear as a segment of a longer one (`x-kelson-actor`) as well as a
        // whole token, and matching only whole tokens missed the former.
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|token| {
            let t = token.to_ascii_lowercase();
            t == "kelson" || t == "keel"
        });
    if retired {
        leaks.push("a retired alias name".to_string());
    }
    for package in members.keys() {
        if !package.starts_with("eghil-") {
            continue;
        }
        let rust_name = package.replace('-', "_");
        if text.contains(package.as_str()) || text.contains(&rust_name) {
            leaks.push(format!("internal crate `{package}`"));
        }
    }
    leaks.sort();
    leaks.dedup();
    leaks
}

/// The fixture's manifest must name the facade and no other dependency: every
/// dependency section other than the one `eghil = { path = .. }` line is a
/// second door out of the proof.
fn manifest_leaks(text: &str) -> Vec<String> {
    let mut leaks = Vec::new();
    let mut section = String::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed.trim_matches(['[', ']']).to_string();
            continue;
        }
        let dependency_section = section == "dependencies"
            || section == "dev-dependencies"
            || section == "build-dependencies"
            || section.ends_with(".dependencies")
            || section.ends_with(".dev-dependencies")
            || section.ends_with(".build-dependencies");
        if !dependency_section {
            continue;
        }
        let key = trimmed
            .split('=')
            .next()
            .unwrap_or_default()
            .trim()
            .trim_matches('"');
        if section == "dependencies" && key == FACADE_KEY {
            continue;
        }
        leaks.push(format!(
            "line {} declares dependency `{key}` in [{section}]; the fixture names the facade ({FACADE_KEY}) alone",
            index + 1
        ));
    }
    leaks
}

/// Every refusal the fixture raises, as one line each. Text reading only:
/// [`run`] builds the fixture only when this returns empty.
pub fn violations(root: &Path) -> Vec<String> {
    let dir = root.join(FIXTURE_DIR);
    if !dir.is_dir() {
        return vec![format!("{CODE}: {FIXTURE_DIR} is missing (ADR 0031 §4)")];
    }
    let ws = match surface::Workspace::load(root) {
        Ok(ws) => ws,
        Err(e) => return vec![format!("{CODE}: {e}")],
    };
    let mut violations = Vec::new();
    if ws.members.contains_key(FIXTURE_PACKAGE) {
        violations.push(format!(
            "{CODE}: {FIXTURE_PACKAGE} is a workspace member; the proof must stay out-of-tree"
        ));
    }
    match surface::read_toml(&root.join("Cargo.toml")) {
        Ok(root_toml) => {
            let excluded = root_toml
                .get("workspace")
                .and_then(|w| w.get("exclude"))
                .and_then(|e| e.as_array())
                .map(|entries| {
                    entries
                        .iter()
                        .any(|entry| entry.as_str() == Some(FIXTURE_DIR))
                })
                .unwrap_or(false);
            if !excluded {
                violations.push(format!(
                    "{CODE}: the root Cargo.toml does not exclude {FIXTURE_DIR} from the workspace"
                ));
            }
        }
        Err(e) => violations.push(format!("{CODE}: {e}")),
    }
    let mut files = Vec::new();
    collect(&dir, &mut files);
    files.sort();
    if files.is_empty() {
        violations.push(format!("{CODE}: {FIXTURE_DIR} carries no sources"));
    }
    for path in files {
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string()
            .replace('\\', "/");
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                violations.push(format!("{CODE}: cannot read {rel}: {e}"));
                continue;
            }
        };
        for leak in name_leaks(&text, &ws.members) {
            violations.push(format!("{CODE}: {rel} carries {leak}"));
        }
        if path.file_name() == Some("Cargo.toml".as_ref()) {
            for leak in manifest_leaks(&text) {
                violations.push(format!("{CODE}: {rel} {leak}"));
            }
        }
    }
    violations
}

/// Scan, then build and run the fixture from its own manifest. The artifact
/// directory lives under the workspace `target/` so one clean reclaims it.
pub fn run(_args: &[String], root: &Path) -> ExitCode {
    let violations = violations(root);
    if !violations.is_empty() {
        for violation in &violations {
            println!("host-fixture [!!] {violation}");
        }
        return ExitCode::FAILURE;
    }
    println!("host-fixture: sources clean (the facade is the only dependency)");

    let manifest = root.join(FIXTURE_DIR).join("Cargo.toml");
    let target = root.join("target").join("host-fixture");
    let status = std::process::Command::new("cargo")
        .arg("test")
        .arg("--manifest-path")
        .arg(&manifest)
        .arg("--target-dir")
        .arg(&target)
        .current_dir(root)
        .status();
    match status {
        Ok(status) if status.success() => {
            println!(
                "host-fixture: fixture tests green (the reserved paths boot through the facade)"
            );
            ExitCode::SUCCESS
        }
        Ok(status) => {
            println!("host-fixture [!!] {CODE}: the fixture tests failed ({status})");
            ExitCode::FAILURE
        }
        Err(e) => {
            println!("host-fixture [!!] {CODE}: cannot run cargo test: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A synthetic workspace root: one internal member (`eghil-port`), the
    /// facade member (`eghil`) and the excluded fixture directory.
    fn fixture(tag: &str, manifest: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "eghil-xtask-host-fixture-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("platform/eghil-port/src")).unwrap();
        std::fs::create_dir_all(root.join("framework/eghil/src")).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nresolver = \"2\"\nmembers = [\"platform/eghil-port\", \"framework/eghil\"]\n\
             exclude = [\"conformance/host-fixture\"]\n",
        )
        .unwrap();
        std::fs::write(
            root.join("platform/eghil-port/Cargo.toml"),
            "[package]\nname = \"eghil-port\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("framework/eghil/Cargo.toml"),
            "[package]\nname = \"eghil\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        let dir = root.join(FIXTURE_DIR);
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), manifest).unwrap();
        std::fs::write(dir.join("tests/boots.rs"), "// the proof\n").unwrap();
        root
    }

    const MANIFEST: &str = "[package]\nname = \"eghil-host-fixture\"\nversion = \"0.1.0\"\n\
                            edition = \"2021\"\n\n[dependencies]\n\
                            eghil = { path = \"../../framework/eghil\" }\n";

    #[test]
    fn the_live_fixture_is_facade_only() {
        // The freeze itself, against the real workspace (ADR 0031 §4).
        let root = crate::root_dir();
        let violations = violations(root);
        assert_eq!(violations, Vec::<String>::new(), "{violations:?}");
    }

    #[test]
    fn a_pre_w16_alias_name_is_a_leak() {
        let root = fixture("alias", MANIFEST);
        std::fs::write(
            root.join(FIXTURE_DIR).join("tests/boots.rs"),
            "use eghil::kelson_http;\n",
        )
        .unwrap();
        let violations = violations(&root);
        assert!(
            violations.iter().any(|v| v.contains("retired alias")),
            "{violations:?}"
        );
    }

    #[test]
    fn an_internal_crate_is_a_leak_in_either_spelling() {
        let root = fixture("internal", MANIFEST);
        std::fs::write(
            root.join(FIXTURE_DIR).join("tests/boots.rs"),
            "use eghil_port::Port;\n",
        )
        .unwrap();
        let violations = violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("internal crate `eghil-port`")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_second_dependency_is_refused() {
        let manifest = format!("{MANIFEST}serde = \"1\"\n");
        let root = fixture("second-dep", &manifest);
        let violations = violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("declares dependency `serde`")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_dev_dependency_section_is_refused() {
        let manifest = format!(
            "{MANIFEST}\n[dev-dependencies]\nkeel = {{ path = \"../../framework/eghil\" }}\n"
        );
        let root = fixture("dev-dep", &manifest);
        let violations = violations(&root);
        assert!(
            violations.iter().any(|v| v.contains("[dev-dependencies]")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_member_instead_of_an_excluded_proof_is_refused() {
        let root = fixture("member", MANIFEST);
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nresolver = \"2\"\nmembers = [\"platform/eghil-port\", \"framework/eghil\", \
             \"conformance/host-fixture\"]\n",
        )
        .unwrap();
        let violations = violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("is a workspace member")),
            "{violations:?}"
        );
        assert!(
            violations.iter().any(|v| v.contains("does not exclude")),
            "{violations:?}"
        );
    }
}
