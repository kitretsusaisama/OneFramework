//! ADR 0054 §2.2 gate: the release ships **exactly one** crate.
//!
//! The repository declared this in `claims.toml` (`one-crate-distribution`,
//! W8/D17) long before it was true. At commit `7962b4d` the claim said "the
//! release ships exactly one crate" while `cargo xtask publish` walked a
//! topological order over **66** publishable members; only the separate
//! `just fuse-publish-dry` recipe ever produced the single package.
//!
//! A claim that no executable decides is a sentence, not a claim. This module is
//! the executable: it reads `[workspace].members`, opens each member's manifest,
//! and refuses the tree when more than one member lacks `publish = false`.
//!
//! The invariant is deliberately about the *published set*, not about the
//! workspace shape. The 79-crate workspace is how `dep-rules`, `classes` and
//! `graph-coverage` enforce topology; those crates still build, test and ship
//! inside the fused package. They are private, not fewer.

use std::path::Path;
use std::process::ExitCode;

/// The one member the release publishes. Everything else is an implementation
/// unit that fusion folds into it (ADR 0054 §2.2).
pub const SOLE_PUBLISHED: &str = "framework/eghil";

/// The diagnostic code `claims.toml` binds the one-crate claim to. Read by the
/// claim registry and by operators reading a failure, not by Rust code.
#[allow(dead_code)]
pub const CODE: &str = "PUBLISH-SURFACE";

/// A member that is visible to a registry, and where it says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publishable {
    pub member: String,
    pub name: String,
}

fn members(root: &Path) -> Result<Vec<String>, String> {
    let path = root.join("Cargo.toml");
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let value: toml::Value = raw
        .parse()
        .map_err(|e| format!("Cargo.toml: {e}"))?;
    let list = value
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(|m| m.as_array())
        .ok_or_else(|| "Cargo.toml carries no [workspace].members".to_string())?;
    let mut out = Vec::new();
    for entry in list {
        let Some(rel) = entry.as_str() else { continue };
        out.push(rel.to_string());
    }
    Ok(out)
}

/// Every member whose manifest does not opt out of publishing.
pub fn publishable(root: &Path) -> Result<Vec<Publishable>, String> {
    let mut out = Vec::new();
    for member in members(root)? {
        let path = root.join(&member).join("Cargo.toml");
        if !path.is_file() {
            continue;
        }
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let value: toml::Value = raw
            .parse()
            .map_err(|e| format!("{member}/Cargo.toml: {e}"))?;
        let Some(package) = value.get("package") else {
            continue;
        };
        let name = package
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or(&member)
            .to_string();
        // `publish = false` hides a crate; an explicit registry list keeps it
        // visible (and is still a publish target); absent means crates.io.
        let publishable = match package.get("publish") {
            Some(toml::Value::Boolean(b)) => *b,
            Some(toml::Value::Array(_)) => true,
            _ => true,
        };
        if publishable {
            out.push(Publishable { member, name });
        }
    }
    out.sort_by(|a, b| a.member.cmp(&b.member));
    Ok(out)
}

/// The violations `cargo xtask publish` would need to be told about: anything at
/// all, unless the sole publishable member is the facade.
pub fn violations(root: &Path) -> Vec<String> {
    let list = match publishable(root) {
        Ok(list) => list,
        Err(e) => return vec![e],
    };
    let mut out = Vec::new();
    if list.is_empty() {
        out.push(format!(
            "no member is publishable — the release would ship nothing. Exactly \
             {SOLE_PUBLISHED} must publish (ADR 0054 §2.2)."
        ));
        return out;
    }
    if list.len() > 1 {
        out.push(format!(
            "{} members are publishable but the release ships exactly one crate \
             (ADR 0054 §2.2). Every other member must declare `publish = false`; \
             it still builds and ships inside the fused package. Publishable: {}",
            list.len(),
            list.iter()
                .map(|p| format!("{} ({})", p.name, p.member))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    for p in &list {
        if p.member != SOLE_PUBLISHED {
            out.push(format!(
                "{} ({}) is publishable but only {SOLE_PUBLISHED} may be — add \
                 `publish = false` to its [package] table",
                p.name, p.member
            ));
        }
    }
    out
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    if let Some(flag) = args.iter().next() {
        println!("publish-surface [!!] unknown flag {flag}");
        println!("usage: cargo xtask publish-surface");
        return ExitCode::FAILURE;
    }
    let list = match publishable(root) {
        Ok(list) => list,
        Err(e) => {
            println!("publish-surface [!!] {e}");
            return ExitCode::FAILURE;
        }
    };
    let problems = violations(root);
    for problem in &problems {
        println!("publish-surface [!!] {problem}");
    }
    if !problems.is_empty() {
        println!(
            "publish-surface: {} violation(s) over {} publishable member(s)",
            problems.len(),
            list.len()
        );
        return ExitCode::FAILURE;
    }
    println!(
        "publish-surface: clean — the release ships exactly one crate: {} ({})",
        list[0].name, list[0].member
    );
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_live_workspace_publishes_exactly_the_facade() {
        let root = crate::root_dir();
        let list = publishable(&root).expect("workspace members parse");
        assert_eq!(list.len(), 1, "published set: {list:?}");
        assert_eq!(list[0].member, SOLE_PUBLISHED);
        assert_eq!(list[0].name, "eghil");
    }

    #[test]
    fn a_second_publishable_member_is_refused() {
        let root = crate::root_dir();
        assert!(violations(&root).is_empty(), "{:?}", violations(&root));
    }
}
