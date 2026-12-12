//! `cargo xtask sdk-fixture` (W19, ADR 0032 §4): the two-door proof of the SDK
//! surface.
//!
//! The fixture at `conformance/sdk-fixture` is excluded from the workspace and
//! its manifest names the two doors — the facade and the test harness — and
//! nothing else. Like `host_fixture` the command has two halves, and the order
//! is the point: the scan refuses a source that reaches past the doors *before*
//! the tests run, because a green run of a leaked suite would hide the leak.
//!
//! The scan is deliberately not `host_fixture`'s: a facade module path literally
//! contains an internal crate name (`eghil_framework::eghil_session::…`), so an
//! internal name behind `::` is the door's own path and legal, while a bare one
//! means the consumer bypassed the facade (ADR 0032 §2). The manifest rule is
//! stricter instead: two dependency keys, no other dependency section.

use std::path::Path;
use std::process::ExitCode;

use crate::host_fixture::collect;
use crate::surface;

pub const FIXTURE_DIR: &str = "conformance/sdk-fixture";
/// The fixture's own package name: never a workspace member.
const FIXTURE_PACKAGE: &str = "eghil-sdk-fixture";
/// The two doors, as manifest dependency keys (ADR 0032 §1).
const DOOR_KEYS: [&str; 2] = ["eghil", "eghil-testkit"];
/// Names the two-door rule never refuses: the doors in either spelling and the
/// fixture's own package. Everything else starting `keel_`/`eghil-` names an
/// internal crate, and is legal only behind `::`.
const DOOR_NAMES: [&str; 6] = [
    "eghil",
    "eghil-testkit",
    "eghil_framework",
    "eghil_testkit",
    "eghil-sdk-fixture",
    "eghil_sdk_fixture",
];

const MISSING: &str = "SDK-FIXTURE-MISSING";
const MEMBER: &str = "SDK-FIXTURE-MEMBER";
const EXCLUDE: &str = "SDK-FIXTURE-EXCLUDE";
const EMPTY: &str = "SDK-FIXTURE-EMPTY";
const MANIFEST: &str = "SDK-FIXTURE-MANIFEST";
const LEAK: &str = "SDK-FIXTURE-LEAK";

/// A name character: the run a token is cut on. `-` belongs to manifests, `_`
/// to Rust paths, so one scan reads both trees.
fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

/// The two-door rule (ADR 0032 §2), mechanically: every `keel_`/`eghil-` name is
/// a leak unless it is a door's own name or sits immediately behind `::`, and no
/// `eghil` spelling may appear at all.
fn name_leaks(text: &str) -> Vec<String> {
    let mut leaks = Vec::new();
    // ADR-0054 retired `kelson`/`keel`. A fixture still naming them is naming a
    // package that no longer exists, so those are the leak now — not `eghil`.
    //
    // Matched as whole name tokens, never as substrings: "eghil-testkit" ends in
    // "kit", and a naive `contains("keel")` would flag every correct manifest.
    let retired = text
        // Split on every separator, including `-` and `_`: a retired name can
        // appear as a segment of a longer one (`x-kelson-actor`) as well as a
        // whole token, and matching only whole tokens missed the former.
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_ascii_lowercase)
        .any(|t| t == "kelson" || t == "keel");
    if retired {
        leaks.push("a retired alias name".to_string());
    }
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if !is_name_char(chars[index]) {
            index += 1;
            continue;
        }
        let start = index;
        while index < chars.len() && is_name_char(chars[index]) {
            index += 1;
        }
        let token: String = chars[start..index].iter().collect();
        let lower = token.to_ascii_lowercase();
        if !(lower.starts_with("eghil_") || lower.starts_with("eghil-")) {
            continue;
        }
        if DOOR_NAMES.contains(&lower.as_str()) {
            continue;
        }
        let behind_a_door = start >= 2 && chars[start - 1] == ':' && chars[start - 2] == ':';
        if behind_a_door {
            continue;
        }
        leaks.push(format!(
            "`{token}` names an internal crate outside a door path"
        ));
    }
    leaks.sort();
    leaks.dedup();
    leaks
}

/// The manifest rule (ADR 0032 §1): the two doors are the only dependencies, no
/// other dependency section exists, and the fixture closes its own workspace —
/// the tree above `eghil-platform` is itself a workspace, so an empty
/// `[workspace]` table is what keeps the proof out-of-tree.
fn manifest_leaks(text: &str) -> Vec<String> {
    let mut leaks = Vec::new();
    let mut section = String::new();
    let mut declared: Vec<String> = Vec::new();
    let mut closes_its_own_workspace = false;
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed.trim_matches(['[', ']']).to_string();
            if section == "workspace" {
                closes_its_own_workspace = true;
            }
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
        if section == "dependencies" && DOOR_KEYS.contains(&key) {
            declared.push(key.to_string());
            continue;
        }
        leaks.push(format!(
            "line {} declares dependency `{key}` in [{section}]; the fixture names the two doors ({}) alone",
            index + 1,
            DOOR_KEYS.join(" / ")
        ));
    }
    for door in DOOR_KEYS {
        if !declared.iter().any(|key| key == door) {
            leaks.push(format!(
                "the manifest does not declare the `{door}` door in [dependencies]"
            ));
        }
    }
    if !closes_its_own_workspace {
        leaks.push(
            "the manifest declares no empty [workspace] table, so it joins the workspace above it"
                .to_string(),
        );
    }
    leaks
}

/// Every refusal the fixture raises, one line each. Text reading only: [`run`]
/// builds the fixture only when this returns empty.
pub fn violations(root: &Path) -> Vec<String> {
    let dir = root.join(FIXTURE_DIR);
    if !dir.is_dir() {
        return vec![format!("{MISSING}: {FIXTURE_DIR} is missing (ADR 0032 §1)")];
    }
    let ws = match surface::Workspace::load(root) {
        Ok(ws) => ws,
        Err(e) => return vec![format!("{MEMBER}: cannot read the workspace: {e}")],
    };
    let mut violations = Vec::new();
    if ws.members.contains_key(FIXTURE_PACKAGE) {
        violations.push(format!(
            "{MEMBER}: {FIXTURE_PACKAGE} is a workspace member; the proof must stay out-of-tree"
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
                    "{EXCLUDE}: the root Cargo.toml does not exclude {FIXTURE_DIR} from the workspace"
                ));
            }
        }
        Err(e) => violations.push(format!("{EXCLUDE}: {e}")),
    }
    let mut files = Vec::new();
    collect(&dir, &mut files);
    files.sort();
    if files.is_empty() {
        violations.push(format!("{EMPTY}: {FIXTURE_DIR} carries no sources"));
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
                violations.push(format!("{EMPTY}: cannot read {rel}: {e}"));
                continue;
            }
        };
        for leak in name_leaks(&text) {
            violations.push(format!("{LEAK}: {rel} carries {leak}"));
        }
        if path.file_name() == Some("Cargo.toml".as_ref()) {
            for leak in manifest_leaks(&text) {
                violations.push(format!("{MANIFEST}: {rel} {leak}"));
            }
        }
    }
    violations
}

/// Scan, then build and run the fixture from its own manifest. Both paths are
/// absolute and the working directory is the workspace root: a relative
/// `..\..\` target dir overflows MAX_PATH in the MSVC linker's response file.
pub fn run(_args: &[String], root: &Path) -> ExitCode {
    let violations = violations(root);
    if !violations.is_empty() {
        for violation in &violations {
            println!("sdk-fixture [!!] {violation}");
        }
        return ExitCode::FAILURE;
    }
    println!("sdk-fixture: sources are two-door only (the facade and the harness)");

    let manifest = root.join(FIXTURE_DIR).join("Cargo.toml");
    let target = root.join("target").join("sdk-fixture");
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
                "sdk-fixture: the eight family suites are green (behaviour reached through a door)"
            );
            ExitCode::SUCCESS
        }
        Ok(status) => {
            println!("sdk-fixture [!!] the fixture tests failed ({status})");
            ExitCode::FAILURE
        }
        Err(e) => {
            println!("sdk-fixture [!!] cannot run cargo test: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    /// A synthetic workspace root: the facade, the harness, one internal crate
    /// the fixture must not name, and the excluded fixture directory.
    fn fixture(tag: &str, manifest: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "eghil-xtask-sdk-fixture-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("platform/eghil-session/src")).unwrap();
        std::fs::create_dir_all(root.join("framework/eghil/src")).unwrap();
        std::fs::create_dir_all(root.join("tooling/eghil-testkit/src")).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nresolver = \"2\"\nmembers = [\"platform/eghil-session\", \
             \"framework/eghil\", \"tooling/eghil-testkit\"]\n\
             exclude = [\"conformance/sdk-fixture\"]\n",
        )
        .unwrap();
        for (member, package) in [
            ("platform/eghil-session", "eghil-session"),
            ("framework/eghil", "eghil"),
            ("tooling/eghil-testkit", "eghil-testkit"),
        ] {
            std::fs::write(
                root.join(member).join("Cargo.toml"),
                format!("[package]\nname = \"{package}\"\nversion = \"0.1.0\"\n"),
            )
            .unwrap();
        }
        let dir = root.join(FIXTURE_DIR);
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), manifest).unwrap();
        std::fs::write(dir.join("tests/authn.rs"), "// the proof\n").unwrap();
        root
    }

    const MANIFEST: &str = "[package]\nname = \"eghil-sdk-fixture\"\nversion = \"0.1.0\"\n\
                            edition = \"2021\"\npublish = false\n\n[workspace]\n\n\
                            [dependencies]\neghil = { path = \"../../framework/eghil\" }\n\
                            eghil-testkit = { path = \"../../tooling/eghil-testkit\" }\n";

    /// The freeze itself, against the live tree (ADR 0032 §4): the gate that
    /// governs the crate must not have drifted from it.
    #[test]
    fn the_live_fixture_is_two_door_only() {
        let root = crate::root_dir();
        let violations = violations(root);
        assert_eq!(violations, Vec::<String>::new(), "{violations:?}");
    }

    #[test]
    fn a_bare_internal_crate_is_a_leak() {
        let root = fixture("bare", MANIFEST);
        std::fs::write(
            root.join(FIXTURE_DIR).join("tests/authn.rs"),
            "use eghil_session::InMemorySessionStore;\n",
        )
        .unwrap();
        let violations = violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("`eghil_session` names an internal crate outside a door path")),
            "{violations:?}"
        );
    }

    #[test]
    fn an_internal_name_behind_a_door_is_the_doors_own_path() {
        let root = fixture("qualified", MANIFEST);
        std::fs::write(
            root.join(FIXTURE_DIR).join("tests/authn.rs"),
            "use eghil_framework::eghil_session::InMemorySessionStore;\n\
             use eghil_testkit::StorageFake;\n\
             fn _port(store: &dyn eghil_framework::eghil_storage::StoragePort) { let _ = store; }\n",
        )
        .unwrap();
        let violations = violations(&root);
        assert_eq!(violations, Vec::<String>::new(), "{violations:?}");
    }

    #[test]
    fn a_third_door_is_refused() {
        let manifest = format!("{MANIFEST}serde = \"1\"\n");
        let root = fixture("third", &manifest);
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
        let manifest = format!("{MANIFEST}\n[dev-dependencies]\nkeel-testkit = \"1\"\n");
        let root = fixture("dev", &manifest);
        let violations = violations(&root);
        assert!(
            violations.iter().any(|v| v.contains("[dev-dependencies]")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_missing_door_is_refused() {
        let manifest = MANIFEST.replace(
            "eghil-testkit = { path = \"../../tooling/eghil-testkit\" }\n",
            "",
        );
        let root = fixture("one-door", &manifest);
        let violations = violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("does not declare the `eghil-testkit` door")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_manifest_that_joins_the_workspace_above_it_is_refused() {
        let manifest = MANIFEST.replace("\n[workspace]\n", "");
        let root = fixture("no-table", &manifest);
        let violations = violations(&root);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("no empty [workspace] table")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_member_instead_of_an_excluded_proof_is_refused() {
        let root = fixture("member", MANIFEST);
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nresolver = \"2\"\nmembers = [\"platform/eghil-session\", \
             \"framework/eghil\", \"tooling/eghil-testkit\", \"conformance/sdk-fixture\"]\n",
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

    #[test]
    fn a_eghil_spelling_is_a_leak() {
        let root = fixture("retired-name", MANIFEST);
        std::fs::write(
            root.join(FIXTURE_DIR).join("tests/authn.rs"),
            "const HEADER: &str = \"x-kelson-actor\";\n",
        )
        .unwrap();
        let violations = violations(&root);
        assert!(
            violations.iter().any(|v| v.contains("retired alias")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_fixture_that_carries_no_sources_proves_nothing() {
        let root = fixture("empty", MANIFEST);
        let dir = root.join(FIXTURE_DIR);
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        let violations = violations(&root);
        assert!(
            violations.iter().any(|v| v.contains("carries no sources")),
            "{violations:?}"
        );
    }

    #[test]
    fn a_missing_fixture_is_named_as_such() {
        let root = std::env::temp_dir().join(format!(
            "eghil-xtask-sdk-fixture-missing-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let violations = violations(&root);
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert!(violations[0].starts_with(MISSING), "{violations:?}");
    }
}
