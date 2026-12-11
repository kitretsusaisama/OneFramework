//! `cargo xtask cite-repoint` — the citation half of the W11 moves (ADR 0022 §6).
//!
//! ADR 0022 §6 is short and it forbids the easy version of this tool:
//! *"Citations are repointed, never exempted."* No staleness window, no list of
//! documents allowed to be wrong while the tree is rearranged. So the job is to
//! make the rewrite mechanical without ever making it *guessed*, which comes
//! out as three rules:
//!
//! 1. **Never decide a tree the document did not.** A citation may pin its tree
//!    in its own path (`eghil-platform/…`), in the prose before it (the same
//!    90-character rule `cite_audit` uses), or not at all. A bare
//!    `crates/foundation/core/src/lib.rs:197` is *also* a path in the root tree,
//!    and the root tree is not in this manifest — ADR 0022 §1 fences it as a
//!    legacy reference tree. Rewriting one on a coin flip would retarget real
//!    evidence at the stale copy, so an undecided citation is reported
//!    **AMBIGUOUS** and `--apply` fails until someone qualifies it.
//! 2. **Rewrite only after the stage has landed.** Before its move the target
//!    directory does not exist, so every repointed citation would dangle and
//!    `cite-audit` — the gate that exists to catch that — would go red inside
//!    the commit that is supposed to be atomic. `--apply` therefore requires the
//!    source to be *gone* and the target to *exist*, which makes this a post-move
//!    step of each R1…R6 stage commit rather than a pre-move wish.
//! 3. **A lost line anchor is a FAIL row.** `git mv` does not edit files, so
//!    anchors normally survive a move untouched. When one does not, this hunts it
//!    within `±FUZZ` lines by asking whether the candidate span still carries the
//!    words the clause puts in backticks, and reports what it cannot find rather
//!    than shipping a citation to the wrong lines.
//!
//! Dry-run is the default and prints the blast radius by stage, which is the
//! number W11 needs *before* it stages a move: a few hundred PENDING rows is a
//! plan, a hundred AMBIGUOUS ones is a documentation job that has to happen
//! first, and the two are counted separately here for exactly that reason.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::cite_audit::{self, Cite, Tree};

/// How far a line anchor may be hunted after its path moved (ADR 0022 §6:
/// "drifted lines get a bounded `±N` fuzz window").
const FUZZ: usize = 8;

/// Findings printed per document before the report says `+N more`. The blast
/// radius is in the summary line and in `--json`; the list is for reading.
const PRINT_CAP: usize = 12;

/// One planned move, read from the reviewed manifest rather than derived from
/// the live tree. W11 runs this tool *while* the workspace is half-moved, and
/// re-deriving the plan from a half-moved workspace would describe a different
/// plan than the one that was reviewed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub source: String,
    pub target: String,
    pub stage: String,
}

/// The three bases a citation can be joined against: the repository, the root
/// (`platform/`) tree, and the canonical workspace (`platform/eghil-platform/`).
#[derive(Debug, Clone)]
pub struct Trees {
    pub repo: PathBuf,
    pub platform: PathBuf,
    pub workspace: PathBuf,
}

impl Trees {
    /// Walk up from `platform/eghil-platform` — the same ladder `cite-audit`
    /// walks — so the two tools cannot mean different trees.
    fn from_workspace(workspace: &Path) -> Option<Trees> {
        if workspace.join("Cargo.toml").exists() && workspace.join("platform").is_dir() {
            return Some(Trees {
                repo: workspace.to_path_buf(),
                platform: workspace.join("platform"),
                workspace: workspace.to_path_buf(),
            });
        }
        let platform = workspace.parent()?;
        Some(Trees {
            repo: platform.parent()?.to_path_buf(),
            platform: platform.to_path_buf(),
            workspace: workspace.to_path_buf(),
        })
    }
}

/// How a document wrote a path, which decides whether a rewrite may keep it
/// bare.
#[derive(Debug, PartialEq, Eq)]
enum Written {
    /// Already pinned to the canonical tree by its own path.
    Canonical { prefix: &'static str, rel: String },
    /// `platform/<rel>` — the root tree, which this manifest does not move.
    Root { rel: String },
    /// Unpinned: the prose decides, or nothing does.
    Bare { rel: String },
}

impl Written {
    /// The path as it would be joined against the canonical workspace.
    fn rel(&self) -> &str {
        match self {
            Written::Canonical { rel, .. } | Written::Bare { rel } | Written::Root { rel } => rel,
        }
    }
}

fn split(file: &str) -> Written {
    let norm = file.replace('\\', "/");
    // Longest first: `platform/eghil-platform/` is also a `platform/` prefix, and
    // reading it as the root tree would repoint canonical evidence into the
    // legacy copy of itself.
    if let Some(rel) = norm.strip_prefix("platform/eghil-platform/") {
        return Written::Canonical {
            prefix: "platform/eghil-platform/",
            rel: rel.to_string(),
        };
    }
    if let Some(rel) = norm.strip_prefix("eghil-platform/") {
        return Written::Canonical {
            prefix: "eghil-platform/",
            rel: rel.to_string(),
        };
    }
    if let Some(rel) = norm.strip_prefix("platform/") {
        return Written::Root {
            rel: rel.to_string(),
        };
    }
    Written::Bare { rel: norm }
}

/// The rewrite this tool would perform, and how far it had to move the anchor to
/// keep the sentence true.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewrite {
    /// The cited path as it should be written, tree prefix included when the
    /// citation needs one.
    pub path: String,
    /// The same path relative to the canonical workspace, which is where the
    /// anchor is verified. A report shows `path`; a file lookup needs this.
    pub rel: String,
    pub stage: String,
    pub start: usize,
    pub end: usize,
    /// The anchor was hunted: the clause's own words only reappeared `±N` lines
    /// away, so the numbers change as well as the path.
    pub shifted: bool,
}

/// What `cite-repoint` decided about one citation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// The stage has landed and the anchor verifies. Rewrite this.
    Apply(Rewrite),
    /// Matched a move that has not landed yet — dry-run material, and the
    /// measure of work W11 takes on.
    Pending(Rewrite),
    /// The citation names the root tree. Not this manifest's business (ADR 0022
    /// §1), reported so the count is visible rather than silent.
    RootTree,
    /// Bare, prose names no tree, and the root tree carries the same path: which
    /// copy the sentence means is not decidable from the document.
    Ambiguous(Rewrite),
    /// The stage landed and no anchor within `±FUZZ` carries what the clause
    /// claims — or the move left neither endpoint on disk. A FAIL row, never a
    /// warning (ADR 0022 §6).
    Dead(String),
}

impl Verdict {
    fn kind(&self) -> &'static str {
        match self {
            Verdict::Apply(_) => "APPLY",
            Verdict::Pending(_) => "PENDING",
            Verdict::RootTree => "ROOT-TREE",
            Verdict::Ambiguous(_) => "AMBIGUOUS",
            Verdict::Dead(_) => "DEAD",
        }
    }

    fn rewrite(&self) -> Option<&Rewrite> {
        match self {
            Verdict::Apply(r) | Verdict::Pending(r) | Verdict::Ambiguous(r) => Some(r),
            Verdict::RootTree | Verdict::Dead(_) => None,
        }
    }
}

/// One citation this tool has an opinion about.
#[derive(Debug, Clone)]
pub struct Hit {
    pub doc: String,
    pub line: usize,
    /// The path exactly as the document wrote it.
    pub old: String,
    pub start: usize,
    pub end: usize,
    /// Byte offset of the path in the document, and its length: the span a
    /// rewrite replaces.
    pub pos: usize,
    pub path_len: usize,
    pub verdict: Verdict,
}

impl Hit {
    fn render(&self) -> String {
        let detail = match &self.verdict {
            Verdict::RootTree => self.old.clone(),
            Verdict::Dead(why) => format!("{}:{}-{} — {why}", self.old, self.start, self.end),
            Verdict::Apply(r) | Verdict::Pending(r) | Verdict::Ambiguous(r) => {
                format!(
                    "{}:{}-{} -> {}:{}-{}  [stage {}]",
                    self.old, self.start, self.end, r.path, r.start, r.end, r.stage
                )
            }
        };
        format!(
            "  {:<10} {}:{}  {detail}",
            self.verdict.kind(),
            self.doc,
            self.line
        )
    }
}

/// The reviewed plan, as the manifest records it.
pub fn read_moves(root: &Path) -> Result<Vec<Move>, String> {
    let path = root.join(crate::rename::MANIFEST_FILE);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let value: toml::Value = text
        .parse()
        .map_err(|e| format!("{}: manifest parse: {e}", path.display()))?;
    let rows = value
        .get("move")
        .and_then(|m| m.as_array())
        .filter(|rows| !rows.is_empty())
        .ok_or_else(|| format!("{}: no [[move]] rows to repoint against", path.display()))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let field = |name: &str| {
            row.get(name)
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let (Some(source), Some(target)) = (field("source"), field("target")) else {
            return Err(format!(
                "{}: a [[move]] row is missing `source` or `target`",
                path.display()
            ));
        };
        out.push(Move {
            source,
            target,
            stage: field("stage").unwrap_or_else(|| "?".to_string()),
        });
    }
    Ok(out)
}

/// The longest `source` that `rel` lives under — the member directory itself, or
/// anything inside it. Longest, because a nested member moves on its own row.
fn matched<'a>(moves: &'a [Move], rel: &str) -> Option<&'a Move> {
    moves
        .iter()
        .filter(|m| {
            rel == m.source
                || rel
                    .strip_prefix(m.source.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|m| m.source.len())
}

/// The line a byte offset falls on, 1-based, for reporting.
fn line_of(text: &str, pos: usize) -> usize {
    text.get(..pos)
        .map(|before| before.matches('\n').count() + 1)
        .unwrap_or(1)
}

/// The length of the `:START(-END)` tail as the document wrote it, counted from
/// the byte after the path. Only needed when the numbers themselves change.
fn tail_len(text: &str, after: usize) -> usize {
    let bytes = text.as_bytes();
    if bytes.get(after) != Some(&b':') {
        return 0;
    }
    let mut i = after + 1;
    while bytes.get(i).map(|b| b.is_ascii_digit()).unwrap_or(false) {
        i += 1;
    }
    if bytes.get(i) == Some(&b'-') {
        let mut j = i + 1;
        while bytes.get(j).map(|b| b.is_ascii_digit()).unwrap_or(false) {
            j += 1;
        }
        if j > i + 1 {
            return j - after;
        }
    }
    i - after
}

/// Whether a rewritten path has to carry its tree prefix. `platform/…` and
/// `eghil-platform/…` are read as *tree names* before they are read as
/// directories, so a target like `platform/eghil-core` written bare would silently
/// become a root-tree citation — the one failure mode this tool exists to avoid.
fn must_pin(rel: &str) -> bool {
    rel.starts_with("platform/") || rel.starts_with("eghil-platform/")
}

/// A path that cannot be written bare, written with its tree named.
fn pinned(moved: &str) -> String {
    if must_pin(moved) {
        format!("eghil-platform/{moved}")
    } else {
        moved.to_string()
    }
}

/// Hunt a line anchor the move invalidated: try `+1, -1, +2, -2, …` and accept
/// the first window that carries the words the clause puts in backticks.
///
/// `None` from `clause_matches` — the clause named nothing code-shaped — is not
/// treated as a match: an unverifiable sentence is no evidence that some other
/// line is the right one.
fn hunt(text: &str, cite: &Cite, path: &Path) -> Option<(usize, usize)> {
    let height = cite.end - cite.start;
    for step in 1..=FUZZ {
        let candidates = [Some(cite.start + step), cite.start.checked_sub(step)];
        for candidate in candidates.into_iter().flatten() {
            if candidate == 0 {
                continue;
            }
            let end = candidate + height;
            if let Ok(span) = cite_audit::read_span(path, candidate, end) {
                if cite_audit::clause_matches(text, cite, &span) == Some(true) {
                    return Some((candidate, end));
                }
            }
        }
    }
    None
}

/// Decide one matched citation: what the new path is, and whether this tool may
/// write it yet.
fn judge(trees: &Trees, text: &str, cite: &Cite, m: &Move, written: &Written) -> Verdict {
    let rel = written.rel();
    let rest = rel[m.source.len()..].trim_start_matches('/');
    let moved = if rest.is_empty() {
        m.target.clone()
    } else {
        format!("{}/{}", m.target, rest)
    };

    // Which tree the document means, and whether the new path has to say so.
    let path = match written {
        Written::Canonical { prefix, .. } => format!("{prefix}{moved}"),
        Written::Root { .. } => return Verdict::RootTree,
        Written::Bare { .. } => {
            match cite_audit::tree_named_in(text, cite.pos) {
                Some(Tree::Root) => return Verdict::RootTree,
                Some(Tree::Canonical) => {}
                // The legacy tree carries this same path and the document does
                // not say which copy it means. Not this tool's call to make.
                None if trees.platform.join(rel).exists() => {
                    let suggested = pinned(&moved);
                    return Verdict::Ambiguous(rewrite(suggested, moved, m, cite));
                }
                None => {}
            }
            pinned(&moved)
        }
    };

    let base = rewrite(path, moved, m, cite);
    let source = trees.workspace.join(&m.source);
    if source.exists() {
        return Verdict::Pending(base);
    }
    let target = trees.workspace.join(&m.target);
    if !target.exists() {
        return Verdict::Dead(format!(
            "stage {} left neither endpoint: `{}` is gone and `{}` is not on disk",
            m.stage, m.source, m.target
        ));
    }
    let at_target = trees.workspace.join(&base.rel);
    let reason = match cite_audit::read_span(&at_target, cite.start, cite.end) {
        Err(e) => e,
        // In range and either confirmed or unverifiable: the anchor stays.
        Ok(span) if cite_audit::clause_matches(text, cite, &span) != Some(false) => {
            return Verdict::Apply(base)
        }
        Ok(_) => "the clause's own words are not on the cited lines".to_string(),
    };
    match hunt(text, cite, &at_target) {
        Some((start, end)) => Verdict::Apply(Rewrite {
            start,
            end,
            shifted: true,
            ..base
        }),
        None => Verdict::Dead(format!(
            "{reason} (nothing within ±{FUZZ} lines carries it)"
        )),
    }
}

fn rewrite(path: String, rel: String, m: &Move, cite: &Cite) -> Rewrite {
    Rewrite {
        path,
        rel,
        stage: m.stage.clone(),
        start: cite.start,
        end: cite.end,
        shifted: false,
    }
}

/// Every citation in `docs` that names a path the manifest moves.
///
/// The second half of the return is the documents that could not be read: an
/// unreadable subject is a failure, not something to report zero findings for.
pub fn scan(trees: &Trees, docs: &[String], moves: &[Move]) -> (Vec<Hit>, Vec<String>) {
    let mut hits = Vec::new();
    let mut unreadable = Vec::new();
    for doc in docs {
        let path = trees.repo.join(doc);
        let Ok(text) = std::fs::read_to_string(&path) else {
            unreadable.push(format!("{doc}: unreadable"));
            continue;
        };
        for cite in cite_audit::extract_cites(&text) {
            let written = split(&cite.file);
            let Some(m) = matched(moves, written.rel()) else {
                continue;
            };
            let verdict = judge(trees, &text, &cite, m, &written);
            hits.push(Hit {
                doc: doc.clone(),
                line: line_of(&text, cite.pos),
                start: cite.start,
                end: cite.end,
                pos: cite.pos,
                path_len: cite.file.len(),
                old: cite.file,
                verdict,
            });
        }
    }
    (hits, unreadable)
}

/// Rewrite one document, right-to-left, so the offsets `scan` collected stay
/// valid while earlier citations are still in the buffer.
///
/// An unshifted hit replaces the path text only, so a citation's own numbers and
/// everything written after them survive byte-for-byte. Each replacement rechecks
/// the bytes it is about to overwrite against the path the finding was made from:
/// a document that changed between scan and write is skipped rather than
/// corrupted. Returns the new text and how many citations it rewrote.
pub fn apply(text: &str, hits: &[Hit]) -> (String, usize) {
    let mut writable: Vec<&Hit> = hits
        .iter()
        .filter(|h| matches!(h.verdict, Verdict::Apply(_)))
        .collect();
    writable.sort_by(|a, b| b.pos.cmp(&a.pos));
    let mut out = text.to_string();
    let mut count = 0;
    for hit in writable {
        let Verdict::Apply(r) = &hit.verdict else {
            continue;
        };
        if out.get(hit.pos..hit.pos + hit.path_len) != Some(hit.old.as_str()) {
            continue;
        }
        let to = if r.shifted {
            hit.pos + hit.path_len + tail_len(&out, hit.pos + hit.path_len)
        } else {
            hit.pos + hit.path_len
        };
        let replacement = if r.shifted {
            let numbers = if r.end == r.start {
                format!("{}", r.start)
            } else {
                format!("{}-{}", r.start, r.end)
            };
            format!("{}:{numbers}", r.path)
        } else {
            r.path.clone()
        };
        let (Some(head), Some(tail)) = (out.get(..hit.pos), out.get(to..)) else {
            continue;
        };
        out = format!("{head}{replacement}{tail}");
        count += 1;
    }
    (out, count)
}

/// The counts, by bucket, that both the human line and `--json` report.
#[derive(Debug, Default)]
struct Summary {
    docs: usize,
    matched: usize,
    apply: usize,
    pending: usize,
    ambiguous: usize,
    root_tree: usize,
    dead: usize,
    rewritten: usize,
}

impl Summary {
    fn tally(&mut self, kind: &str) {
        match kind {
            "APPLY" => self.apply += 1,
            "PENDING" => self.pending += 1,
            "AMBIGUOUS" => self.ambiguous += 1,
            "ROOT-TREE" => self.root_tree += 1,
            "DEAD" => self.dead += 1,
            _ => {}
        }
    }

    fn line(&self) -> String {
        format!(
            "REPOINT: docs={} matched={} applicable={} pending={} ambiguous={} root-tree={} dead={} rewritten={}",
            self.docs,
            self.matched,
            self.apply,
            self.pending,
            self.ambiguous,
            self.root_tree,
            self.dead,
            self.rewritten
        )
    }

    /// What `--apply` refuses to leave behind: a residual miss is a failure, not
    /// a warning (ADR 0022 §6), because a warning is an exemption list that has
    /// not been written down yet.
    fn residue(&self) -> usize {
        self.ambiguous + self.dead
    }
}

fn json_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// `cargo xtask cite-repoint [--apply] [--json] [<doc> …]`, paths relative to
/// the repository root. With no documents it walks the ledger subject set — the
/// same list `cite-audit --ledger` audits, so the two tools cannot disagree about
/// which documents are evidence.
pub fn run(args: &[String], workspace: &Path) -> ExitCode {
    let mut write = false;
    let mut json = false;
    let mut docs: Vec<String> = Vec::new();
    for arg in args {
        match arg.as_str() {
            "--apply" => write = true,
            "--json" => json = true,
            other => docs.push(other.to_string()),
        }
    }
    let Some(trees) = Trees::from_workspace(workspace) else {
        println!("cite-repoint [!!]: {workspace:?} has no parents — cannot find the two trees");
        return ExitCode::FAILURE;
    };
    let moves = match read_moves(workspace) {
        Ok(moves) => moves,
        Err(e) => {
            println!("cite-repoint [!!]: {e}");
            return ExitCode::FAILURE;
        }
    };
    if docs.is_empty() {
        docs = cite_audit::ledger_subjects(&trees.repo);
    }
    let mut stages: BTreeMap<String, usize> = BTreeMap::new();
    for m in &moves {
        *stages.entry(m.stage.clone()).or_default() += 1;
    }
    let tally = stages
        .iter()
        .map(|(stage, n)| format!("{stage}:{n}"))
        .collect::<Vec<_>>()
        .join(" ");
    println!(
        "cite-repoint: {} move(s) from {}, stages {tally}",
        moves.len(),
        crate::rename::MANIFEST_FILE
    );

    let (hits, unreadable) = scan(&trees, &docs, &moves);
    let mut summary = Summary {
        docs: docs.iter().collect::<BTreeSet<_>>().len(),
        matched: hits.len(),
        ..Summary::default()
    };
    for hit in &hits {
        summary.tally(hit.verdict.kind());
    }

    if json {
        println!("[");
        let rows = hits
            .iter()
            .map(|h| {
                let r = h.verdict.rewrite();
                let why = match &h.verdict {
                    Verdict::Dead(why) => why.clone(),
                    _ => String::new(),
                };
                format!(
                    "  {{\"doc\":{},\"line\":{},\"old\":{},\"oldAnchor\":\"{}-{}\",\"kind\":\"{}\",\"new\":{},\"newAnchor\":\"{}-{}\",\"shifted\":{},\"stage\":{},\"why\":{}}}",
                    json_string(&h.doc),
                    h.line,
                    json_string(&h.old),
                    h.start,
                    h.end,
                    h.verdict.kind(),
                    json_string(r.map(|r| r.path.as_str()).unwrap_or("")),
                    r.map(|r| r.start).unwrap_or(h.start),
                    r.map(|r| r.end).unwrap_or(h.end),
                    r.map(|r| r.shifted).unwrap_or(false),
                    json_string(r.map(|r| r.stage.as_str()).unwrap_or("")),
                    json_string(&why)
                )
            })
            .collect::<Vec<_>>()
            .join(",\n");
        println!("{rows}");
        println!("]");
    } else {
        let mut per_doc: BTreeMap<&str, Vec<&Hit>> = BTreeMap::new();
        for hit in &hits {
            per_doc.entry(hit.doc.as_str()).or_default().push(hit);
        }
        for (doc, rows) in per_doc {
            let count = |kind: &str| rows.iter().filter(|h| h.verdict.kind() == kind).count();
            println!(
                "cite-repoint: {doc}  matched {} | apply {} | pending {} | ambiguous {} | dead {} | root-tree {}",
                rows.len(),
                count("APPLY"),
                count("PENDING"),
                count("AMBIGUOUS"),
                count("DEAD"),
                count("ROOT-TREE")
            );
            for hit in rows.iter().take(PRINT_CAP) {
                println!("{}", hit.render());
            }
            if rows.len() > PRINT_CAP {
                println!(
                    "  … +{} more (cargo xtask cite-repoint --json for all)",
                    rows.len() - PRINT_CAP
                );
            }
        }
        if hits.is_empty() {
            println!("cite-repoint: no citation in the subjects names a path the manifest moves");
        }
    }

    for doc in &unreadable {
        println!("cite-repoint [!!] {doc}");
    }

    if write {
        let mut touched: Vec<String> = Vec::new();
        for doc in docs.iter().collect::<BTreeSet<_>>() {
            let rows: Vec<Hit> = hits
                .iter()
                .filter(|h| &h.doc == doc && matches!(h.verdict, Verdict::Apply(_)))
                .cloned()
                .collect();
            if rows.is_empty() {
                continue;
            }
            let path = trees.repo.join(doc);
            let Ok(text) = std::fs::read_to_string(&path) else {
                println!("cite-repoint [!!]: {doc}: cannot re-read for rewrite");
                return ExitCode::FAILURE;
            };
            let (rewritten, count) = apply(&text, &rows);
            if count == 0 {
                continue;
            }
            if let Err(e) = std::fs::write(&path, &rewritten) {
                println!("cite-repoint [!!]: {doc}: cannot write: {e}");
                return ExitCode::FAILURE;
            }
            summary.rewritten += count;
            touched.push(format!("{doc} ({count})"));
        }
        if touched.is_empty() {
            println!("cite-repoint: nothing rewritten — no stage has landed its moves yet");
        } else {
            println!(
                "cite-repoint: rewrote {} citation(s) in {}",
                summary.rewritten,
                touched.join(", ")
            );
        }
        if summary.ambiguous > 0 {
            println!(
                "cite-repoint [!!]: {} citation(s) name a path the root tree also carries, without naming a tree — qualify them, then repoint",
                summary.ambiguous
            );
        }
        if summary.dead > 0 {
            println!(
                "cite-repoint [!!]: {} citation(s) have no verifiable anchor at their target",
                summary.dead
            );
        }
        if summary.residue() > 0 || !unreadable.is_empty() {
            return ExitCode::FAILURE;
        }
    } else if summary.apply > 0 {
        println!(
            "cite-repoint: dry run — {} citation(s) ready to rewrite; pass --apply",
            summary.apply
        );
    }
    println!("{}", summary.line());
    if !unreadable.is_empty() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A two-tree repository: `<tmp>/platform` (root, legacy) beside
    /// `<tmp>/platform/eghil-platform` (canonical), plus a manifest and a document.
    struct Lab {
        root: PathBuf,
        trees: Trees,
    }

    fn lab(tag: &str) -> Lab {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "eghil-xtask-repoint-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        let workspace = root.join("platform/eghil-platform");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(root.join("platform")).unwrap();
        Lab {
            root: root.clone(),
            trees: Trees {
                repo: root.clone(),
                platform: root.join("platform"),
                workspace,
            },
        }
    }

    impl Lab {
        fn write(&self, abs: &Path, body: &str) {
            std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
            std::fs::write(abs, body).unwrap();
        }
        fn canonical(&self, rel: &str, body: &str) {
            self.write(&self.trees.workspace.join(rel), body);
        }
        fn manifest(&self, rows: &str) {
            self.canonical(crate::rename::MANIFEST_FILE, rows);
        }
        fn legacy(&self, rel: &str, body: &str) {
            self.write(&self.trees.platform.join(rel), body);
        }
        /// The document under audit, and its path as the tool takes it.
        fn doc(&self, body: &str) -> String {
            self.write(&self.root.join("docs/LEDGER.md"), body);
            "docs/LEDGER.md".to_string()
        }
        fn text(&self) -> String {
            std::fs::read_to_string(self.root.join("docs/LEDGER.md")).unwrap()
        }
        fn hits(&self, doc: &str) -> Vec<Hit> {
            let moves = read_moves(&self.trees.workspace).unwrap();
            let (hits, unreadable) = scan(&self.trees, &[doc.to_string()], &moves);
            assert_eq!(unreadable, Vec::<String>::new());
            hits
        }
        fn rewritten(&self, doc: &str) -> (String, usize) {
            apply(&self.text(), &self.hits(doc))
        }
    }

    const MOVE: &str =
        "[[move]]\nsource = \"crates/foundation/core\"\ntarget = \"platform/eghil-core\"\nstage = \"R1\"\n";
    const LIB: &str = "//! core\npub fn prepare(\n    manifest: &str,\n) -> Ok\n";

    /// Rule 2 of the header: before the stage lands there is nothing to write,
    /// because every repointed citation would dangle in the target directory
    /// that does not exist yet.
    #[test]
    fn a_move_that_has_not_landed_is_reported_not_rewritten() {
        let lab = lab("pending");
        lab.canonical("crates/foundation/core/src/lib.rs", LIB);
        lab.manifest(MOVE);
        let doc = lab.doc("the gate is `eghil-platform/crates/foundation/core/src/lib.rs:2-3`.\n");
        let hits = lab.hits(&doc);
        assert_eq!(hits.len(), 1);
        assert!(
            matches!(hits[0].verdict, Verdict::Pending(_)),
            "{:?}",
            hits[0].verdict
        );
        let (rewritten, count) = lab.rewritten(&doc);
        assert_eq!(
            (count, rewritten),
            (0, lab.text()),
            "nothing is writable pre-move"
        );
    }

    /// Once the directory has moved, the same citation is writable — and the bare
    /// form has to gain its prefix, or `platform/eghil-core` would read as the
    /// *root* tree's `platform/`.
    #[test]
    fn the_rewrite_lands_with_the_stage() {
        let lab = lab("landed");
        lab.canonical("platform/eghil-core/src/lib.rs", LIB);
        lab.manifest(MOVE);
        let doc = lab.doc("the gate is `crates/foundation/core/src/lib.rs:2-3`.\n");
        let hits = lab.hits(&doc);
        let Verdict::Apply(r) = &hits[0].verdict else {
            panic!("expected an applicable rewrite, got {:?}", hits[0].verdict);
        };
        assert_eq!(r.path, "eghil-platform/platform/eghil-core/src/lib.rs");
        assert_eq!((r.start, r.end, r.shifted), (2, 3, false));
        let (rewritten, count) = lab.rewritten(&doc);
        assert_eq!(count, 1);
        assert_eq!(
            rewritten,
            "the gate is `eghil-platform/platform/eghil-core/src/lib.rs:2-3`.\n"
        );
    }

    /// A citation that already pinned its tree keeps that pin: the rewrite moves
    /// the path, not the document's way of naming a tree.
    #[test]
    fn an_explicit_prefix_is_preserved() {
        let lab = lab("prefix");
        lab.canonical("platform/eghil-core/src/lib.rs", LIB);
        lab.manifest(MOVE);
        let doc = lab.doc("see `platform/eghil-platform/crates/foundation/core/src/lib.rs:2`.\n");
        let hits = lab.hits(&doc);
        let Verdict::Apply(r) = &hits[0].verdict else {
            panic!("{:?}", hits[0].verdict);
        };
        assert_eq!(
            r.path,
            "platform/eghil-platform/platform/eghil-core/src/lib.rs"
        );
    }

    /// A target outside the name-stutter group needs no prefix at all, and
    /// inventing one there would churn a citation that was fine as written.
    #[test]
    fn a_bare_path_that_stays_unambiguous_stays_bare() {
        let lab = lab("adapters");
        lab.manifest("[[move]]\nsource = \"crates/data/postgres\"\ntarget = \"adapters/eghil-persistence-postgres\"\nstage = \"R4\"\n");
        lab.canonical("adapters/eghil-persistence-postgres/src/lib.rs", LIB);
        let doc = lab.doc("the engine is `crates/data/postgres/src/lib.rs:2-3`.\n");
        let hits = lab.hits(&doc);
        let Verdict::Apply(r) = &hits[0].verdict else {
            panic!("{:?}", hits[0].verdict);
        };
        assert_eq!(r.path, "adapters/eghil-persistence-postgres/src/lib.rs");
    }

    /// Rule 1: the legacy tree carries the same bare path, the prose names no
    /// tree, and the two copies are different documents. Which one the sentence
    /// means is not decidable from the file, so `--apply` touches nothing.
    #[test]
    fn a_bare_path_both_trees_carry_is_never_guessed() {
        let lab = lab("ambiguous");
        lab.canonical("platform/eghil-core/src/lib.rs", LIB);
        lab.legacy("crates/foundation/core/src/lib.rs", "stale legacy copy\n");
        lab.manifest(MOVE);
        let doc = lab.doc("the gate is `crates/foundation/core/src/lib.rs:2-3`.\n");
        let hits = lab.hits(&doc);
        assert!(
            matches!(hits[0].verdict, Verdict::Ambiguous(_)),
            "{:?}",
            hits[0].verdict
        );
        assert_eq!(
            hits[0].verdict.rewrite().unwrap().path,
            "eghil-platform/platform/eghil-core/src/lib.rs"
        );
        let (rewritten, count) = lab.rewritten(&doc);
        assert_eq!(
            (count, rewritten),
            (0, lab.text()),
            "ambiguous means untouched"
        );
    }

    /// …and the same path becomes decidable the moment the prose names the tree,
    /// which is exactly what the AMBIGUOUS row is asking an editor to do.
    #[test]
    fn prose_that_names_the_canonical_tree_resolves_a_bare_citation() {
        let lab = lab("prose");
        lab.canonical("platform/eghil-core/src/lib.rs", LIB);
        lab.legacy("crates/foundation/core/src/lib.rs", "stale legacy copy\n");
        lab.manifest(MOVE);
        let doc =
            lab.doc("`eghil-platform` — the gate is `crates/foundation/core/src/lib.rs:2-3`.\n");
        let hits = lab.hits(&doc);
        assert!(
            matches!(hits[0].verdict, Verdict::Apply(_)),
            "{:?}",
            hits[0].verdict
        );
    }

    /// The root tree is a legacy reference tree (ADR 0022 §1). A citation that
    /// names it is not this manifest's business, and rewriting it would be a
    /// silent re-point into the fork.
    #[test]
    fn the_root_tree_is_left_alone() {
        let lab = lab("root");
        lab.canonical("platform/eghil-core/src/lib.rs", LIB);
        lab.legacy("crates/foundation/core/src/lib.rs", LIB);
        lab.manifest(MOVE);
        let doc =
            lab.doc("the legacy tree has `platform/crates/foundation/core/src/lib.rs:2-3`.\n");
        let hits = lab.hits(&doc);
        assert_eq!(hits.len(), 1, "reported, never silent");
        assert_eq!(hits[0].verdict, Verdict::RootTree);
        assert_eq!(lab.rewritten(&doc).1, 0);
    }

    /// A stage commit edits files, so an anchor can land on the wrong lines
    /// after its path moves. It is hunted within the window and the numbers are
    /// rewritten with it — bounded, because a citation that drifted forty lines
    /// is a rewritten section, not a repoint.
    ///
    /// The window the hunt returns is the *nearest* one carrying the clause's
    /// claim, not the definition the sentence was describing: `clause_matches`
    /// asks whether the span contradicts the document, which is a weaker and
    /// much more honest question than "where is `prepare` defined".
    #[test]
    fn a_drifted_anchor_is_hunted_and_renumbered() {
        let lab = lab("fuzz");
        lab.canonical(
            "platform/eghil-core/src/lib.rs",
            "//! core\n// moved\n// churn\npub fn prepare(\n    manifest: &str,\n) -> Ok\n",
        );
        lab.manifest(MOVE);
        let doc = lab
            .doc("the `prepare` gate is `eghil-platform/crates/foundation/core/src/lib.rs:1-2`.\n");
        let hits = lab.hits(&doc);
        let Verdict::Apply(r) = &hits[0].verdict else {
            panic!("{:?}", hits[0].verdict);
        };
        assert_eq!(
            (r.start, r.end, r.shifted),
            (3, 4, true),
            "two lines down: the nearest window that carries the claim"
        );
        let span = cite_audit::read_span(
            &lab.trees.workspace.join("platform/eghil-core/src/lib.rs"),
            r.start,
            r.end,
        )
        .unwrap();
        assert!(
            span.contains("prepare"),
            "the hunt must land on a true span: {span}"
        );
        let (rewritten, count) = lab.rewritten(&doc);
        assert_eq!(count, 1);
        assert_eq!(
            rewritten,
            "the `prepare` gate is `eghil-platform/platform/eghil-core/src/lib.rs:3-4`.\n"
        );
    }

    /// The other half of the same rule: what cannot be found is a FAIL row.
    #[test]
    fn an_anchor_that_cannot_be_found_is_a_fail_row() {
        let lab = lab("dead");
        lab.canonical("platform/eghil-core/src/lib.rs", "pub fn unrelated() {}\n");
        lab.manifest(MOVE);
        let doc = lab.doc("the gate is `eghil-platform/crates/foundation/core/src/lib.rs:2-3`.\n");
        let hits = lab.hits(&doc);
        let Verdict::Dead(why) = &hits[0].verdict else {
            panic!("expected DEAD, got {:?}", hits[0].verdict);
        };
        assert!(why.contains("nothing within ±8 lines"), "{why}");
    }

    /// A clause that names nothing code-shaped is unverifiable, not confirmed:
    /// the anchor is kept as written and no claim is made about it.
    #[test]
    fn an_unverifiable_clause_does_not_claim_a_confirmation() {
        let lab = lab("unverifiable");
        lab.canonical(
            "platform/eghil-core/src/lib.rs",
            "totally different bytes here\n",
        );
        lab.manifest(MOVE);
        let doc = lab.doc(
            "parsed from disk without recompiling — `eghil-platform/crates/foundation/core/src/lib.rs:1`.\n",
        );
        let hits = lab.hits(&doc);
        let Verdict::Apply(r) = &hits[0].verdict else {
            panic!("{:?}", hits[0].verdict);
        };
        assert!(
            !r.shifted,
            "an unverifiable sentence cannot justify a shift"
        );
        assert_eq!((r.start, r.end), (1, 1));
    }

    /// Only the deepest member claims a citation, so a nested crate moves on its
    /// own row rather than being dragged by its parent's prefix.
    #[test]
    fn the_longest_source_wins() {
        let lab = lab("nested");
        lab.manifest(&format!(
            "{MOVE}[[move]]\nsource = \"crates/foundation/core/vendor/tiny\"\ntarget = \"platform/eghil-tiny\"\nstage = \"R1\"\n"
        ));
        lab.canonical("platform/eghil-tiny/src/lib.rs", LIB);
        let doc = lab.doc(
            "outer `crates/foundation/core/src/lib.rs:2`, inner `crates/foundation/core/vendor/tiny/src/lib.rs:2`.\n",
        );
        let hits = lab.hits(&doc);
        let paths: Vec<String> = hits
            .iter()
            .map(|h| match &h.verdict {
                Verdict::Dead(why) => why.clone(),
                _ => h.verdict.rewrite().unwrap().path.clone(),
            })
            .collect();
        assert_eq!(paths.len(), 2, "{paths:?}");
        assert!(paths[0].contains("eghil-core"), "{paths:?}");
        assert!(paths[1].contains("eghil-tiny"), "{paths:?}");
    }

    /// A manifest row with no endpoint on either side is a finding: the plan and
    /// the tree have diverged, and there is no citation that can be pointed at it.
    #[test]
    fn a_move_that_landed_nowhere_is_dead() {
        let lab = lab("nowhere");
        lab.manifest(MOVE);
        let doc = lab.doc("the gate is `eghil-platform/crates/foundation/core/src/lib.rs:2-3`.\n");
        let hits = lab.hits(&doc);
        assert!(
            matches!(hits[0].verdict, Verdict::Dead(_)),
            "{:?}",
            hits[0].verdict
        );
    }

    /// A manifest that parses to nothing stops the run: there is no honest
    /// repoint available against a plan this tool cannot read.
    #[test]
    fn a_manifest_with_no_rows_refuses_the_run() {
        let lab = lab("empty-manifest");
        lab.manifest("# nothing planned\n");
        let err = read_moves(&lab.trees.workspace).unwrap_err();
        assert!(err.contains("no [[move]]"), "{err}");
    }

    /// A citation is matched on the path the document wrote, so a backslash
    /// separator is not a reason to miss a move.
    #[test]
    fn a_windows_separator_is_still_a_citation() {
        let lab = lab("backslash");
        lab.canonical("platform/eghil-core/src/lib.rs", LIB);
        lab.manifest(MOVE);
        let doc = lab.doc("the gate is `crates\\foundation\\core\\src\\lib.rs:2-3`.\n");
        let hits = lab.hits(&doc);
        assert_eq!(hits.len(), 1, "the separator did not hide the move");
        let (rewritten, count) = lab.rewritten(&doc);
        assert_eq!(count, 1);
        assert!(
            rewritten.contains("eghil-platform/platform/eghil-core/src/lib.rs:2-3"),
            "{rewritten}"
        );
    }

    /// The live tree after W11's stages landed and the ledger citations were
    /// repointed: no citation still names a pre-move path. The matches that
    /// remain name the root tree, which ADR 0022 §1 puts outside this
    /// manifest's business — they are reported so the boundary stays visible
    /// rather than silent.
    #[test]
    fn the_live_ledger_cites_the_landed_tree() {
        let workspace = crate::root_dir();
        let trees = Trees::from_workspace(workspace).expect("eghil-platform has two parents");
        let moves = read_moves(workspace).expect("the reviewed manifest is readable");
        // The plan is reviewed in the manifest, not frozen at a number here: a
        // hard-coded `88` is a second copy of a fact the manifest owns, and it
        // went stale the moment the freeze was regenerated to ten rows — inside
        // the test whose job is to notice exactly that kind of drift.
        assert!(
            !moves.is_empty(),
            "the reviewed manifest names at least one move"
        );
        assert!(
            moves.iter().all(|m| m.stage.starts_with('R')),
            "every row names its stage"
        );
        // Only a move whose stage has landed makes a claim about the ledger. A
        // pending stage still has its source directory on disk, so a citation of
        // that path names a live file - and `cite-audit` refuses a citation of
        // the destination, which does not exist yet. Demanding the destination
        // before the move lands sets the two gates against each other; `xtask`
        // is the one row still pending (R6), so it is excluded here.
        let landed: Vec<Move> = moves
            .iter()
            .filter(|m| !trees.repo.join(&m.source).exists())
            .cloned()
            .collect();
        let docs = cite_audit::ledger_subjects(&trees.repo);
        // Layout-neutral: the subject is repository-root-relative, so the
        // conformance spine is either `conformance/…` (this workspace is the
        // repository) or `…/conformance/…` (it sits under `platform/`). The
        // leading slash the first draft required only ever matched the second.
        assert!(
            docs.iter()
                .any(|d| d.contains("/conformance/") || d.starts_with("conformance/")),
            "conformance markdown joined the ledger set: {docs:?}"
        );
        let (hits, unreadable) = scan(&trees, &docs, &landed);
        assert_eq!(
            unreadable,
            Vec::<String>::new(),
            "every subject is readable"
        );
        let unresolved: Vec<&Hit> = hits
            .iter()
            .filter(|h| !matches!(h.verdict, Verdict::RootTree))
            .collect();
        assert!(
            unresolved.is_empty(),
            "the ledger still names a path the manifest moves: {unresolved:?}"
        );
        // Only meaningful when the manifest actually intersects the ledger: with
        // no matched citation there is no root-tree row to report, and demanding
        // one would turn "the plan moved on" into a red gate.
        if !hits.is_empty() {
            assert!(
                hits.iter().any(|h| matches!(h.verdict, Verdict::RootTree)),
                "the root-tree citations are reported, not dropped"
            );
        }
    }
}
