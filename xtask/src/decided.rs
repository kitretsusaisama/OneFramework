//! The recorded decisions about references that name a *layout word* rather
//! than a directory the move relocated.
//!
//! `move-couplings` classifies a reference to a directory a stage empties as
//! [`Kind::Group`](couplings::Kind::Group), and its doctrine is "it needs a
//! decision, not a rewrite". The same is true of a build reference that names a
//! landed member by a single bare word: the word may be vocabulary the tool
//! cannot rename — a cargo alias, a class label, a third-party feature, a
//! protocol field — rather than a place it opens.
//!
//! So the gate refuses such a reference until a row here answers it, and refuses
//! a *path-shaped* reference unconditionally: `applications/appointments` names a
//! member's old directory, and `xtask/src/fault.rs` names the old directory of a
//! member whose own name is one word. Either way only a rewrite can fix it. A
//! row's scope is one file and one word, so widening an
//! existing decision to a new site is a diff, and every row is checked against
//! the live scan by [`decisions_are_still_exercised`](tests::decisions_are_still_exercised)
//! — a word that stopped needing an answer has its row deleted rather than kept
//! as a hedge.
//!
//! This file is skipped by the scan (see [`DECIDED_FILE`]), the same way the
//! rename manifest and the rule table are: it names emptied directories on
//! purpose, and reading its own rows back as stale references would make the
//! record of a decision indistinguishable from the decision's absence. Because
//! the file is skipped, its words are written bare.

use std::path::Path;

/// One file's worth of decisions: the file, the bare words it may name, and why
/// naming them is correct.
pub struct Decision {
    /// The referencing file, relative to the tree the scan reports it in
    /// (`your-app/…` for the canary, as `move-couplings` prints it).
    pub file: &'static str,
    /// The words this file is allowed to name.
    pub words: &'static [&'static str],
    /// Why the word is vocabulary rather than a path the move relocated.
    pub reason: &'static str,
}

/// This file's own path. The scan skips it: see the module documentation.
pub const DECIDED_FILE: &str = "xtask/src/decided.rs";

/// Every decision the workspace has recorded, in the commit that needed it.
pub const DECIDED: &[Decision] = &[
    Decision {
        file: "automation/keel-analyzer/src/lib.rs",
        words: &[
            "crates",
            "xtask",
        ],
        reason: "`Class::as_str()` is the class vocabulary a `deps-policy.toml` \
                 declaration is written in (ADR 0024 §2) and \
                 `Class::from_member_path` is the pre-move folder derivation \
                 (ADR 0024 §3). Both are rule keys — the gate reads a landed \
                 member's class *through* them — and neither opens a directory.",
    },
    Decision {
        file: ".cargo/config.toml",
        words: &["xtask"],
        reason: "the alias's *name* is the verb a contributor types (`cargo \
                 xtask move-couplings`); the `[lib]`/`[[bin]]` pin in ADR 0022 \
                 §3 keeps the binary answering to `xtask` for exactly that \
                 reason, and the alias body already runs `keel-xtask`.",
    },
    Decision {
        file: "conformance/evidence/persistence.json",
        words: &["xtask"],
        reason: "captured evidence records the tool and version that produced \
                 it. Rewriting a run artifact to describe a later layout would \
                 falsify the evidence rather than update it.",
    },
];

/// Whether the reference spells a directory rather than a word.
///
/// Two shapes are paths, and neither can be answered by a decision: a member
/// path with a separator (`applications/appointments`), and a *reference* that
/// continues the token past the member's name (`xtask/src/fault.rs`). The second
/// matters because a member's own name may be one word while the reference is
/// still a place: `xtask` — the alias — is vocabulary, `xtask/src/fault.rs` — the
/// directory — is stale.
fn path_shaped(hit: &crate::couplings::Hit) -> bool {
    hit.member.contains('/') || hit.text.contains(&format!("{}/", hit.member))
}

/// Whether a recorded decision answers this reference.
///
/// The word's own file and word have to match a row, and the reference must not
/// be path-shaped: a bare word can be vocabulary, a path cannot.
pub fn covers(hit: &crate::couplings::Hit) -> bool {
    !path_shaped(hit)
        && DECIDED
            .iter()
            .any(|d| d.file == hit.file && d.words.contains(&hit.member.as_str()))
}

/// Every reference the table answers, so the report can show what a decision
/// is carrying instead of hiding it in the pass.
pub fn covered<'a>(
    hits: impl IntoIterator<Item = &'a crate::couplings::Hit>,
) -> Vec<&'a crate::couplings::Hit> {
    hits.into_iter().filter(|h| covers(h)).collect()
}

/// Whether this file is the decision table itself.
pub fn is_decision_table(rel: &str, _root: &Path) -> bool {
    rel == DECIDED_FILE
        || rel == "tooling/keel-xtask/src/decided.rs"
        || rel == "xtask/src/decided.rs"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::couplings::{self, Kind, Roots};
    use crate::repoint::read_moves;
    use std::collections::BTreeSet;

    /// A synthetic hit: the table ignores every field but the file, the member
    /// and the line, so the rest is filler.
    fn hit(file: &str, member: &str, text: &str) -> crate::couplings::Hit {
        crate::couplings::Hit {
            file: file.to_string(),
            line: 1,
            member: member.to_string(),
            target: "unused".to_string(),
            stage: "R6".to_string(),
            text: text.to_string(),
            kind: Kind::Build,
        }
    }

    /// A recorded decision must not be asked to cover a path-shaped reference:
    /// that is the difference between vocabulary and a stale directory.
    #[test]
    fn a_path_shaped_reference_is_never_covered() {
        assert!(
            !covers(&hit(
                "automation/keel-analyzer/src/lib.rs",
                "applications/appointments",
                "include_str!(\"applications/appointments/module.toml\")"
            )),
            "a decision covers words, not member paths"
        );
        assert!(
            !covers(&hit(
                ".cargo/config.toml",
                "xtask",
                "xtask/src/fault.rs was the lane table"
            )),
            "a one-word member still owns a directory: a reference into it is a path"
        );
        assert!(covers(&hit(
            "automation/keel-analyzer/src/lib.rs",
            "crates",
            "\"crates\" => Some(Class::Foundation),"
        )));
        assert!(covers(&hit(
            ".cargo/config.toml",
            "xtask",
            "xtask = \"run -p keel-xtask --\""
        )));
    }

    /// Two files cannot share one word's answer: the table is per site.
    #[test]
    fn a_decision_answers_only_its_own_file() {
        assert!(!covers(&hit(
            "some/other/file.json",
            "xtask",
            "xtask"
        )));
        assert!(covers(&hit(
            "conformance/evidence/persistence.json",
            "xtask",
            "xtask"
        )));
    }

    /// A row that nothing needs any more is a licence to be sloppy about the
    /// next reference at that site, so the live scan has to keep exercising
    /// every row. This fails when a reference is rewritten or a file moves.
    #[test]
    fn decisions_are_still_exercised() {
        let workspace = crate::root_dir();
        let moves = read_moves(workspace).expect("the rename plan reads");
        let report = couplings::scan(&Roots::from_workspace(workspace), &moves);
        let answered: BTreeSet<(&str, &str)> = report
            .hits
            .iter()
            .filter(|h| h.kind != Kind::Prose && h.kind != Kind::Manifest)
            .filter(|h| !path_shaped(h))
            .map(|h| (h.file.as_str(), h.member.as_str()))
            .collect();
        let mut unused: Vec<String> = Vec::new();
        for d in DECIDED {
            for word in d.words {
                if !answered.contains(&(d.file, word)) {
                    unused.push(format!("{} names {word}", d.file));
                }
            }
        }
        assert!(
            unused.is_empty(),
            "recorded decision(s) nothing needs — delete the row: {unused:?}"
        );
    }

    /// The table is exempt from its own scan; without the skip the file would
    /// report its rows as stale references and the gate could never be green.
    #[test]
    fn the_table_is_skipped_by_the_scan() {
        let workspace = crate::root_dir();
        let moves = read_moves(workspace).expect("the rename plan reads");
        let report = couplings::scan(&Roots::from_workspace(workspace), &moves);
        assert!(
            !report.hits.iter().any(|h| h.file == DECIDED_FILE),
            "the decision table names emptied directories on purpose and must \
             not be scanned for them"
        );
        assert!(is_decision_table(DECIDED_FILE, workspace));
    }
}
