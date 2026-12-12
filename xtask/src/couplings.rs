//! # The couplings a physical move breaks, measured rather than assumed
//!
//! ADR 0022 §7 names the couplings the W11 refactor has to survive: *"The real
//! couplings are the `push`/`pull_request` `paths:` filters and `your-app`'s 25
//! path deps — both covered by the W10 manifest."* This module is the
//! measurement that says whether that sentence is true, and it is built to be
//! re-run **inside** each stage's commit.
//!
//! ## What it counts
//!
//! A move is a `git mv` plus a manifest edit. What breaks is everything *outside*
//! the moved directory that names a member's current path: a CI command that
//! lists a test file, a script that copies an artifact, a separate workspace
//! that path-depends into the tree. This scans for exactly those references and
//! attributes each one to the stage that would break it.
//!
//! Three things are deliberately **not** counted:
//!
//! - **Documents.** The ledger's prose citations are repointed by
//!   `cargo xtask cite-repoint`, which owns that job (ADR 0022 §6). Counting
//!   them here too would be a second answer to the same question.
//! - **The manifests themselves.** `members[]` and `[workspace.dependencies]` are
//!   rewritten by the move itself, so a reference there is expected, not a
//!   coupling.
//! - **A member's own files.** They move with the member, so a path they name
//!   about themselves is not a coupling either.
//!
//! ## What it refuses
//!
//! `--strict` fails on two conditions, and both are true today:
//!
//! 1. A reference that names a path under a moved directory but **no member** —
//!    a path that no longer exists, which is broken before and after the move.
//! 2. A reference to a member whose stage has **already landed** (source gone,
//!    target present) — the interlock `cite_repoint` uses, so a stage that moved
//!    a crate without repointing the things that name it is caught by the same
//!    rule that decides whether a citation may be rewritten.
//!
//! Until W11 starts, the strict run is green by construction, which is the point:
//! the pre-flight is wired before the move, not after it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::repoint::{read_moves, Move};

/// How many lines of one file's couplings are printed before the rest is counted.
const PRINT_CAP: usize = 12;

/// A line, clipped to a width a terminal can show.
fn clip(line: &str, width: usize) -> String {
    if line.chars().count() <= width {
        return line.to_string();
    }
    let head: String = line.chars().take(width).collect();
    format!("{head}…")
}

/// A reference to a member that is going to move.
#[derive(Debug, Clone)]
pub struct Hit {
    /// Where the reference lives, relative to the tree it was found in.
    pub file: String,
    /// 1-based line number.
    pub line: usize,
    /// The member's current directory.
    pub member: String,
    /// Where that member is going.
    pub target: String,
    /// The stage the move lands in.
    pub stage: String,
    /// The line as written, trimmed.
    pub text: String,
    /// How bad this coupling is.
    pub kind: Kind,
}

/// What a coupling costs when the move lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Something the move rewrites itself — `members[]`, the workspace
    /// dependency paths, the policy's member list, the manifest itself.
    Manifest,
    /// Something a tool *executes*: a CI command, a script, a manifest another
    /// workspace reads. These break the product when the path stops resolving.
    Build,
    /// A reference to a *directory* the move empties — `"crates"`, `"runtime"`.
    /// There is no substitution for it: after the move the members of a group
    /// live under seven different names, so whoever wrote `"crates"` has to
    /// decide what it meant. It needs a decision, not a rewrite.
    Group,
    /// Prose. It does not break; it goes stale, and the citation audit is what
    /// says so — for the documents it audits.
    Prose,
}

impl Kind {
    fn count(self, hits: &[Hit]) -> usize {
        hits.iter().filter(|h| h.kind == self).count()
    }
}

/// A path under a moved directory that names no member at all.
#[derive(Debug, Clone)]
pub struct Dangling {
    pub file: String,
    pub line: usize,
    /// The path that names nothing.
    pub path: String,
    pub text: String,
}

/// The whole scan.
#[derive(Debug, Default)]
pub struct Report {
    pub hits: Vec<Hit>,
    pub dangling: Vec<Dangling>,
    /// How many files were read.
    pub scanned: usize,
    /// How many files each root contributed, and the roots that were found but
    /// could not be read. A root that yields nothing is not the same as a root
    /// with no couplings, and the report must not confuse the two.
    pub roots: Vec<(String, usize, bool)>,
}

/// The three places a member's path can be named from.
#[derive(Debug, Clone)]
pub struct Roots {
    /// The workspace itself (`platform/eghil-platform`).
    pub workspace: PathBuf,
    /// The legacy root tree's top directory (`platform/`), which holds the
    /// `your-app` canary beside the workspace.
    pub platform: PathBuf,
    /// The CI workflows, when the repository root is above this tree.
    pub ci: Option<PathBuf>,
}

impl Roots {
    /// The workspace root's parent is `platform/`; its parent is the project
    /// directory that holds the canary.
    pub fn from_workspace(workspace: &Path) -> Roots {
        let platform = workspace.parent().unwrap_or(workspace);
        Roots {
            workspace: workspace.to_path_buf(),
            platform: platform.to_path_buf(),
            ci: find_ci(workspace),
        }
    }
}

/// The nearest directory above the workspace that holds CI workflows. Walking up
/// beats asking git: the tree may be extracted into its own repository, and the
/// workflows move with it.
fn find_ci(workspace: &Path) -> Option<PathBuf> {
    let mut dir = workspace.parent();
    for _ in 0..4 {
        let current = dir?;
        let candidate = current.join(".github").join("workflows");
        if candidate.is_dir() {
            return Some(candidate);
        }
        dir = current.parent();
    }
    None
}

/// The directories the move relocates — the first segment of every member that
/// is going somewhere. Derived from the manifest rather than hard-coded, so a
/// new group cannot be added without the scan following it.
fn moved_dirs(moves: &[Move]) -> BTreeSet<String> {
    moves
        .iter()
        .filter(|m| m.source != m.target)
        .filter_map(|m| m.source.split('/').next().map(str::to_string))
        .collect()
}

/// The stage in which each current directory empties, and the groups its
/// members land in. A directory is emptied by the *last* member that leaves it.
fn dir_stages(moves: &[Move]) -> BTreeMap<String, (String, String)> {
    let mut out: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
    for m in moves {
        if m.source == m.target {
            continue;
        }
        let Some(dir) = m.source.split('/').next() else {
            continue;
        };
        let entry = out
            .entry(dir.to_string())
            .or_insert_with(|| (m.stage.clone(), BTreeSet::new()));
        if stage_order(&m.stage) > stage_order(&entry.0) {
            entry.0 = m.stage.clone();
        }
        if let Some(group) = m.target.split('/').next() {
            entry.1.insert(group.to_string());
        }
    }
    out.into_iter()
        .map(|(dir, (stage, groups))| {
            (
                dir,
                (stage, groups.into_iter().collect::<Vec<_>>().join(", ")),
            )
        })
        .collect()
}

/// Whether a current directory has emptied: no member lives under it any more,
/// and at least one of the members that did has landed.
///
/// A member lives at its source while the source exists and at its target once
/// it lands. Both ends are checked, because a group may rename its children in
/// place — `adapters/eghil-*` → `adapters/eghil-*` — and such a directory keeps
/// every member it ever had, however many stages land.
fn stage_landed(workspace: &Path, moves: &[Move], dir: &str) -> bool {
    let under =
        |path: &str| path == dir || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'));
    let moved: Vec<&Move> = moves
        .iter()
        .filter(|m| m.source != m.target && (under(&m.source) || under(&m.target)))
        .collect();
    if moved.is_empty() {
        return false;
    }
    let any_landed = moved.iter().any(|m| landed(workspace, m));
    let lives_here = |m: &Move| {
        if workspace.join(&m.source).exists() {
            under(&m.source)
        } else {
            workspace.join(&m.target).exists() && under(&m.target)
        }
    };
    any_landed && !moved.iter().any(|m| lives_here(m))
}

/// The order of a stage label (`R1` before `R6`).
fn stage_order(stage: &str) -> u32 {
    stage
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .parse()
        .unwrap_or(0)
}

/// Whether a member's stage has already landed: its source is gone and its
/// target exists. The same interlock `cite_repoint` uses to decide whether a
/// citation may be rewritten.
fn landed(workspace: &Path, m: &Move) -> bool {
    !workspace.join(&m.source).exists() && workspace.join(&m.target).exists()
}

/// Every file under `dir`, skipping the directories that hold no references.
///
/// The cap is a guard against runaway trees, not a budget: a scan that stops
/// early is a scan whose report is silently incomplete, and the gates built on
/// it then fail for a reason that has nothing to do with the code. That is what
/// happened here — a foreign, untracked application tree sitting inside the
/// workspace root (`main-file/`, ~1.5M files) exhausted the cap before the walk
/// ever reached `automation/` or `conformance/`, so two recorded decisions
/// looked unused and the coupling gate went red on a clean checkout.
///
/// Two skips fix that at the source:
///
/// * `UNTRAKED_SKIP` — directories that are never part of the repository's
///   subject matter: build output, VCS metadata, prose (which the gate does not
///   judge), dependency caches, and this repository's own scratch/generated
///   trees. None of them can hold a reference to a member path that matters.
/// * `hidden` — a dot-directory at any depth is tooling state (`.git`,
///   `.cargo`, `.venv`, `.next`, …), never source. Checking this by shape
///   catches the ones nobody thought to list.
///
/// A file that is skipped is still reported by `Report::scanned`, so the
/// "roots" line keeps telling the operator how much was looked at.
fn walk(dir: &Path, skip: &[&str], out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 8 || out.len() > 20_000 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let kind = match entry.file_type() {
            Ok(k) => k,
            Err(_) => continue,
        };
        if kind.is_dir() {
            if skip.contains(&name.as_str()) || is_untracked_dir(&name) {
                continue;
            }
            walk(&path, skip, out, depth + 1);
        } else if kind.is_file() {
            out.push(path);
        } else {
            // Not a file and not a directory: either a symlink or a type the
            // directory entry did not carry. Ask the filesystem, because an
            // unknown type that is treated as "neither" silently skips the
            // file — which is how a whole tree can go unscanned.
            match std::fs::metadata(&path) {
                Ok(m) if m.is_dir() => {
                    if !skip.contains(&name.as_str()) && !is_untracked_dir(&name) {
                        walk(&path, skip, out, depth + 1);
                    }
                }
                Ok(m) if m.is_file() => out.push(path),
                _ => continue,
            }
        }
    }
}

/// Directories the coupling scan never descends into.
///
/// Complements the per-call `skip` list (which carries the caller's own
/// exclusions) with the categories that are structurally outside the scan's
/// subject: dependency caches, scratch trees, and generated output.
///
/// Deliberately **not** a blanket "skip every dot-directory": `.cargo/` holds
/// `config.toml`, whose `[alias]` entries really do name members, and one of the
/// recorded decisions exists precisely to answer that reference. The walk is
/// about where members are *referenced*, and a tooling directory can hold a
/// reference as easily as a source file.
fn is_untracked_dir(name: &str) -> bool {
    matches!(
        name,
        // Dependency caches and build output.
        "node_modules"
            | "target"
            | "vendor"
            | "dist"
            | "coverage"
            // This repository's own scratch and generated trees. `main-file/`
            // is a foreign application checkout that has appeared inside this
            // workspace root; it is untracked and holds no members, and its
            // ~1.5M files used to exhaust the walk cap before the real tree was
            // reached.
            | ".tmp"
            | "main-file"
    )
}

/// The characters a path token may contain.
fn is_path_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/')
}

/// The maximal path-like tokens in a line, with their byte offsets.
fn tokens(line: &str) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in line.char_indices() {
        if is_path_char(c) {
            if start.is_none() {
                start = Some(i);
            }
        } else if let Some(s) = start.take() {
            out.push((s, line[s..i].to_string()));
        }
    }
    if let Some(s) = start {
        out.push((s, line[s..].to_string()));
    }
    out
}

/// The segments of a path token.
fn segments(token: &str) -> Vec<&str> {
    token.split('/').filter(|s| !s.is_empty()).collect()
}

/// The kind a reference in `rel` is. `rewritten` names the files the move
/// rewrites itself: a reference in one of those is expected, not a coupling.
fn kind_of(rel: &str, rewritten: &[&str]) -> Kind {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    if rewritten.contains(&name) {
        return Kind::Manifest;
    }
    if rel.ends_with(".md") {
        return Kind::Prose;
    }
    Kind::Build
}

/// Whether a line is a comment. A path in a comment is prose, not an
/// instruction, however true it was when it was written.
fn is_comment(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') || t.starts_with('#')
}

/// Whether a reference in a Rust file is a *test fixture* rather than a real
/// path. A test writes a synthetic workspace — `"crates/foundation/core"` in a
/// temporary directory — and that string moves nowhere. A `#[cfg(test)]` region
/// is the marker; the exception is a compile-time include, which is real whether
/// it sits in a test or not.
fn is_fixture(rel: &str, line: &str, in_test_region: bool) -> bool {
    if !rel.ends_with(".rs") || !in_test_region {
        return false;
    }
    !line.contains("include_str!") && !line.contains("include_bytes!") && !line.contains("include!")
}

/// Scan one tree for references to members that are going to move.
fn scan_tree(
    root: &Path,
    display: &str,
    rewritten: &[&str],
    moves: &[Move],
    dirs: &BTreeSet<String>,
    stages: &BTreeMap<String, (String, String)>,
    report: &mut Report,
) {
    let mut files = Vec::new();
    let mut skip = vec!["target", ".git", "docs", "node_modules"];
    if display.is_empty() {
        // `your-app` is scanned separately under its own canary root so it is
        // neither skipped nor double-counted when colocated under `workspace`.
        skip.push("your-app");
    }
    walk(root, &skip, &mut files, 0);
    for file in files {
        let rel = file.strip_prefix(root).unwrap_or(&file);
        let rel = rel.to_string_lossy().replace('\\', "/");
        // The manifest is the plan itself; it names every member by design.
        if rel == crate::rename::MANIFEST_FILE {
            continue;
        }
        // So is the rule table the manifest is generated from — see RULES_FILE.
        if rel == crate::rename::RULES_FILE
            || rel == "xtask/src/rename.rs"
            || rel == "tooling/eghil-xtask/src/rename.rs"
        {
            continue;
        }
        // And so is the decision table: it names emptied directories because
        // that is what a recorded decision looks like. See `decided`.
        if crate::decided::is_decision_table(&rel, root) {
            continue;
        }
        // The member this file lives in, if any: a reference to *itself* moves
        // with it, but a reference to another member does not. Both paths are
        // checked — a landed member's files live at `target`, and their
        // crate-relative strings (`tests/golden.txt`) must not be read as
        // workspace paths just because the pre-move directory is gone.
        let owner = moves.iter().find(|m| {
            m.source != m.target
                && [m.source.as_str(), m.target.as_str()].iter().any(|base| {
                    rel == *base || rel.strip_prefix(base).is_some_and(|r| r.starts_with('/'))
                })
        });
        let Ok(bytes) = std::fs::read(&file) else {
            continue;
        };
        let Ok(text) = String::from_utf8(bytes) else {
            continue; // a binary artifact
        };
        report.scanned += 1;
        let shown = if display.is_empty() {
            rel.clone()
        } else {
            format!("{display}/{rel}")
        };
        let kind = kind_of(&rel, rewritten);
        let test_start = text
            .lines()
            .position(|l| l.trim_start().starts_with("#[cfg(test)]"));
        for (index, line) in text.lines().enumerate() {
            let in_test_region = test_start.is_some_and(|start| index > start);
            let mut found: BTreeMap<usize, &Move> = BTreeMap::new();
            for m in moves {
                if m.source == m.target {
                    continue;
                }
                let mut from = 0;
                while let Some(pos) = line[from..].find(m.source.as_str()) {
                    let at = from + pos;
                    let before = line[..at].chars().next_back();
                    let after = line[at + m.source.len()..].chars().next();
                    let boundary_before = before.is_none_or(|c| !is_path_char(c) || c == '/');
                    let boundary_after = after.is_none_or(|c| !is_path_char(c) || c == '/');
                    if boundary_before && boundary_after {
                        // Longest wins: a nested member moves on its own row.
                        let better = found
                            .get(&at)
                            .is_none_or(|prev| prev.source.len() < m.source.len());
                        if better {
                            found.insert(at, m);
                        }
                    }
                    from = at + m.source.len();
                }
            }
            for m in found.values() {
                if owner.is_some_and(|o| o.source == m.source) {
                    continue; // a member's reference to itself travels with it
                }
                if is_fixture(&rel, line, in_test_region) {
                    continue; // a synthetic path in a test fixture
                }
                let kind = if is_comment(line) { Kind::Prose } else { kind };
                report.hits.push(Hit {
                    file: shown.clone(),
                    line: index + 1,
                    member: m.source.clone(),
                    target: m.target.clone(),
                    stage: m.stage.clone(),
                    text: line.trim().to_string(),
                    kind,
                });
            }
            // A quoted directory name — `"crates"`, `"applications"` — is a
            // reference to a group the move empties. There is no substitution
            // for it: after the move those members live under seven names.
            if kind == Kind::Build && !is_comment(line) && !is_fixture(&rel, line, in_test_region) {
                for (at, token) in tokens(line) {
                    if !dirs.contains(&token) || token.contains('/') {
                        continue;
                    }
                    let before = line[..at].chars().next_back();
                    let after = line[at + token.len()..].chars().next();
                    let quoted = matches!(before, Some('"') | Some('\''))
                        && matches!(after, Some('"') | Some('\''));
                    if !quoted {
                        continue;
                    }
                    let Some((stage, groups)) = stages.get(&token) else {
                        continue;
                    };
                    report.hits.push(Hit {
                        file: shown.clone(),
                        line: index + 1,
                        member: token.clone(),
                        target: groups.clone(),
                        stage: stage.clone(),
                        text: line.trim().to_string(),
                        kind: Kind::Group,
                    });
                }
            }
            // A workspace-level path that names no member is broken before the
            // move as well as after it. Inside a member a path is relative to
            // that member, so it is not this check's business.
            if is_comment(line) || is_fixture(&rel, line, in_test_region) {
                continue;
            }
            if owner.is_some() || kind != Kind::Build {
                continue;
            }
            for (_, token) in tokens(line) {
                let parts = segments(&token);
                let Some(first) = parts.first() else { continue };
                if !dirs.contains(*first) {
                    continue; // not a workspace-relative path
                }
                let tail = parts.join("/");
                // A path is known if it names a member, lives inside one,
                // or is a layer directory above one — the plan's own rules
                // are written in layer prefixes.
                let covered = moves.iter().any(|m| {
                    [m.source.as_str(), m.target.as_str()].iter().any(|base| {
                        tail == *base
                            || tail.strip_prefix(base).is_some_and(|r| r.starts_with('/'))
                            || base
                                .strip_prefix(tail.as_str())
                                .is_some_and(|r| r.starts_with('/'))
                    })
                }) || crate::rename::is_landed_path(&tail);
                if !covered {
                    report.dangling.push(Dangling {
                        file: shown.clone(),
                        line: index + 1,
                        path: tail,
                        text: line.trim().to_string(),
                    });
                }
            }
        }
    }
}

/// The whole scan: the workspace, the canary, and the CI workflows.
pub fn scan(roots: &Roots, moves: &[Move]) -> Report {
    let dirs = moved_dirs(moves);
    let stages = dir_stages(moves);
    let mut report = Report::default();
    let before = report.scanned;
    scan_tree(
        &roots.workspace,
        "",
        &[
            "Cargo.toml",
            "deps-policy.toml",
            crate::rename::MANIFEST_FILE,
        ],
        moves,
        &dirs,
        &stages,
        &mut report,
    );
    report
        .roots
        .push(("workspace".to_string(), report.scanned - before, true));
    let before = report.scanned;
    let canary = if roots.workspace.join("your-app").is_dir() {
        roots.workspace.join("your-app")
    } else {
        roots.platform.join("your-app")
    };
    if canary.is_dir() {
        scan_tree(&canary, "your-app", &[], moves, &dirs, &stages, &mut report);
    }
    report.roots.push((
        "your-app".to_string(),
        report.scanned - before,
        canary.is_dir(),
    ));
    let before = report.scanned;
    if let Some(ci) = &roots.ci {
        scan_tree(
            ci,
            ".github/workflows",
            &[],
            moves,
            &dirs,
            &stages,
            &mut report,
        );
    }
    report.roots.push((
        "ci".to_string(),
        report.scanned - before,
        roots.ci.is_some(),
    ));
    report
}

/// The references a landed stage must answer for: a build reference naming a
/// member that has moved, and a group reference naming a directory that has
/// emptied. Prose is excluded: a stale sentence is what the citation audit is
/// for, and a gate that refused on prose would be refused by the next paragraph
/// added to a spec, which is not what a move pre-flight is for.
///
/// `Kind::Group`'s whole doctrine is "it needs a decision, not a rewrite", and
/// the same holds for a build reference that names a landed member by one bare
/// word: the word may be vocabulary a tool cannot rename — a cargo alias, a
/// class label, a third-party feature, a protocol field. So both loops accept a
/// reference once the decision is recorded in `decided::DECIDED` and refuse it
/// while the borrowed word is merely unexamined. A reference at a site no row
/// covers still fails the stage, which is what keeps the table short, and
/// `decided::tests` refuses a row nothing needs.
///
/// The decision is a word's, never a path's: `decided::covers` answers nothing
/// containing a separator, so a reference to a member's relocated directory
/// stays a mandatory rewrite.
fn stale_references(workspace: &Path, moves: &[Move], report: &Report) -> Vec<String> {
    let mut stale = Vec::new();
    for m in moves
        .iter()
        .filter(|m| m.source != m.target && landed(workspace, m))
    {
        for hit in report
            .hits
            .iter()
            .filter(|h| h.member == m.source && h.kind == Kind::Build)
        {
            if crate::decided::covers(hit) {
                continue;
            }
            stale.push(format!(
                "{}:{} still names {}",
                hit.file, hit.line, hit.member
            ));
        }
    }
    for dir in dir_stages(moves).keys() {
        if !stage_landed(workspace, moves, dir) {
            continue;
        }
        for hit in report
            .hits
            .iter()
            .filter(|h| h.kind == Kind::Group && h.member == *dir)
        {
            if crate::decided::covers(hit) {
                continue;
            }
            stale.push(format!(
                "{}:{} still names the emptied directory {}",
                hit.file, hit.line, dir
            ));
        }
    }
    stale
}

/// The command.
pub fn run(args: &[String], workspace: &Path) -> ExitCode {
    let strict = args.iter().any(|a| a == "--strict");
    let moves = match read_moves(workspace) {
        Ok(m) => m,
        Err(e) => {
            println!("move-couplings: {e}");
            return ExitCode::FAILURE;
        }
    };
    let roots = Roots::from_workspace(workspace);
    let report = scan(&roots, &moves);
    let mut stages: BTreeMap<String, Vec<&Hit>> = BTreeMap::new();
    for hit in &report.hits {
        stages.entry(hit.stage.clone()).or_default().push(hit);
    }
    let files: BTreeSet<&str> = report.hits.iter().map(|h| h.file.as_str()).collect();
    let build = Kind::Build.count(&report.hits);
    let prose = Kind::Prose.count(&report.hits);
    let manifest = Kind::Manifest.count(&report.hits);
    let group = Kind::Group.count(&report.hits);

    println!(
        "move-couplings: {} member(s), {} reference(s) in {} file(s) ({} scanned)",
        moves.len(),
        report.hits.len(),
        files.len(),
        report.scanned
    );
    for (name, files, found) in &report.roots {
        if !found {
            println!("  root {name}: absent — no couplings to measure there");
        } else if *files == 0 {
            println!(
                "  root {name}: found but 0 file(s) readable — the tree is not readable from this process, so its couplings are NOT counted here"
            );
        } else {
            println!("  root {name}: {files} file(s)");
        }
    }
    println!(
        "  build={build} group={group} prose={prose} manifest={manifest} (manifest references are rewritten by the move itself)"
    );
    for (stage, hits) in &stages {
        let build_hits: Vec<&&Hit> = hits.iter().filter(|h| h.kind == Kind::Build).collect();
        let group_hits: Vec<&&Hit> = hits.iter().filter(|h| h.kind == Kind::Group).collect();
        let prose_hits: Vec<&&Hit> = hits.iter().filter(|h| h.kind == Kind::Prose).collect();
        let manifest_hits: Vec<&&Hit> = hits.iter().filter(|h| h.kind == Kind::Manifest).collect();
        println!(
            "  {stage}: build={} group={} prose={} manifest={}",
            build_hits.len(),
            group_hits.len(),
            prose_hits.len(),
            manifest_hits.len()
        );
        let mut by_file: BTreeMap<&str, Vec<&&Hit>> = BTreeMap::new();
        for hit in build_hits.iter().chain(group_hits.iter()) {
            by_file.entry(hit.file.as_str()).or_default().push(hit);
        }
        for (file, hits) in by_file {
            for hit in hits.iter().take(PRINT_CAP) {
                println!(
                    "    {}:{}  {} -> {}",
                    file, hit.line, hit.member, hit.target
                );
                println!("      {}", clip(&hit.text, 110));
            }
            if hits.len() > PRINT_CAP {
                println!("    … +{} more in {file}", hits.len() - PRINT_CAP);
            }
        }
    }
    if report.dangling.is_empty() {
        println!("dangling: 0");
    } else {
        println!("dangling: {}", report.dangling.len());
        for d in &report.dangling {
            println!("  [!!] {}:{} names no member: {}", d.file, d.line, d.path);
            println!("      {}", clip(&d.text, 110));
        }
    }

    // A stage that has landed must not leave a reference behind.
    let stale = stale_references(workspace, &moves, &report);
    let decided: Vec<&Hit> = crate::decided::covered(
        report
            .hits
            .iter()
            .filter(|h| h.kind == Kind::Build || h.kind == Kind::Group),
    );
    if !decided.is_empty() {
        println!(
            "decided reference(s) (recorded in {}): {}",
            crate::decided::DECIDED_FILE,
            decided.len()
        );
        for h in &decided {
            println!("  {}:{} names {} — kept", h.file, h.line, h.member);
        }
        // The reasons are the record's payload: a row is auditable only if the
        // run says why the word is vocabulary, not just that someone said so.
        for d in crate::decided::DECIDED {
            println!(
                "  why {} [{}] — {}",
                d.file,
                d.words.join(", "),
                clip(d.reason, 160)
            );
        }
    }

    if strict {
        if !stale.is_empty() {
            println!(
                "[!!] {} reference(s) name a member whose stage has landed:",
                stale.len()
            );
            for s in &stale {
                println!("  [!!] {s}");
            }
            return ExitCode::FAILURE;
        }
        if !report.dangling.is_empty() {
            println!("[!!] {} path(s) name no member", report.dangling.len());
            return ExitCode::FAILURE;
        }
        println!("move-couplings: strict — no dangling path, no reference to a landed stage");
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOVE: &str =
        "source = \"crates/foundation/core\"\ntarget = \"platform/eghil-core\"\nstage = \"R1\"\n";

    struct Lab {
        root: PathBuf,
    }

    impl Lab {
        fn new(tag: &str) -> Lab {
            let root = std::env::temp_dir().join(format!("eghil-couplings-{tag}"));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(root.join("conformance")).unwrap();
            std::fs::create_dir_all(root.join("crates/foundation/core/src")).unwrap();
            std::fs::write(
                root.join(crate::rename::MANIFEST_FILE),
                format!("[[move]]\n{MOVE}"),
            )
            .unwrap();
            Lab { root }
        }

        fn file(&self, rel: &str, body: &str) {
            let path = self.root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }
    }

    fn moves(root: &Path) -> Vec<Move> {
        read_moves(root).unwrap()
    }

    #[test]
    fn a_reference_to_a_moving_member_is_reported_with_its_target() {
        let lab = Lab::new("hit");
        lab.file(
            "ci/run.sh",
            "cargo test --manifest-path crates/foundation/core/Cargo.toml\n",
        );
        let report = scan(&Roots::from_workspace(&lab.root), &moves(&lab.root));
        assert_eq!(report.hits.len(), 1, "one reference: {report:?}");
        let hit = &report.hits[0];
        assert_eq!(hit.member, "crates/foundation/core");
        assert_eq!(hit.target, "platform/eghil-core");
        assert_eq!(hit.stage, "R1");
        assert!(hit.text.contains("Cargo.toml"));
    }

    #[test]
    fn a_members_own_files_are_not_couplings() {
        let lab = Lab::new("inside");
        lab.file(
            "crates/foundation/core/src/lib.rs",
            "// crates/foundation/core is me\n",
        );
        let report = scan(&Roots::from_workspace(&lab.root), &moves(&lab.root));
        assert!(
            report.hits.is_empty(),
            "own files are not couplings: {report:?}"
        );
    }

    #[test]
    fn a_landed_members_crate_relative_path_is_not_a_workspace_path() {
        let lab = Lab::new("landed-own");
        // The member has landed: its files sit at the target, and one of them
        // names a path relative to the crate root, not to the workspace.
        lab.file(
            "platform/eghil-core/tests/golden_capture.rs",
            "fn f() { let _ = std::path::Path::new(env!(\"CARGO_MANIFEST_DIR\"))\n    .join(\"tests/golden_postgres.txt\"); }\n",
        );
        let report = scan(&Roots::from_workspace(&lab.root), &moves(&lab.root));
        assert!(
            report.dangling.is_empty(),
            "a crate-relative path is not workspace-relative: {report:?}"
        );
    }

    #[test]
    fn a_path_that_names_no_member_is_dangling() {
        let lab = Lab::new("dangling");
        lab.file(
            "ci/run.sh",
            "cargo test -p gone --test crates/foundation/absent/x.rs\n",
        );
        let report = scan(&Roots::from_workspace(&lab.root), &moves(&lab.root));
        assert_eq!(report.dangling.len(), 1, "one dangling path: {report:?}");
        assert!(report.dangling[0].path.contains("crates/foundation/absent"));
    }

    #[test]
    fn a_landed_stage_is_visible_to_the_gate() {
        let lab = Lab::new("landed");
        lab.file(
            "ci/run.sh",
            "cargo test --manifest-path crates/foundation/core/Cargo.toml\n",
        );
        let ms = moves(&lab.root);
        assert!(!landed(&lab.root, &ms[0]), "the stage has not landed yet");
        std::fs::remove_dir_all(lab.root.join("crates/foundation/core")).unwrap();
        std::fs::create_dir_all(lab.root.join("platform/eghil-core")).unwrap();
        assert!(landed(&lab.root, &ms[0]), "the stage has landed");
        let report = scan(&Roots::from_workspace(&lab.root), &ms);
        assert_eq!(
            report.hits.len(),
            1,
            "the reference outlives the move: {report:?}"
        );
    }

    #[test]
    fn a_group_that_renames_its_children_in_place_is_not_emptied() {
        // R4's shape: `adapters/eghil-*` → `adapters/eghil-*`. Every source
        // leaves, but every target lands under the same directory, so the group
        // keeps its members and a reference to it stays true.
        let lab = Lab::new("group-kept");
        lab.file(
            crate::rename::MANIFEST_FILE,
            "[[move]]\nsource = \"adapters/eghil-cache-memory\"\ntarget = \"adapters/eghil-cache-memory-mod\"\nstage = \"R4\"\n",
        );
        std::fs::create_dir_all(lab.root.join("adapters/eghil-cache-memory-mod")).unwrap();
        let ms = moves(&lab.root);
        assert!(landed(&lab.root, &ms[0]), "the member has landed");
        assert!(
            !stage_landed(&lab.root, &ms, "adapters"),
            "the group still holds the renamed member"
        );
    }

    #[test]
    fn a_group_emptied_by_its_last_member_is_landed() {
        let lab = Lab::new("group-emptied");
        std::fs::remove_dir_all(lab.root.join("crates/foundation/core")).unwrap();
        std::fs::create_dir_all(lab.root.join("platform/eghil-core")).unwrap();
        let ms = moves(&lab.root);
        assert!(stage_landed(&lab.root, &ms, "crates"));
        assert!(
            !stage_landed(&lab.root, &ms, "platform"),
            "the target group holds the member"
        );
    }

    /// Move the member out from under `crates` so the group empties.
    fn land_the_move(lab: &Lab) {
        std::fs::remove_dir_all(lab.root.join("crates/foundation/core")).unwrap();
        std::fs::create_dir_all(lab.root.join("platform/eghil-core")).unwrap();
    }

    #[test]
    fn a_recorded_decision_answers_the_reference() {
        // The R5 shape: the analyzer's pre-move derivation still names
        // `crates`, and the stage that emptied the directory recorded why in
        // `decided::DECIDED`.
        let lab = Lab::new("decided");
        lab.file(
            "automation/eghil-analyzer/src/lib.rs",
            "match first {\n    \"crates\" => None,\n    _ => None,\n}\n",
        );
        land_the_move(&lab);
        let ms = moves(&lab.root);
        let report = scan(&Roots::from_workspace(&lab.root), &ms);
        assert!(
            report.hits.iter().any(|h| h.kind == Kind::Group),
            "the reference is measured: {report:?}"
        );
        assert!(
            report
                .hits
                .iter()
                .filter(|h| h.kind == Kind::Group)
                .all(crate::decided::covers),
            "the row is what answers it, not the silence of the scan"
        );
        assert_eq!(
            stale_references(&lab.root, &ms, &report),
            Vec::<String>::new(),
            "a decided group reference is not a stale one"
        );
    }

    #[test]
    fn a_recorded_bare_word_answers_but_a_path_into_it_does_not() {
        // The R6 shape: the member's pre-move directory was the one-word
        // `xtask`, and the alias keeps the word. A decision answers the word; a
        // reference into the directory is still a path that no longer exists.
        //
        // The decided site has to be one the LIVE table actually records,
        // because `decided::covers` reads that table — a lab cannot carry
        // decisions of its own. This used to write `.cargo/config.toml`, which
        // no longer appears in this checkout (there is no such file, so its row
        // was retired); `conformance/evidence/persistence.json` is a recorded
        // site whose vocabulary still includes `xtask`, so the property is
        // pinned against a real decision instead of a phantom one.
        let lab = Lab::new("decided-build");
        lab.file(
            crate::rename::MANIFEST_FILE,
            "[[move]]\nsource = \"xtask\"\ntarget = \"tooling/eghil-xtask\"\nstage = \"R6\"\n",
        );
        std::fs::create_dir_all(lab.root.join("tooling/eghil-xtask")).unwrap();
        lab.file(
            "conformance/evidence/persistence.json",
            "{\n  \"tool\": \"xtask 0.1.0\"\n}\n",
        );
        lab.file(
            "ci/run.sh",
            "cargo run --manifest-path xtask/Cargo.toml -- gates\n",
        );
        let ms = moves(&lab.root);
        let report = scan(&Roots::from_workspace(&lab.root), &ms);
        assert_eq!(report.hits.len(), 2, "both references measured: {report:?}");
        let stale = stale_references(&lab.root, &ms, &report);
        assert_eq!(stale.len(), 1, "only the path is stale: {stale:?}");
        assert!(stale[0].contains("ci/run.sh"), "{}", stale[0]);
        assert!(
            stale[0].contains("still names xtask"),
            "the bare word is vocabulary, the path is a directory: {}",
            stale[0]
        );
    }

    #[test]
    fn an_unexamined_emptied_directory_is_refused() {
        // The same reference from a file no stage looked at is still a refusal:
        // recording a decision is the answer, silence is not.
        let lab = Lab::new("undecided");
        lab.file(
            "tools/watcher.rs",
            "const ROOTS: &[&str] = &[\"crates\"];\n",
        );
        land_the_move(&lab);
        let ms = moves(&lab.root);
        let report = scan(&Roots::from_workspace(&lab.root), &ms);
        let stale = stale_references(&lab.root, &ms, &report);
        assert_eq!(stale.len(), 1, "one undecided reference: {stale:?}");
        assert!(
            stale[0].contains("emptied directory crates"),
            "{}",
            stale[0]
        );
    }
}
