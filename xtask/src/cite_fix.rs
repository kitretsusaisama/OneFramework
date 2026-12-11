//! `cargo xtask cite-fix` — mechanical re-anchoring of citations that drifted.
//!
//! `cite-audit` says a citation is wrong. This tool says what it should be, or
//! refuses. Those are deliberately different jobs, and the three rules below
//! are what keep the second from undoing the first.
//!
//! 1. **It never decides what the sentence means.** The subject of a citation
//!    is the backticked span nearest to it in the clause — `` `prepare`
//!    (`crates/x/src/lib.rs:12`) `` is a claim about `prepare` — and that is a
//!    property of the prose, not a guess. The tool walks outward from the
//!    citation, and the first span that actually occurs in the cited file is
//!    the anchor.
//! 2. **It prefers a declaration to an occurrence.** `fn prepare(`, `struct
//!    IdempotencyKey {`, `impl Ord for …` are the lines a ledger means when it
//!    cites a symbol. A name that appears once as an occurrence is accepted; a
//!    name that appears twice anywhere is **AMBIGUOUS**, because two candidate
//!    lines and one citation is a question only the document's owner can
//!    answer.
//! 3. **A path that moved is remapped from a reviewed table, never searched
//!    for.** The table below is the whole of what this tool knows about file
//!    moves; a path it does not name stays **DEAD** and is reported. That is
//!    the same rule `cite-repoint` applies to the rename manifest (ADR 0022
//!    §6) — "citations are repointed, never exempted" — and it is why this
//!    tool cannot invent an anchor for code that no longer exists.
//!
//! Dry-run is the default and prints every row with the span it proposes, so
//! the diff that follows can be read as a decision rather than trusted as a
//! transformation. `--apply` writes only `APPLY` rows and fails while any
//! `AMBIGUOUS` or `DEAD` row remains, for the same reason `cite-repoint` does:
//! a residue that prints is not the same thing as a residue that stops a
//! commit.
//!
//! # What it deliberately cannot do
//!
//! It cannot tell you the sentence is *still true*. Moving `:993` to `:995`
//! because `activation_guard` lives there says nothing about whether the guard
//! still serialises publication. The gate that matters remains `cite-audit`
//! plus a reader; this tool exists so that the reader spends their attention
//! on the handful of claims that need judgement instead of on 89 line numbers.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::cite_audit::{self, Cite, Resolved};

/// Where a path moved, as a reviewable table rather than a search.
///
/// Longest match wins, so `…/src/lib.rs` is answered before the directory rule
/// that would otherwise append `src/lib.rs` to a module directory. Every entry
/// was read at its destination before it was added: this table is the claim
/// "this file is that file", and a wrong row re-points evidence at code the
/// sentence never described.
const PATH_MAP: &[(&str, &str)] = &[
    // The persistence adapters became modules of `crates/adapters`, so their
    // crate roots are `mod.rs` rather than `lib.rs`, and `src/` is the module
    // directory itself rather than a directory below it.
    (
        "adapters/eghil-persistence-postgres/src/lib.rs",
        "crates/adapters/src/database/postgres/mod.rs",
    ),
    (
        "adapters/eghil-persistence-mysql/src/lib.rs",
        "crates/adapters/src/database/mysql/mod.rs",
    ),
    (
        "adapters/eghil-persistence-postgres/src/",
        "crates/adapters/src/database/postgres/",
    ),
    (
        "adapters/eghil-persistence-mysql/src/",
        "crates/adapters/src/database/mysql/",
    ),
    // The pre-collapse umbrella layout that named the same backends by data
    // store rather than by adapter.
    (
        "crates/data/postgres/src/lib.rs",
        "crates/adapters/src/database/postgres/mod.rs",
    ),
    (
        "crates/data/mysql/src/lib.rs",
        "crates/adapters/src/database/mysql/mod.rs",
    ),
    (
        "crates/data/postgres/src/",
        "crates/adapters/src/database/postgres/",
    ),
    (
        "crates/data/mysql/src/",
        "crates/adapters/src/database/mysql/",
    ),
    // The demo and the console kept their code and changed their home. The
    // demo kept its `src/` shape; the console did too.
    ("runtime/kelson-demo/", "examples/eghil-host-demo/"),
    ("platform/tools/kelson-console/", "tooling/eghil-console/"),
    ("tools/kelson-console/", "tooling/eghil-console/"),
    // The repo automation moved to the canonical top-level `xtask/`.
    ("tooling/eghil-xtask/", "xtask/"),
    // An enterprise sub-tree that was flattened into the platform umbrella.
    (
        "platform/crates/enterprise/deployment/src/",
        "platform/eghil-deployment/src/",
    ),
    // The execution engine lives under the platform umbrella in this tree.
    ("crates/execution/engine/src/", "platform/eghil-engine/src/"),
    // The two workspace manifests were promoted from the root tree to the
    // repository root when the canonical workspace started owning them.
    ("platform/Cargo.toml", "Cargo.toml"),
    ("platform/deny.toml", "deny.toml"),
];

/// Extensions whose files carry declarations worth anchoring to. A citation
/// into a document is not something this tool can re-anchor: the span is prose,
/// and moving it would be an edit to the sentence.
const CODE_EXTENSIONS: &[&str] = &["rs", "toml", "sql", "json", "wit", "ydl", "yaml"];

/// What this tool decided about one citation.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Verdict {
    /// The citation resolves and the clause's own words are in the span.
    Ok,
    /// Resolves, but the clause names nothing code-shaped: there is no claim to
    /// check, and therefore none to move.
    Unverifiable,
    /// A new path and/or anchor that carries the clause's subject.
    Apply(Rewrite),
    /// More than one line carries the subject. Not this tool's call.
    Ambiguous(String),
    /// No line carries the subject, or the path has no reviewed destination.
    Dead(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Rewrite {
    /// The path exactly as it should be written in the document.
    path: String,
    start: usize,
    end: usize,
    /// One line saying why this anchor: the identifier and where it was found.
    why: String,
}

impl Verdict {
    fn kind(&self) -> &'static str {
        match self {
            Verdict::Ok => "OK",
            Verdict::Unverifiable => "UNVERIFIABLE",
            Verdict::Apply(_) => "APPLY",
            Verdict::Ambiguous(_) => "AMBIGUOUS",
            Verdict::Dead(_) => "DEAD",
        }
    }
}

#[derive(Debug, Clone)]
struct Hit {
    doc: String,
    line: usize,
    /// The citation as the document wrote it: `path:start-end`.
    old: String,
    pos: usize,
    path_len: usize,
    /// The span the citation names now, for the report.
    preview: String,
    verdict: Verdict,
}

impl Hit {
    fn render(&self) -> String {
        let detail = match &self.verdict {
            Verdict::Ok | Verdict::Unverifiable => format!("{}  {}", self.old, self.preview),
            Verdict::Apply(r) => format!(
                "{}  ->  {}:{}-{}   [{}] {}",
                self.old, r.path, r.start, r.end, r.why, self.preview
            ),
            Verdict::Ambiguous(why) | Verdict::Dead(why) => {
                format!("{}  --  {why}", self.old)
            }
        };
        format!(
            "  {:<12} {}:{}  {detail}",
            self.verdict.kind(),
            self.doc,
            self.line
        )
    }
}

// ---------------------------------------------------------------------------
// document scanning
// ---------------------------------------------------------------------------

/// The span's byte range in the document, or `None` when the citation is not
/// backticked (the ledger documents write a few that way).
fn cite_span(text: &str, cite: &Cite) -> (usize, usize) {
    let after = cite.pos + cite.file.len() + numeric_tail_len(text, cite.pos + cite.file.len());
    let open = cite.pos > 0 && text.as_bytes().get(cite.pos - 1) == Some(&b'`');
    let close = text.as_bytes().get(after) == Some(&b'`');
    match (open, close) {
        (true, true) => (cite.pos - 1, after + 1),
        _ => (cite.pos, after),
    }
}

/// The length of the `:START(-END)` tail written after the path, so the
/// citation's own span can be located without re-parsing the numbers.
fn numeric_tail_len(text: &str, after: usize) -> usize {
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

/// Characters that end a clause in these documents. Mirrors
/// `cite_audit::is_clause_stop`, which is private because the gate owns the
/// authoritative definition; this copy exists so the *lookback* for a subject
/// cannot wander into the previous claim of a table row.
fn clause_stop(c: char) -> bool {
    matches!(c, '.' | ';' | ',' | '!' | '?' | '|')
}

/// How far from the citation its subject may sit. A clause in these documents
/// packs several symbols onto one line; 400 bytes reaches the symbol the
/// citation belongs to without reaching the next row's.
const SUBJECT_REACH: usize = 400;

/// The claimed symbols of `cite`, nearest first.
///
/// Nearest is the whole rule: a citation is attached to the symbol its clause
/// put next to it, which is why `` `readyz` checks every module with
/// `is_serving` (`routes.rs:741`) `` is read as a claim about `is_serving` and
/// falls back to `readyz` only when `is_serving` is gone.
///
/// The walk is *local* — outward from the citation, stopping at a clause
/// boundary — rather than a global pairing of backticks. These documents
/// contain doubly-wrapped spans (`` `` `x` `` ``), and one unpaired backtick
/// anywhere in a file would shift every span after it, which is how a claim
/// about `IdempotencyKey` was once read as a claim about `cfg`.
fn ordered_tokens(text: &str, cite: &Cite) -> Vec<String> {
    let (span_start, span_end) = cite_span(text, cite);

    let mut left: Vec<String> = Vec::new();
    let mut cursor = span_start;
    while cursor > 0 && span_start - cursor < SUBJECT_REACH {
        let Some(close) = text[..cursor].rfind('`') else {
            break;
        };
        if text[close + 1..cursor].contains(|c: char| clause_stop(c)) {
            break;
        }
        let Some(open) = text[..close].rfind('`') else {
            break;
        };
        if text[open + 1..close].contains('\n') && !text[open + 1..close].trim().is_empty() {
            // A span that spans lines is a code fence, not an inline claim.
            break;
        }
        if let Some(tok) = cite_audit::normalize_token(&text[open + 1..close]) {
            left.push(tok);
        }
        cursor = open;
    }

    let mut right: Vec<String> = Vec::new();
    let mut cursor = span_end;
    while cursor < text.len() && cursor - span_end < SUBJECT_REACH {
        let Some(open) = text[cursor..].find('`').map(|x| cursor + x) else {
            break;
        };
        if text[cursor..open].contains(|c: char| clause_stop(c)) {
            break;
        }
        let Some(close) = text[open + 1..].find('`').map(|x| open + 1 + x) else {
            break;
        };
        if let Some(tok) = cite_audit::normalize_token(&text[open + 1..close]) {
            right.push(tok);
        }
        cursor = close + 1;
    }

    let mut out = Vec::new();
    for i in 0..left.len().max(right.len()) {
        if let Some(tok) = left.get(i) {
            if !out.contains(tok) {
                out.push(tok.clone());
            }
        }
        if let Some(tok) = right.get(i) {
            if !out.contains(tok) {
                out.push(tok.clone());
            }
        }
    }
    out
}

/// The identifier a backticked token claims: the last segment of a `Type::item`
/// path, with a stated prefix wildcard removed.
fn identifier_of(token: &str) -> Option<String> {
    let last = token.rsplit("::").next().unwrap_or(token);
    let last = last.trim_end_matches('*');
    let mut chars = last.chars();
    let first = chars.next()?;
    if !(first.is_ascii_alphabetic() || first == '_') || last.len() < 2 {
        return None;
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    Some(last.to_string())
}

/// Whether `line` declares `ident` with `kind` (`fn `, `struct `, …).
fn declares(line: &str, kind: &str, ident: &str) -> bool {
    let mut from = 0;
    while let Some(rel) = line[from..].find(kind) {
        let at = from + rel + kind.len();
        let rest = &line[at..];
        if let Some(tail) = rest.strip_prefix(ident) {
            let next = tail.chars().next();
            let boundary = next
                .map(|c| !(c.is_alphanumeric() || c == '_'))
                .unwrap_or(true);
            // `pub(crate)` and friends sit before the keyword, so the byte
            // before `kind` may be anything; a word that merely ends in `fn`
            // (`unsafe_fn`) must not count, hence the check below.
            let before_ok = {
                let head = &line[..at - kind.len()];
                head.chars()
                    .next_back()
                    .map(|c| !(c.is_alphanumeric() || c == '_'))
                    .unwrap_or(true)
            };
            if boundary && before_ok && !tail.is_empty() {
                return true;
            }
        }
        from = at;
        if from >= line.len() {
            break;
        }
    }
    false
}

/// Whether `line` mentions `ident` as a whole word.
fn mentions(line: &str, ident: &str) -> bool {
    let mut from = 0;
    while let Some(rel) = line[from..].find(ident) {
        let at = from + rel;
        let before_ok = line[..at]
            .chars()
            .next_back()
            .map(|c| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(true);
        let after = &line[at + ident.len()..];
        let after_ok = after
            .chars()
            .next()
            .map(|c| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(true);
        if before_ok && after_ok {
            return true;
        }
        from = at + ident.len();
        if from >= line.len() {
            break;
        }
    }
    false
}

/// The lines of `content` that carry `ident`, split into declarations and plain
/// mentions. Declarations are the anchors a citation means.
fn anchors(content: &str, ident: &str) -> (Vec<usize>, Vec<usize>) {
    const KINDS: &[&str] = &[
        "fn ", "struct ", "enum ", "trait ", "const ", "static ", "type ", "mod ", "impl ",
    ];
    let mut decls = Vec::new();
    let mut talks = Vec::new();
    for (idx, line) in content.lines().enumerate() {
        let ln = idx + 1;
        if KINDS.iter().any(|k| declares(line, k, ident)) {
            decls.push(ln);
        } else if mentions(line, ident) {
            talks.push(ln);
        }
    }
    (decls, talks)
}

// ---------------------------------------------------------------------------
// path mapping
// ---------------------------------------------------------------------------

/// Strip the tree prefixes a document may have written, leaving a path
/// relative to the repository root.
fn bare_path(file: &str) -> String {
    let norm = file.replace('\\', "/");
    if let Some(rest) = norm.strip_prefix("platform/eghil-platform/") {
        return rest.to_string();
    }
    if let Some(rest) = norm.strip_prefix("keel-platform/") {
        return rest.to_string();
    }
    if let Some(rest) = norm.strip_prefix("platform/") {
        // The root tree is also a real directory, so it stays part of the path.
        return format!("platform/{rest}");
    }
    norm
}

/// The reviewed destination for `file`, written the way the documents write a
/// canonical-tree path, and the repository-relative form used for lookup.
fn remap_path(file: &str) -> Option<(String, String)> {
    let bare = bare_path(file);
    for (old, new) in PATH_MAP {
        let Some(rest) = bare.strip_prefix(*old) else {
            continue;
        };
        let written = write_as(format!("{new}{rest}"));
        let rel = bare_path(&written);
        return Some((written, rel));
    }
    None
}

/// How a repository-relative path should be spelled in a ledger document.
///
/// Workspace-root files get the `platform/eghil-platform/` prefix that the
/// documents already use for them; a path that lives inside the legacy
/// `platform/` tree keeps that tree's own prefix. Writing a root file bare is
/// legal but fragile — a bare path within 90 characters of the word `platform`
/// is read as the root tree — so the explicit form is what the rewrite emits.
fn write_as(rel: String) -> String {
    if rel.starts_with("platform/") {
        rel
    } else {
        format!("platform/eghil-platform/{rel}")
    }
}

/// Where `written` lands on disk, using the same three bases `cite-audit`
/// probes: the repository, the root tree, and the canonical tree.
fn locate(repo_root: &Path, written: &str) -> Option<PathBuf> {
    let norm = written.replace('\\', "/");
    let mut candidates = Vec::new();
    if let Some(rest) = norm.strip_prefix("platform/eghil-platform/") {
        candidates.push(repo_root.join(rest));
    }
    if let Some(rest) = norm.strip_prefix("keel-platform/") {
        candidates.push(repo_root.join(rest));
        candidates.push(repo_root.join("platform/eghil-platform").join(rest));
    }
    if norm.starts_with("platform/") {
        candidates.push(repo_root.join(&norm));
    }
    candidates.push(repo_root.join(&norm));
    candidates.push(repo_root.join("platform").join(&norm));
    candidates.push(repo_root.join("platform/eghil-platform").join(&norm));
    candidates.into_iter().find(|p| p.exists())
}

fn code_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| CODE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn line_of(text: &str, pos: usize) -> usize {
    text.get(..pos)
        .map(|b| b.matches('\n').count() + 1)
        .unwrap_or(1)
}

/// The citation exactly as the document wrote it, numbers included.
///
/// Built from the document rather than from `start`/`end`, because a document
/// writes `:12` for a one-line span and `:12-20` for a range, and a rewrite
/// that replaced `path:12` with `path:12-12` would change a citation nobody
/// asked it to touch.
fn written_cite(text: &str, cite: &Cite) -> String {
    let tail = numeric_tail_len(text, cite.pos + cite.file.len());
    text.get(cite.pos..cite.pos + cite.file.len() + tail)
        .unwrap_or("")
        .to_string()
}

/// One line of the file, for the report — so a reviewer sees what the new
/// anchor actually says without opening the file.
fn first_line(content: &str, start: usize) -> String {
    content
        .lines()
        .nth(start.saturating_sub(1))
        .unwrap_or("")
        .trim()
        .chars()
        .take(80)
        .collect()
}

// ---------------------------------------------------------------------------
// judging
// ---------------------------------------------------------------------------

fn judge(repo_root: &Path, text: &str, cite: &Cite) -> (Verdict, String) {
    let platform_root = repo_root.join("platform");
    match cite_audit::resolve(text, &platform_root, cite) {
        Ok(Resolved::External) => (Verdict::Unverifiable, "declared external".to_string()),
        Ok(Resolved::Found { path, lines }) => {
            let preview = lines
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .chars()
                .take(80)
                .collect();
            match cite_audit::clause_matches(text, cite, &lines) {
                None => (Verdict::Unverifiable, preview),
                Some(true) => (Verdict::Ok, preview),
                Some(false) => (
                    reanchor(text, cite, cite.file.clone(), &path, "drift"),
                    preview,
                ),
            }
        }
        Err(u) => {
            let message = u.message().to_string();
            let Some((written, _rel)) = remap_path(&cite.file) else {
                return (
                    Verdict::Dead(format!("{message} — no reviewed destination for this path")),
                    String::new(),
                );
            };
            let Some(path) = locate(repo_root, &written) else {
                return (
                    Verdict::Dead(format!(
                        "{message} — the mapped path `{written}` is not on disk either"
                    )),
                    String::new(),
                );
            };
            (
                reanchor(text, cite, written, &path, "repoint"),
                String::new(),
            )
        }
    }
}

/// Find the anchor for the clause's subject in `path` and propose the rewrite.
fn reanchor(text: &str, cite: &Cite, path: String, file: &Path, why: &str) -> Verdict {
    if !code_file(file) {
        return Verdict::Dead(format!(
            "{why}: `{}` is not a code file, so there is no anchor to move",
            file.display()
        ));
    }
    let content = match std::fs::read_to_string(file) {
        Ok(c) => c,
        Err(e) => return Verdict::Dead(format!("{why}: unreadable {}: {e}", file.display())),
    };
    let height = cite.end - cite.start;
    let total = content.lines().count().max(1);
    let mut tried = Vec::new();
    for token in ordered_tokens(text, cite) {
        let Some(ident) = identifier_of(&token) else {
            continue;
        };
        let (decls, talks) = anchors(&content, &ident);
        if !decls.is_empty() {
            if decls.len() > 1 {
                return Verdict::Ambiguous(format!(
                    "{why}: `{ident}` is declared more than once ({})",
                    decls
                        .iter()
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            let start = decls[0];
            let end = (start + height).min(total);
            return Verdict::Apply(Rewrite {
                path,
                start,
                end,
                why: format!(
                    "{why}: `{ident}` declared at {start} — {}",
                    first_line(&content, start)
                ),
            });
        }
        if !talks.is_empty() {
            if talks.len() > 1 {
                return Verdict::Ambiguous(format!(
                    "{why}: `{ident}` is mentioned on {} lines ({})",
                    talks.len(),
                    talks
                        .iter()
                        .take(6)
                        .map(usize::to_string)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            let start = talks[0];
            let end = (start + height).min(total);
            return Verdict::Apply(Rewrite {
                path,
                start,
                end,
                why: format!(
                    "{why}: `{ident}` occurs only at {start} — {}",
                    first_line(&content, start)
                ),
            });
        }
        tried.push(ident);
    }
    Verdict::Dead(format!(
        "{why}: none of [{}] occurs in {}",
        tried.join(", "),
        file.display()
    ))
}

// ---------------------------------------------------------------------------
// rewriting
// ---------------------------------------------------------------------------

/// Rewrite the `APPLY` rows right-to-left, so earlier offsets stay valid.
///
/// Each row replaces the citation's whole `path:start-end` token; a row whose
/// bytes no longer match is skipped rather than written over, which is what a
/// document edited between the scan and the write looks like.
fn apply(text: &str, hits: &[Hit]) -> (String, usize) {
    let mut rows: Vec<&Hit> = hits
        .iter()
        .filter(|h| matches!(h.verdict, Verdict::Apply(_)))
        .collect();
    rows.sort_by(|a, b| b.pos.cmp(&a.pos));
    let mut out = text.to_string();
    let mut count = 0;
    for hit in rows {
        let Verdict::Apply(r) = &hit.verdict else {
            continue;
        };
        let tail = numeric_tail_len(&out, hit.pos + hit.path_len);
        let Some(old) = out.get(hit.pos..hit.pos + hit.path_len + tail) else {
            continue;
        };
        if old != hit.old {
            continue;
        }
        let numbers = if r.end == r.start {
            format!("{}", r.start)
        } else {
            format!("{}-{}", r.start, r.end)
        };
        let replacement = format!("{}:{numbers}", r.path);
        let (Some(head), Some(tail_text)) = (out.get(..hit.pos), out.get(hit.pos + old.len()..))
        else {
            continue;
        };
        out = format!("{head}{replacement}{tail_text}");
        count += 1;
    }
    (out, count)
}

// ---------------------------------------------------------------------------
// run
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Summary {
    docs: usize,
    citations: usize,
    ok: usize,
    unverifiable: usize,
    apply: usize,
    ambiguous: usize,
    dead: usize,
    rewritten: usize,
}

impl Summary {
    fn residue(&self) -> usize {
        self.ambiguous + self.dead
    }

    fn line(&self) -> String {
        format!(
            "CITE-FIX: docs={} citations={} ok={} unverifiable={} applicable={} ambiguous={} dead={} rewritten={}",
            self.docs,
            self.citations,
            self.ok,
            self.unverifiable,
            self.apply,
            self.ambiguous,
            self.dead,
            self.rewritten
        )
    }
}

/// `cargo xtask cite-fix [--apply] [<doc> …]`, paths relative to the repository
/// root. With no documents it walks the ledger subject set — the same list
/// `cite-audit --ledger` audits.
pub fn run(args: &[String], workspace: &Path) -> ExitCode {
    let mut write = false;
    let mut docs: Vec<String> = Vec::new();
    for arg in args {
        match arg.as_str() {
            "--apply" => write = true,
            "--dry-run" => write = false,
            other => docs.push(other.to_string()),
        }
    }
    if docs.is_empty() {
        docs = cite_audit::ledger_subjects(workspace);
    }
    docs.sort();
    docs.dedup();

    let mut summary = Summary {
        docs: docs.len(),
        ..Summary::default()
    };
    let mut hits: Vec<Hit> = Vec::new();
    let mut unreadable = Vec::new();

    for doc in &docs {
        let path = workspace.join(doc);
        let Ok(text) = std::fs::read_to_string(&path) else {
            unreadable.push(format!("{doc}: unreadable"));
            continue;
        };
        for cite in cite_audit::extract_cites(&text) {
            let (verdict, preview) = judge(workspace, &text, &cite);
            hits.push(Hit {
                doc: doc.clone(),
                line: line_of(&text, cite.pos),
                old: written_cite(&text, &cite),
                pos: cite.pos,
                path_len: cite.file.len(),
                preview,
                verdict,
            });
        }
    }

    for hit in &hits {
        match &hit.verdict {
            Verdict::Ok => summary.ok += 1,
            Verdict::Unverifiable => summary.unverifiable += 1,
            Verdict::Apply(_) => summary.apply += 1,
            Verdict::Ambiguous(_) => summary.ambiguous += 1,
            Verdict::Dead(_) => summary.dead += 1,
        }
    }
    summary.citations = hits.len();

    for hit in hits.iter().filter(|h| !matches!(h.verdict, Verdict::Ok)) {
        println!("{}", hit.render());
    }
    for doc in &unreadable {
        println!("cite-fix [!!] {doc}");
    }

    if write {
        let mut touched = Vec::new();
        for doc in &docs {
            let rows: Vec<Hit> = hits
                .iter()
                .filter(|h| &h.doc == doc && matches!(h.verdict, Verdict::Apply(_)))
                .cloned()
                .collect();
            if rows.is_empty() {
                continue;
            }
            let path = workspace.join(doc);
            let Ok(text) = std::fs::read_to_string(&path) else {
                println!("cite-fix [!!]: {doc}: cannot re-read for rewrite");
                return ExitCode::FAILURE;
            };
            let (rewritten, count) = apply(&text, &rows);
            if count == 0 {
                continue;
            }
            if let Err(e) = std::fs::write(&path, &rewritten) {
                println!("cite-fix [!!]: {doc}: cannot write: {e}");
                return ExitCode::FAILURE;
            }
            summary.rewritten += count;
            touched.push(format!("{doc} ({count})"));
        }
        if touched.is_empty() {
            println!("cite-fix: nothing rewritten — no citation had a verifiable new anchor");
        } else {
            println!(
                "cite-fix: rewrote {} citation(s) in {}",
                summary.rewritten,
                touched.join(", ")
            );
        }
        if summary.ambiguous > 0 {
            println!(
                "cite-fix [!!]: {} citation(s) name a subject that occurs twice — decide the anchor, then re-run",
                summary.ambiguous
            );
        }
        if summary.dead > 0 {
            println!(
                "cite-fix [!!]: {} citation(s) have no reviewed destination — repoint or restate them by hand",
                summary.dead
            );
        }
    } else if summary.apply > 0 {
        println!(
            "cite-fix: dry run — {} citation(s) ready to rewrite; pass --apply",
            summary.apply
        );
    }

    println!("{}", summary.line());
    if write && (summary.residue() > 0 || !unreadable.is_empty()) {
        return ExitCode::FAILURE;
    }
    if !unreadable.is_empty() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Lab {
        root: PathBuf,
    }

    impl Lab {
        fn new(tag: &str) -> Lab {
            static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let root = std::env::temp_dir().join(format!(
                "kelson-xtask-citefix-{tag}-{}-{}",
                std::process::id(),
                SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            ));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            Lab { root }
        }

        fn write(&self, rel: &str, body: &str) -> PathBuf {
            let abs = self.root.join(rel);
            std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
            std::fs::write(&abs, body).unwrap();
            abs
        }

        fn doc(&self, body: &str) -> String {
            self.write("docs/LEDGER.md", body);
            "docs/LEDGER.md".to_string()
        }

        fn text(&self) -> String {
            std::fs::read_to_string(self.root.join("docs/LEDGER.md")).unwrap()
        }

        fn hits(&self, doc: &str) -> Vec<Hit> {
            let path = self.root.join(doc);
            let text = std::fs::read_to_string(&path).unwrap();
            cite_audit::extract_cites(&text)
                .iter()
                .map(|cite| {
                    let (verdict, preview) = judge(&self.root, &text, cite);
                    Hit {
                        doc: doc.to_string(),
                        line: line_of(&text, cite.pos),
                        old: written_cite(&text, cite),
                        pos: cite.pos,
                        path_len: cite.file.len(),
                        preview,
                        verdict,
                    }
                })
                .collect()
        }
    }

    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// The property that makes this tool worth having: a drifted anchor follows
    /// its subject to the declaration, and the numbers move with it.
    #[test]
    fn a_drifted_anchor_follows_its_subject() {
        let lab = Lab::new("drift");
        lab.write(
            "crates/x/src/lib.rs",
            "//! x\n// fill\n// fill\n// fill\npub fn prepare() {}\n",
        );
        let doc = lab.doc("the gate is `prepare` (`crates/x/src/lib.rs:1`).\n");
        let hits = lab.hits(&doc);
        let Verdict::Apply(r) = &hits[0].verdict else {
            panic!("expected a rewrite, got {:?}", hits[0].verdict);
        };
        assert_eq!((r.start, r.end), (5, 5));
        assert!(r.why.contains("declared at 5"), "{}", r.why);
        let (rewritten, count) = apply(&lab.text(), &hits);
        assert_eq!(count, 1);
        assert!(rewritten.contains("`crates/x/src/lib.rs:5`"), "{rewritten}");
    }

    /// A path that moved is taken from the reviewed table, never searched for,
    /// and the rewrite says which tree it lives in.
    #[test]
    fn a_moved_path_is_remapped_from_the_table() {
        let lab = Lab::new("remap");
        lab.write(
            "crates/adapters/src/database/postgres/tx.rs",
            "//! tx\npub fn commit_chain() {}\n",
        );
        let doc = lab.doc(
            "the chain is `commit_chain` (`adapters/eghil-persistence-postgres/src/tx.rs:1`).\n",
        );
        let hits = lab.hits(&doc);
        let Verdict::Apply(r) = &hits[0].verdict else {
            panic!("expected a rewrite, got {:?}", hits[0].verdict);
        };
        assert_eq!(
            r.path,
            "platform/eghil-platform/crates/adapters/src/database/postgres/tx.rs"
        );
        assert_eq!((r.start, r.end), (2, 2));
    }

    /// Two candidate declarations and one citation is a question, not a task:
    /// the tool reports it and writes nothing.
    #[test]
    fn a_subject_that_occurs_twice_is_not_guessed() {
        let lab = Lab::new("ambiguous");
        lab.write(
            "crates/x/src/lib.rs",
            "impl One {\n    fn prepare() {}\n}\nimpl Two {\n    fn prepare() {}\n}\n",
        );
        let doc = lab.doc("the gate is `prepare` (`crates/x/src/lib.rs:1`).\n");
        let hits = lab.hits(&doc);
        let Verdict::Ambiguous(why) = &hits[0].verdict else {
            panic!("expected ambiguity, got {:?}", hits[0].verdict);
        };
        assert!(why.contains("more than once"), "{why}");
        assert_eq!(apply(&lab.text(), &hits).1, 0, "ambiguity writes nothing");
    }

    /// A clause that names no code has nothing to move, and is not reported as
    /// a pass either.
    #[test]
    fn a_clause_with_no_symbol_is_left_alone() {
        let lab = Lab::new("silent");
        lab.write("crates/x/src/lib.rs", "pub fn prepare() {}\n");
        let doc = lab.doc("parsed from disk without recompiling — `crates/x/src/lib.rs:1`.\n");
        let hits = lab.hits(&doc);
        assert!(
            matches!(hits[0].verdict, Verdict::Unverifiable),
            "{:?}",
            hits[0].verdict
        );
    }

    /// A path the table does not name stays DEAD. This is the rule that keeps
    /// the tool from inventing an anchor for code that no longer exists.
    #[test]
    fn an_unmapped_missing_path_is_dead() {
        let lab = Lab::new("dead");
        lab.write("crates/x/src/lib.rs", "pub fn prepare() {}\n");
        let doc = lab.doc("the gate is `prepare` (`runtime/nowhere/src/lib.rs:4`).\n");
        let hits = lab.hits(&doc);
        let Verdict::Dead(why) = &hits[0].verdict else {
            panic!("expected DEAD, got {:?}", hits[0].verdict);
        };
        assert!(why.contains("no reviewed destination"), "{why}");
    }

    /// The nearest span is the subject: a citation three tokens into a row is
    /// about the token beside it, not the row's first symbol.
    #[test]
    fn the_nearest_token_is_the_subject() {
        let lab = Lab::new("nearest");
        lab.write(
            "crates/x/src/lib.rs",
            "//! x\n//! y\npub struct Far;\npub fn middle() {}\npub fn near() {}\n",
        );
        let doc = lab.doc("`Far` then `middle` then `near` (`crates/x/src/lib.rs:1`).\n");
        let hits = lab.hits(&doc);
        let Verdict::Apply(r) = &hits[0].verdict else {
            panic!("expected a rewrite, got {:?}", hits[0].verdict);
        };
        assert_eq!((r.start, r.end), (5, 5), "{}", r.why);
    }
}
