//! `kelson new` name validation and destination safety (RFC DX-005 / DX-006).
//!
//! The original `cmd_new` was `args.get(1).unwrap_or("my-app")` followed by
//! `fs::write(cwd.join(app), ...)`. Three things were wrong with that:
//!
//! 1. `cwd.join(app)` is not a containment check. `kelson new ../EVIL` wrote ten
//!    files into the parent of the working directory, outside the project the
//!    user thought they were creating.
//! 2. A non-empty destination was silently overwritten. There was no `--force`
//!    and no conflict detection.
//! 3. Nothing validated the name, so `kelson new /etc` and `kelson new CON`
//!    were accepted on Windows, where `CON` is a device, not a file.
//!
//! This module is the single place those rules live. It is pure except for the
//! filesystem reads needed to canonicalise and to detect an existing tree.

use std::path::{Component, Path, PathBuf};

use crate::scaffold::crate_name;
use crate::CliDiagnostic;

/// The maximum length accepted for an application id.
///
/// Cargo package names are limited to 64 characters, and the id is used as the
/// package name, so 63 leaves room for the `a` prefix `crate_name` may add.
const MAX_APP_ID_LEN: usize = 63;

/// Names that would collide with a directory the developer already relies on,
/// or that read as a command rather than a project.
///
/// Matching is case-insensitive and applies before any extension split, so a
/// future `CON.txt` is refused by the same rule as `CON`.
const RESERVED: &[&str] = &[
    "app",
    "bin",
    "build",
    "crates",
    "conformance",
    "core",
    "dist",
    "docs",
    "examples",
    "framework",
    "kelson",
    "keel",
    "kernel",
    "lib",
    "main",
    "node_modules",
    "platform",
    "root",
    "scripts",
    "specs",
    "src",
    "target",
    "temp",
    "test",
    "tests",
    "tmp",
    "tooling",
    "tools",
    "xtask",
];

/// Build a diagnostic with the evidence code the exit-code classifier reads.
pub(crate) fn name_diagonal(
    what: String,
    why: String,
    evidence: &str,
    remedy: String,
    safest: Vec<String>,
) -> CliDiagnostic {
    CliDiagnostic {
        what,
        why,
        file: None,
        evidence: evidence.to_string(),
        remedy,
        safe_remediation_list: safest,
    }
}

/// Validate an application id against the documented grammar.
///
/// Grammar: `^[a-z][a-z0-9-]{1,62}$` — a lowercase letter followed by 1-62
/// lowercase letters, digits or hyphens. That is 2 to 63 characters total. A
/// single-character id is refused because `cargo` rejects one-character package
/// names as too similar to a builtin, and a trailing hyphen is refused because
/// it produces an invalid crate name.
///
/// On top of the grammar this refuses the things the grammar cannot express:
/// path separators (`/`, `\`), `..`, a leading `-` (which clap would otherwise
/// eat as a flag), Windows device names, and the reserved list.
pub fn validate_app_id(app_id: &str) -> Result<(), CliDiagnostic> {
    if app_id.is_empty() {
        return Err(name_diagonal(
            "empty application name".into(),
            "an application needs a name".into(),
            "ERR_INVALID_NAME",
            "pass a name, for example `kelson new my-app`".into(),
            vec!["kelson new my-app".into()],
        ));
    }

    // Traversal markers first, and `..` before the separator check, so a name
    // that climbs out reports the escape rather than the generic "contains a
    // separator" message. `..` is the more specific and more serious signal:
    // `app/../b` and `../EVIL` are both attempts to leave the parent, and
    // calling that a separator problem under-describes it.
    if app_id.contains("..") {
        return Err(name_diagonal(
            format!("application name {app_id:?} contains `..`"),
            "`..` would resolve to the parent directory and escape the intended target".into(),
            "ERR_PATH_TRAVERSAL",
            "pass a bare name such as `my-app`".into(),
            vec!["kelson new my-app".into()],
        ));
    }
    if app_id.contains('/') || app_id.contains('\\') {
        return Err(name_diagonal(
            format!("application name {app_id:?} contains a path separator"),
            "a name is a single directory component, not a path; joining it would \
             let the command write outside the intended parent"
                .into(),
            "ERR_UNSAFE_NAME",
            "pass a bare name such as `my-app`; create nested projects from their parent directory"
                .into(),
            vec!["kelson new my-app".into()],
        ));
    }
    if app_id.starts_with('-') {
        return Err(name_diagonal(
            format!("application name {app_id:?} starts with `-`"),
            "a value starting with `-` is parsed as a flag".into(),
            "ERR_INVALID_NAME",
            "pass a name that starts with a lowercase letter".into(),
            vec!["kelson new my-app".into()],
        ));
    }
    if is_windows_device_name(app_id) {
        return Err(name_diagonal(
            format!("application name {app_id:?} is a reserved Windows device name"),
            "Windows treats CON/PRN/AUX/NUL/COM1-9/LPT1-9 as devices, so the directory \
             cannot be created and writes are redirected to the device"
                .into(),
            "ERR_RESERVED_NAME",
            "pick a different name".into(),
            vec!["kelson new my-app".into()],
        ));
    }
    if is_reserved(app_id) {
        return Err(name_diagonal(
            format!("application name {app_id:?} is reserved"),
            format!(
                "{} is a directory or command name the framework already uses",
                app_id
            ),
            "ERR_RESERVED_NAME",
            "pick a project-specific name such as `my-app`".into(),
            vec!["kelson new my-app".into()],
        ));
    }

    // The documented grammar.
    let mut chars = app_id.chars();
    let Some(first) = chars.next() else {
        unreachable!("empty name handled above")
    };
    if !first.is_ascii_lowercase() {
        return Err(name_diagonal(
            format!("application name {app_id:?} must start with a lowercase ASCII letter"),
            "the name becomes a Cargo package name, which must be lowercase".into(),
            "ERR_INVALID_NAME",
            "use lowercase letters, digits and hyphens, starting with a letter".into(),
            vec![format!(
                "kelson new {}",
                app_id.to_ascii_lowercase().replace([' ', '_'], "-")
            )],
        ));
    }
    if app_id.len() > MAX_APP_ID_LEN {
        return Err(name_diagonal(
            format!("application name is {} characters", app_id.len()),
            format!("the maximum is {MAX_APP_ID_LEN} characters"),
            "ERR_INVALID_NAME",
            "use a shorter name".into(),
            vec![],
        ));
    }
    for c in chars {
        if !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            return Err(name_diagonal(
                format!("application name {app_id:?} contains the character {c:?}"),
                "only lowercase ASCII letters, digits and hyphens are accepted".into(),
                "ERR_INVALID_NAME",
                "replace the character with a lowercase letter, a digit or a hyphen".into(),
                vec![],
            ));
        }
    }
    if app_id.ends_with('-') {
        return Err(name_diagonal(
            format!("application name {app_id:?} ends with `-`"),
            "a trailing hyphen produces an invalid Cargo package name".into(),
            "ERR_INVALID_NAME",
            "end the name with a letter or digit".into(),
            vec![],
        ));
    }
    if app_id.len() < 2 {
        return Err(name_diagonal(
            format!("application name {app_id:?} is too short"),
            "the minimum is 2 characters".into(),
            "ERR_INVALID_NAME",
            "use at least two characters".into(),
            vec![],
        ));
    }
    Ok(())
}

fn is_windows_device_name(app_id: &str) -> bool {
    // Strip a trailing extension: `CON.txt` is still the CON device.
    let stem = app_id
        .split('.')
        .next()
        .unwrap_or(app_id)
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let bytes = stem.as_bytes();
    if bytes.len() == 4 {
        let (prefix, digit) = stem.split_at(3);
        if matches!(prefix, "COM" | "LPT") && (('1'..='9').contains(&digit.chars().next().unwrap()))
        {
            return true;
        }
    }
    false
}

fn is_reserved(app_id: &str) -> bool {
    let lower = app_id.to_ascii_lowercase();
    RESERVED.contains(&lower.as_str())
}

/// Resolve the directory `kelson new` is allowed to write into.
///
/// The name has already been validated as a single component, but this does the
/// enforcement rather than trusting the caller:
///
/// * `parent` is canonicalised, so a symlinked working directory is followed
///   once and the comparison is between real paths;
/// * the candidate must be `parent` plus exactly one normal component — no
///   `..`, no root, no prefix, no extra separators;
/// * if the candidate already exists it is canonicalised too, and must still be
///   inside `parent`. That catches a pre-existing symlink or junction pointing
///   somewhere else, which is the one case the component check cannot see.
pub fn resolve_destination(parent: &Path, app_id: &str) -> Result<PathBuf, CliDiagnostic> {
    let real_parent = std::fs::canonicalize(parent).map_err(|e| CliDiagnostic {
        what: format!("cannot resolve the working directory {}", parent.display()),
        why: e.to_string(),
        file: Some(parent.display().to_string()),
        evidence: "ERR_UNRESOLVABLE_CWD".into(),
        remedy: "run the command from a directory that exists and is readable".into(),
        safe_remediation_list: vec![],
    })?;

    let candidate = real_parent.join(app_id);

    let mut components = candidate
        .strip_prefix(&real_parent)
        .map_err(|_| {
            name_diagonal(
                format!(
                    "{} is outside {}",
                    candidate.display(),
                    real_parent.display()
                ),
                "the destination did not start with the working directory".into(),
                "ERR_UNSAFE_DESTINATION",
                "pass a bare application name".into(),
                vec![],
            )
        })?
        .components();

    let only = components.next();
    let extra = components.next();
    match (only, extra) {
        (Some(Component::Normal(_)), None) => {}
        _ => {
            return Err(name_diagonal(
                format!(
                    "{} is not a direct child of the working directory",
                    candidate.display()
                ),
                "the destination must be exactly one directory below where the command runs".into(),
                "ERR_UNSAFE_DESTINATION",
                "pass a bare application name such as `my-app`".into(),
                vec!["kelson new my-app".into()],
            ))
        }
    }

    if candidate.exists() {
        let real_candidate = std::fs::canonicalize(&candidate).map_err(|e| CliDiagnostic {
            what: format!(
                "cannot resolve existing destination {}",
                candidate.display()
            ),
            why: e.to_string(),
            file: Some(candidate.display().to_string()),
            evidence: "ERR_UNSAFE_DESTINATION".into(),
            remedy: "inspect the path by hand before retrying".into(),
            safe_remediation_list: vec![],
        })?;
        if !real_candidate.starts_with(&real_parent) || real_candidate == real_parent {
            return Err(name_diagonal(
                format!(
                    "{} resolves outside {}",
                    candidate.display(),
                    real_parent.display()
                ),
                format!(
                    "the path is a link or junction to {}, so writing there would modify a \
                     directory the command was not pointed at",
                    real_candidate.display()
                ),
                "ERR_UNSAFE_DESTINATION",
                "remove the link, or choose a different name".into(),
                vec![],
            ));
        }
    }

    Ok(candidate)
}

/// The state of the destination directory before anything is written.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DestinationState {
    /// Does not exist. `kelson new` creates it.
    Absent,
    /// Exists and is empty. `kelson new` uses it.
    Empty,
    /// Exists and already looks like the same application: safe to re-run.
    SameApplication,
    /// Exists with unrelated content.
    Occupied,
    /// Exists but is a regular file, not a directory.
    NotADirectory,
}

impl DestinationState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Empty => "empty",
            Self::SameApplication => "same_application",
            Self::Occupied => "occupied",
            Self::NotADirectory => "not_a_directory",
        }
    }
}

/// Inspect a resolved destination without writing anything.
///
/// `SameApplication` means the directory has a `Cargo.toml` whose
/// `[package] name` equals the crate name this command would generate. That is
/// the one case `--force` is willing to overwrite, because it is the project
/// the user is asking to regenerate rather than a project that happened to be
/// in the way.
pub fn inspect_destination(destination: &Path, app_id: &str) -> DestinationState {
    if !destination.exists() {
        return DestinationState::Absent;
    }
    if !destination.is_dir() {
        return DestinationState::NotADirectory;
    }
    let mut entries = match std::fs::read_dir(destination) {
        Ok(entries) => entries,
        // Unreadable is not empty; treat it as occupied so we refuse.
        Err(_) => return DestinationState::Occupied,
    };
    if entries.next().is_none() {
        return DestinationState::Empty;
    }

    if let Some(manifest) = read_manifest_package_name(destination) {
        if manifest == crate_name(app_id) {
            return DestinationState::SameApplication;
        }
    }
    DestinationState::Occupied
}

/// Read `[package].name` from `<dir>/Cargo.toml`, if it parses.
pub fn read_manifest_package_name(dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(dir.join("Cargo.toml")).ok()?;
    let parsed: toml::Value = toml::from_str(&raw).ok()?;
    parsed
        .get("package")?
        .get("name")?
        .as_str()
        .map(str::to_string)
}

/// Produce the refusal the caller asked for when a destination is unusable.
pub fn refuse_destination(
    destination: &Path,
    state: &DestinationState,
    app_id: &str,
    force: bool,
) -> CliDiagnostic {
    let path = destination.display().to_string();
    match state {
        DestinationState::NotADirectory => name_diagonal(
            format!("{path} exists and is not a directory"),
            "the application target must be a directory or not exist at all".into(),
            "ERR_FILE_EXISTS",
            format!("choose a different name, or remove {path} yourself"),
            vec![],
        ),
        DestinationState::Occupied if force => {
            let foreign = read_manifest_package_name(destination).unwrap_or_default();
            name_diagonal(
                format!("{path} is not a Kelson application for {app_id:?}"),
                if foreign.is_empty() {
                    format!("--force only overwrites the generated project for {app_id:?}; this directory's contents are not recognisably that project")
                } else {
                    format!("--force only overwrites the generated project for {app_id:?}; this directory's Cargo.toml declares package name {foreign:?}")
                },
                "ERR_FOREIGN_MANIFEST",
                "pick a fresh name, or delete the directory yourself once you have checked what is in it"
                    .into(),
                vec![format!("kelson new {app_id}-2")],
            )
        }
        _ => name_diagonal(
            format!("{path} is not empty"),
            "kelson new writes a whole project; it will not merge into an existing directory"
                .into(),
            "ERR_FILE_EXISTS",
            format!(
                "choose a fresh name, remove the directory, or pass --force if it is the project for {app_id:?} that you want regenerated"
            ),
            vec![format!("kelson new {}", app_id)],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(app_id: &str) -> Option<String> {
        validate_app_id(app_id).err().map(|d| d.evidence)
    }

    #[test]
    fn accepts_the_documented_grammar() {
        for ok in ["my-app", "orders", "a1", "kelson-app-2", "x9"] {
            assert!(validate_app_id(ok).is_ok(), "{ok} should be accepted");
        }
    }

    #[test]
    fn rejects_traversal_before_the_character_set() {
        // `..` is checked before the separator, so a name that climbs out is
        // reported as an escape rather than as "contains a separator". The
        // separator-only case below still exercises the other branch.
        assert_eq!(code("../EVIL").as_deref(), Some("ERR_PATH_TRAVERSAL"));
        assert_eq!(code("a/../../b").as_deref(), Some("ERR_PATH_TRAVERSAL"));
        assert_eq!(code(r"a\..\b").as_deref(), Some("ERR_PATH_TRAVERSAL"));
        assert_eq!(code("..").as_deref(), Some("ERR_PATH_TRAVERSAL"));
        // A separator with no `..` is still refused, by the separator rule.
        assert_eq!(code("app/sub").as_deref(), Some("ERR_UNSAFE_NAME"));
        assert_eq!(code(r"app\sub").as_deref(), Some("ERR_UNSAFE_NAME"));
        assert_eq!(code("/absolute").as_deref(), Some("ERR_UNSAFE_NAME"));
    }

    #[test]
    fn rejects_windows_device_names() {
        for bad in [
            "con", "CON", "prn", "aux", "nul", "com1", "com9", "lpt1", "lpt9",
        ] {
            assert_eq!(
                code(bad).as_deref(),
                Some("ERR_RESERVED_NAME"),
                "{bad} must be refused"
            );
        }
        // COM0 and COM10 are ordinary names, not devices.
        assert!(validate_app_id("com0").is_ok());
        assert!(validate_app_id("com10").is_ok());
    }

    #[test]
    fn rejects_reserved_project_names() {
        for bad in ["src", "target", "kelson", "kernel", "tests"] {
            assert_eq!(code(bad).as_deref(), Some("ERR_RESERVED_NAME"));
        }
    }

    #[test]
    fn rejects_grammar_violations() {
        for bad in [
            "MyApp", "-app", "app-", "app_name", "app name", "1app", "app.x",
        ] {
            assert_eq!(
                code(bad).as_deref(),
                Some("ERR_INVALID_NAME"),
                "{bad} must be a grammar violation"
            );
        }
        assert_eq!(
            code(&"a".repeat(64)).as_deref(),
            Some("ERR_INVALID_NAME"),
            "over the length limit"
        );
        assert_eq!(code("").as_deref(), Some("ERR_INVALID_NAME"));
    }

    #[test]
    fn resolve_destination_refuses_escape_and_links() {
        let base = std::env::temp_dir().join(format!("kelson-appname-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        let ok = resolve_destination(&base, "good-app").expect("direct child resolves");
        assert_eq!(ok, std::fs::canonicalize(&base).unwrap().join("good-app"));

        // A name that would climb out cannot even reach the resolver, but the
        // resolver enforces containment itself rather than trusting validation.
        let escaped = resolve_destination(&base, "..");
        assert!(escaped.is_err(), "`..` must not resolve to a sibling");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn inspect_destination_distinguishes_the_states() {
        let base = std::env::temp_dir().join(format!("kelson-dest-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        assert_eq!(
            inspect_destination(&base.join("x"), "x-app"),
            DestinationState::Absent
        );

        let empty = base.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(
            inspect_destination(&empty, "empty"),
            DestinationState::Empty
        );

        let occupied = base.join("occupied");
        std::fs::create_dir_all(&occupied).unwrap();
        std::fs::write(occupied.join("README"), "hi").unwrap();
        assert_eq!(
            inspect_destination(&occupied, "occupied"),
            DestinationState::Occupied
        );

        let mine = base.join("mine");
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::write(mine.join("Cargo.toml"), "[package]\nname = \"mine\"\n").unwrap();
        assert_eq!(
            inspect_destination(&mine, "mine"),
            DestinationState::SameApplication
        );

        let afile = base.join("afile");
        std::fs::write(&afile, "x").unwrap();
        assert_eq!(
            inspect_destination(&afile, "afile"),
            DestinationState::NotADirectory
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
