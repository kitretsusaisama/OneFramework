//! ADR 0024: the topology class is declared per crate, not read off its folder.
//!
//! `cargo xtask classes` is the stamp and the check for the `class = "…"` field
//! every `[allow."<package>"]` entry in `deps-policy.toml` carries. It exists for
//! one reason: W11 moves 54 crates into `platform/`, `tooling/`, `automation/`,
//! `conformance/` and `framework/`, and none of those folders name a layer — so if
//! the class stayed path-derived, the layer matrix would either stop resolving the
//! tree (loud) or resolve it through one coarse `Platform` class in which every
//! edge is legal (silent, and fatal to the `ARCH-001` claim).
//!
//! Two modes:
//!
//! - **check** (default, runs inside `cargo xtask dep-rules`): every member declares
//!   a class, every declaration agrees with the folder while the folder still says
//!   something, and no entry outlives the crate it describes.
//! - **stamp** (`--write`): writes the declarations the live tree implies today, so
//!   the freeze is derived rather than typed — and so a later disagreement is a
//!   reviewed diff instead of a guess.
//!
//! The rewrite is line-based and inserts each `class` under the entry's own `member`
//! line. The file's reviewed comments and entry order survive; nothing here touches
//! the `externals` / `platform` allow-lists.

use std::path::Path;
use std::process::ExitCode;

use eghil_analyzer::{Class, MemberClass, POLICY_FILE};

/// The class a member's declaration or folder provides (`--write` needs one of the
/// two; it never invents a third).
fn stampable(entry: &MemberClass) -> Option<Class> {
    entry.declared.or(entry.derived)
}

/// The `[allow."<name>"]` header of a line, if it is one. The quoted and the bare
/// form both parse, so an entry is never skipped over a quoting difference.
fn entry_header(line: &str) -> Option<String> {
    let rest = line.trim().strip_prefix("[allow.")?;
    let rest = rest.strip_suffix(']')?;
    Some(rest.trim().trim_matches('"').to_string())
}

/// Where the `class` line goes: after `member = "…"` when the entry has one (every
/// entry does), else as the first key of the block.
fn insert_after_member(lines: &[String], index: usize) -> usize {
    let mut cursor = index + 1;
    while cursor < lines.len() {
        let line = lines[cursor].trim();
        if line.is_empty() || line.starts_with('[') || !line.contains('=') {
            break;
        }
        if line.starts_with("member =") || line.starts_with("member=") {
            return cursor + 1;
        }
        cursor += 1;
    }
    index + 1
}

/// Rewrite `deps-policy.toml` with a `class` line per entry. Returns the new text
/// and the entries it stamped; refuses rather than writing a partial file.
pub fn stamp(root: &Path, inventory: &[MemberClass]) -> Result<(String, usize), String> {
    let raw = std::fs::read_to_string(root.join(POLICY_FILE))
        .map_err(|e| format!("cannot read {POLICY_FILE}: {e}"))?;
    let mut lines: Vec<String> = raw.lines().map(str::to_string).collect();
    let mut stamped = 0usize;
    let mut cursor = 0usize;

    // Walk the file's own order so comments and spacing are untouched, and match
    // each block up with the workspace member that owns it.
    while cursor < lines.len() {
        let Some(name) = entry_header(&lines[cursor]) else {
            cursor += 1;
            continue;
        };
        let Some(entry) = inventory.iter().find(|e| e.package == name) else {
            return Err(format!(
                "[allow.{name}] has no workspace member — drop the entry or restore the crate"
            ));
        };
        let Some(class) = stampable(entry) else {
            return Err(format!(
                "{name} ({}) declares no class and its folder names no layer — decide it, do not \
                 default it",
                entry.member
            ));
        };
        let mut end = cursor + 1;
        while end < lines.len() && entry_header(&lines[end]).is_none() {
            if lines[end].trim().starts_with("class =") {
                lines[end] = format!("class = \"{}\"", class.as_str());
                stamped += 1;
            }
            end += 1;
        }
        if !lines[cursor + 1..end]
            .iter()
            .any(|l| l.trim().starts_with("class ="))
        {
            let at = insert_after_member(&lines, cursor);
            lines.insert(at, format!("class = \"{}\"", class.as_str()));
            stamped += 1;
        }
        cursor = end;
    }
    let missing: Vec<&str> = inventory
        .iter()
        .filter(|e| !raw.contains(&format!("allow.\"{}\"", e.package)))
        .map(|e| e.package.as_str())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "{} member(s) have no [allow] entry to stamp: {}",
            missing.len(),
            missing.join(", ")
        ));
    }
    let mut out = lines.join("\n");
    if raw.ends_with('\n') && !out.ends_with('\n') {
        out.push('\n');
    }
    Ok((out, stamped))
}

/// The check `dep-rules` runs: declarations present, agreeing with the tree, and no
/// entry describing a crate that is gone.
pub fn check(root: &Path) -> Vec<String> {
    let inventory = match eghil_analyzer::class_inventory(root) {
        Ok(inventory) => inventory,
        Err(e) => return vec![format!("{POLICY_FILE}: {e}")],
    };
    let mut violations = Vec::new();
    for entry in &inventory {
        match (entry.declared, entry.derived) {
            (None, None) => violations.push(format!(
                "{}: no topology class — declare `class` for [allow.{}] in {POLICY_FILE}, and add \
                 a rule if the folder is new (ADR 0024 §3)",
                entry.member, entry.package
            )),
            (None, Some(derived)) => violations.push(format!(
                "{member}: class {name} is inferred from the folder only — declare \
                 `class = \"{name}\"` for [allow.{}] so it survives the W11 move (ADR 0024 §4)",
                entry.package,
                member = entry.member,
                name = derived.as_str(),
            )),
            (Some(declared), Some(derived)) if declared != derived => violations.push(format!(
                "{}: declares class {} but its package {} sits in a folder that derives class {} \
                 (ADR 0024 §3)",
                entry.member,
                declared.as_str(),
                entry.package,
                derived.as_str()
            )),
            _ => {}
        }
    }
    // A stale entry is worse than a missing one: the crate it names is gone, so the
    // allow-list it reviews is protecting nothing, and `dep-rules` stays quiet.
    let policy = match eghil_analyzer::load_dependency_policy(root) {
        Ok(Some(policy)) => policy,
        Ok(None) => {
            violations.push(format!(
                "{POLICY_FILE} is missing — the workspace has no declarations"
            ));
            return violations;
        }
        Err(e) => {
            violations.push(format!("{POLICY_FILE}: {e}"));
            return violations;
        }
    };
    for name in policy.allow.keys() {
        if !inventory.iter().any(|e| e.package == *name) {
            violations.push(format!(
                "[allow.{name}] describes no workspace member — remove it or re-add the crate"
            ));
        }
    }
    violations
}

/// `member -> package -> class`, the same view for `--json` and the summary line.
fn report(inventory: &[MemberClass]) -> Vec<(&'static str, usize)> {
    let mut counts: Vec<(&'static str, usize)> = Vec::new();
    for entry in inventory {
        if let Some(class) = entry.declared {
            if let Some(slot) = counts.iter_mut().find(|(name, _)| *name == class.as_str()) {
                slot.1 += 1;
            } else {
                counts.push((class.as_str(), 1));
            }
        }
    }
    counts.sort_by_key(|(name, _)| *name);
    counts
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let write = args.iter().any(|a| a == "--write");
    let as_json = args.iter().any(|a| a == "--json");
    for flag in args {
        if flag.starts_with('-') && flag != "--write" && flag != "--json" {
            println!("classes [!!] unknown flag {flag}");
            println!("usage: cargo xtask classes [--write|--json]");
            return ExitCode::FAILURE;
        }
    }

    let inventory = match eghil_analyzer::class_inventory(root) {
        Ok(inventory) => inventory,
        Err(e) => {
            println!("classes [!!] {POLICY_FILE}: {e}");
            return ExitCode::FAILURE;
        }
    };

    if write {
        match stamp(root, &inventory) {
            Err(e) => {
                println!("classes [!!] {e}");
                return ExitCode::FAILURE;
            }
            Ok((text, stamped)) => {
                if let Err(e) = std::fs::write(root.join(POLICY_FILE), text) {
                    println!("classes [!!] cannot write {POLICY_FILE}: {e}");
                    return ExitCode::FAILURE;
                }
                println!("classes: stamped {stamped} declaration(s) into {POLICY_FILE}");
                let violations = check(root);
                for violation in &violations {
                    println!("classes [!!] {violation}");
                }
                return if violations.is_empty() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                };
            }
        }
    }

    let violations = check(root);
    for violation in &violations {
        println!("classes [!!] {violation}");
    }
    let counts = report(&inventory);
    if as_json {
        let value = serde_json::json!({
            "members": inventory.len(),
            "declared": inventory.iter().filter(|e| e.declared.is_some()).count(),
            "classes": counts.iter().map(|(c, n)| serde_json::json!({"class": c, "members": n})).collect::<Vec<_>>(),
            "members_detail": inventory.iter().map(|e| serde_json::json!({
                "member": e.member, "package": e.package,
                "declared": e.declared.map(|c| c.as_str()),
                "derived": e.derived.map(|c| c.as_str()),
            })).collect::<Vec<_>>(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value)
                .unwrap_or_else(|e| format!("{{\"error\": {e:?}}}"))
        );
    } else {
        println!(
            "classes: {}/{} member(s) declare a class; {} class(es) in use ({})",
            inventory.iter().filter(|e| e.declared.is_some()).count(),
            inventory.len(),
            counts.len(),
            counts
                .iter()
                .map(|(c, n)| format!("{c}:{n}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
    if violations.is_empty() {
        ExitCode::SUCCESS
    } else {
        println!("classes: {} violation(s)", violations.len());
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("keel-classes-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn member(dir: &Path, path: &str, package: &str) {
        let at = dir.join(path);
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(
            at.join("Cargo.toml"),
            format!("[package]\nname = \"{package}\"\n"),
        )
        .unwrap();
    }

    fn policy(dir: &Path, body: &str) {
        std::fs::write(
            dir.join(POLICY_FILE),
            format!("[policy]\nexternal_cap = 26\n\n{body}"),
        )
        .unwrap();
    }

    #[test]
    fn an_inferred_only_class_is_a_finding_not_a_pass() {
        // The whole point of ADR 0024: the folder is about to stop saying anything,
        // so "it works today" is not coverage.
        let dir = fixture("inferred");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/foundation/core\"]\n",
        )
        .unwrap();
        member(&dir, "crates/foundation/core", "kelson-core");
        policy(
            &dir,
            "[allow.\"kelson-core\"]\nmember = \"crates/foundation/core\"\nexternals = []\nplatform = []\n",
        );
        let violations = check(&dir);
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert!(violations[0].contains("declare `class"), "{violations:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_declaration_that_contradicts_the_folder_is_refused() {
        let dir = fixture("drift");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/foundation/core\"]\n",
        )
        .unwrap();
        member(&dir, "crates/foundation/core", "kelson-core");
        policy(
            &dir,
            "[allow.\"kelson-core\"]\nmember = \"crates/foundation/core\"\nclass = \"security\"\nexternals = []\nplatform = []\n",
        );
        let violations = check(&dir);
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert!(
            violations[0].contains("declares class security"),
            "{violations:?}"
        );
        assert!(
            violations[0].contains("derives class foundation"),
            "{violations:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_group_member_is_judged_on_its_declaration_alone() {
        // Post-W11 shape: the folder names no layer. A declared class is enough,
        // and a missing one is the loudest kind of failure.
        let dir = fixture("group");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"platform/eghil-core\", \"tooling/eghil-xtask\"]\n",
        )
        .unwrap();
        member(&dir, "platform/eghil-core", "keel-core");
        member(&dir, "tooling/eghil-xtask", "keel-xtask");
        policy(
            &dir,
            "[allow.\"keel-core\"]\nmember = \"platform/eghil-core\"\nclass = \"foundation\"\n\
             [allow.\"keel-xtask\"]\nmember = \"tooling/eghil-xtask\"\n",
        );
        let violations = check(&dir);
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert!(
            violations[0].contains("no topology class"),
            "{violations:?}"
        );
        assert!(violations[0].contains("keel-xtask"), "{violations:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stale_entry_is_refused() {
        let dir = fixture("stale");
        std::fs::write(dir.join("Cargo.toml"), "[workspace]\nmembers = []\n").unwrap();
        policy(
            &dir,
            "[allow.\"kelson-gone\"]\nmember = \"crates/foundation/gone\"\nclass = \"foundation\"\n",
        );
        let violations = check(&dir);
        assert_eq!(violations.len(), 1, "{violations:?}");
        assert!(
            violations[0].contains("describes no workspace member"),
            "{violations:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_stamp_lands_under_member_and_keeps_the_comments() {
        let dir = fixture("stamp");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/foundation/core\"]\n",
        )
        .unwrap();
        member(&dir, "crates/foundation/core", "kelson-core");
        policy(
            &dir,
            "# reviewed freeze\n[allow.\"kelson-core\"]\nmember = \"crates/foundation/core\"\n\
             externals = [\"serde\"]\nplatform = []\n",
        );
        let inventory = eghil_analyzer::class_inventory(&dir).unwrap();
        let (text, stamped) = stamp(&dir, &inventory).unwrap();
        assert_eq!(stamped, 1);
        assert!(text.contains("# reviewed freeze\n"), "{text}");
        assert!(
            text.contains("member = \"crates/foundation/core\"\nclass = \"foundation\""),
            "{text}"
        );
        assert!(text.contains("externals = [\"serde\"]"), "{text}");
        std::fs::write(dir.join(POLICY_FILE), &text).unwrap();
        assert!(check(&dir).is_empty(), "{:?}", check(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_stamp_is_idempotent() {
        let dir = fixture("idempotent");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/foundation/core\"]\n",
        )
        .unwrap();
        member(&dir, "crates/foundation/core", "kelson-core");
        policy(
            &dir,
            "[allow.\"kelson-core\"]\nmember = \"crates/foundation/core\"\nexternals = []\nplatform = []\n",
        );
        let inventory = eghil_analyzer::class_inventory(&dir).unwrap();
        let (once, _) = stamp(&dir, &inventory).unwrap();
        std::fs::write(dir.join(POLICY_FILE), &once).unwrap();
        let inventory = eghil_analyzer::class_inventory(&dir).unwrap();
        let (twice, stamped) = stamp(&dir, &inventory).unwrap();
        assert_eq!(once, twice, "the stamp must not churn");
        assert_eq!(
            stamped, 1,
            "the existing line is rewritten in place, not duplicated"
        );
        assert_eq!(twice.matches("class = ").count(), 1, "{twice}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_stamp_refuses_to_write_a_partial_file() {
        let dir = fixture("partial");
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/foundation/core\", \"somewhere/new\"]\n",
        )
        .unwrap();
        member(&dir, "crates/foundation/core", "kelson-core");
        member(&dir, "somewhere/new", "kelson-new");
        policy(
            &dir,
            "[allow.\"kelson-core\"]\nmember = \"crates/foundation/core\"\n",
        );
        let inventory = eghil_analyzer::class_inventory(&dir).unwrap();
        let error = stamp(&dir, &inventory).unwrap_err();
        assert!(error.contains("no [allow] entry"), "{error}");
        assert!(
            !std::fs::read_to_string(dir.join(POLICY_FILE))
                .unwrap()
                .contains("class ="),
            "the file must be untouched"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_live_member_is_declared_and_agrees_with_its_folder() {
        // The freeze itself, against the real workspace: no gaps. ADR 0052 §1 put
        // every package on disk back into the graph, so the inventory is the whole
        // tree - 76 members where the collapsed workspace declared ten. The count
        // is a tripwire, not a claim: it moves when someone joins or leaves the
        // graph, and the review is whether that is the change they meant to make.
        let root = crate::root_dir();
        let violations = check(root);
        assert_eq!(violations, Vec::<String>::new(), "{violations:?}");
        let inventory = eghil_analyzer::class_inventory(root).unwrap();
        // Derive the expected size from the workspace manifest instead of
        // freezing it: the claim under test is "every declared member is
        // classified", and a literal turns an intended membership change into a
        // spurious failure that gets "fixed" by bumping the number.
        let declared = eghil_analyzer::parse_members(
            &std::fs::read_to_string(root.join("Cargo.toml")).expect("workspace manifest"),
        )
        .expect("workspace members parse");
        assert_eq!(
            inventory.len(),
            declared.len(),
            "every workspace member must appear in the class inventory"
        );
        assert!(
            inventory.iter().all(|e| e.declared.is_some()),
            "every member must carry a declaration"
        );
    }

    #[test]
    fn the_stamp_survives_the_move_it_is_meant_to_survive() {
        // Simulate the W11 shape: same package, folder that names no layer. The
        // declaration must keep the class; the folder must not override it.
        let mut entry = MemberClass {
            member: "platform/eghil-core".into(),
            package: "keel-core".into(),
            declared: Some(Class::Foundation),
            derived: None,
        };
        assert_eq!(entry.resolved(), Some(Class::Foundation));
        entry.declared = None;
        assert_eq!(
            entry.resolved(),
            None,
            "no declaration, no folder: no coverage"
        );
    }
}
