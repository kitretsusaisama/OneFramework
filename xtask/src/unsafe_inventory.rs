//! `conformance/unsafe-inventory.toml` — the reviewed allowlist behind
//! **SEC-002** / threat **T4** (ADR 0029).
//!
//! The gate row asks for "new unsafe locations only occur in reviewed
//! allowlisted crates", tested by a "static scan plus policy tests", with an
//! "unsafe inventory and approvals" as evidence. Both halves of that need a
//! machine-readable form, and neither existed when this module was written: no
//! crate carried `forbid(unsafe_code)`, there was no `[workspace.lints]`, and
//! the only record of why a given `unsafe` block is trustworthy was the
//! `// SAFETY:` comment next to it — which no tool reads and which is precisely
//! the kind of comment that stops being true.
//!
//! So the register is the allowlist and this scan is the check:
//!
//! * a crate that carries sites and has no entry is `UNSAFE-SITE-UNREVIEWED`;
//! * a live count that differs from the registered count **either way** is
//!   `UNSAFE-COUNT-DRIFT` (the entry is a ceiling: a shrink that is never
//!   re-frozen re-opens the budget the moment someone adds a site back);
//! * an entry with nothing left to account for is `UNSAFE-ENTRY-STALE`;
//! * a malformed, unsorted, mis-summed or reason-less register is
//!   `UNSAFE-REGISTER-SCHEMA`;
//! * the compiler backstop under the register — `[workspace.lints.rust]
//!   unsafe_code = "forbid"` (ADR 0029 §3) — is `UNSAFE-LINT-ROOT` when the root
//!   says anything else, and `UNSAFE-LINT-WIRING` when a member's manifest does
//!   not match its own sites.
//!
//! The wiring rule is what makes the backstop real rather than decorative.
//! `unsafe_code` inheritance is **opt-in per member** (`[lints] workspace =
//! true`), so a workspace that declares `forbid` and a member that never opts in
//! are both perfectly healthy to cargo and completely unguarded — which is the
//! state the register was written to close, now enforced by the same scan.
//!
//! Cargo also refuses to *load* a member that inherits `[workspace.lints]` and
//! overrides it (`cannot override `workspace.lints` in `lints``), so the four
//! site-carrying crates cannot say "forbid, except here": they step out of the
//! backstop by hand, declaring their own `unsafe_code = "allow"` and naming the
//! register entry that makes the exemption reviewable. The rule therefore reads
//! the wiring as a two-way match against the sites: no sites → must inherit and
//! must not declare; sites → must declare `allow` and must not inherit.
//!
//! `--write` re-freezes the *counts* and carries each crate's `review` text
//! forward verbatim, so growing the surface is a one-line diff in a reviewed
//! file and a *new* crate arrives with an empty `review`, which the schema rule
//! refuses until a human writes the reason. That is the "approvals" column of
//! the evidence the row demands.
//!
//! A site is the `unsafe` **token** in one of its five forms (`unsafe {`,
//! `unsafe fn`, `unsafe impl`, `unsafe trait`, `unsafe extern`), found only
//! after comments and literals have been blanked (see [`blank_rust_noise`]) —
//! otherwise this scan would count the prose that talks about unsafe code, and a
//! scan with false positives in it gets switched off rather than fixed.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use serde::Deserialize;

/// The register, relative to the workspace root.
pub const REGISTER_FILE: &str = "conformance/unsafe-inventory.toml";

/// The register's shape token, so a renamed field is a parse failure rather
/// than a silently empty allowlist.
pub const SCHEMA: &str = "eghil-unsafe-inventory/1";

/// Violation codes (ADR 0029 §1). Free-form literals, not gate prefixes: ADR
/// 0023 keeps the diagnostic namespace disjoint from `PREFIX-NNN`, and
/// `cargo xtask gates` holds that line.
pub const CODE_UNREVIEWED: &str = "UNSAFE-SITE-UNREVIEWED";
pub const CODE_DRIFT: &str = "UNSAFE-COUNT-DRIFT";
pub const CODE_STALE: &str = "UNSAFE-ENTRY-STALE";
pub const CODE_SCHEMA: &str = "UNSAFE-REGISTER-SCHEMA";
pub const CODE_LINT_ROOT: &str = "UNSAFE-LINT-ROOT";
pub const CODE_LINT_WIRING: &str = "UNSAFE-LINT-WIRING";

/// The level the root manifest must declare for the backstop to exist.
///
/// `forbid` and not `deny` because `deny` is a suggestion a source file can
/// walk back: `#![allow(unsafe_code)]` at the top of any crate silences it, and
/// the crate that needs the guard most is the one writing that line. `forbid`
/// cannot be downgraded by an attribute — cargo answers `error[E0453]:
/// allow(unsafe_code) incompatible with previous forbid`.
pub const FORBID: &str = "forbid";

/// The level a registered crate must declare for itself. It is the only level
/// that compiles against the sites the register has already reviewed; anything
/// else (or nothing at all) means the crate left the backstop without saying so.
pub const EXEMPT_LEVEL: &str = "allow";

/// One `unsafe` site: where it is, so a refusal can be read without opening
/// the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    /// Workspace-relative path with forward slashes.
    pub rel: String,
    /// 1-based line — preserved through blanking, so it is the real line.
    pub line: usize,
}

/// What the scan attributes a set of sites to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LiveCrate {
    /// The package name read from the owning member's manifest; empty when no
    /// workspace member owns the file at all.
    pub package: String,
    /// Sites in file-then-line order.
    pub sites: Vec<Site>,
}

/// One reviewed entry of the register.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub package: String,
    /// The member directory that owns the sites, e.g. `platform/eghil-sdk`.
    pub path: String,
    pub sites: usize,
    /// Why a reviewer accepted them. `--write` carries it forward untouched.
    #[serde(default)]
    pub review: String,
}

/// The whole register.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Register {
    pub schema: String,
    /// Derived: must equal the sum of the entries, checked not trusted.
    pub sites: usize,
    /// The `[[crate]]` tables.
    #[serde(rename = "crate", default)]
    pub entries: Vec<Entry>,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

/// The end index (exclusive) of a string / byte / char / raw literal whose
/// first character is at `start`, or `None` when `start` opens nothing.
///
/// Handles `"…"`, `b"…"`, `c"…"`, `r"…"`, `br#"…"#`, `r#"…"#` and the char forms
/// `'a'`, `b'a'`, `'\n'`, `'\u{1F600}'`. A lone `'` that does not close a char
/// literal is a lifetime, and must stay in the text — blanking `'a` would erase
/// the lifetime from `fn f<'a>(x: &'a T)` and change nothing about the answer,
/// but a scanner that corrupts its input is a scanner nobody trusts.
fn literal_end(c: &[char], start: usize) -> Option<usize> {
    let at = |i: usize| c.get(i).copied();
    let mut i = start;
    let first = at(i)?;
    if i > 0 && is_word(at(i - 1).unwrap_or(' ')) {
        // `core"` / `b_r`: the prefix letter is part of an identifier.
        return None;
    }
    let mut raw = false;
    let mut prefixed = false;
    match first {
        'b' | 'c' => {
            prefixed = true;
            i += 1;
            if at(i) == Some('r') {
                raw = true;
                i += 1;
            }
        }
        'r' => {
            raw = true;
            i += 1;
        }
        '"' => {}
        '\'' => return char_literal_end(c, start),
        _ => return None,
    }
    let mut hashes = 0usize;
    if raw {
        while at(i) == Some('#') {
            hashes += 1;
            i += 1;
        }
    }
    if at(i) != Some('"') {
        if prefixed && at(i) == Some('\'') {
            return char_literal_end(c, i);
        }
        return None;
    }
    i += 1;
    if raw {
        // A raw string ends at `"` followed by exactly `hashes` `#`.
        while i < c.len() {
            if at(i) == Some('"') {
                let closes = (0..hashes).all(|k| at(i + 1 + k) == Some('#'));
                let free = at(i + 1 + hashes) != Some('#');
                if closes && free {
                    return Some(i + 1 + hashes);
                }
            }
            i += 1;
        }
        return None;
    }
    loop {
        match at(i)? {
            '"' => return Some(i + 1),
            // `\` escapes the next char, including a line continuation.
            '\\' => i += 2,
            _ => i += 1,
        }
    }
}

/// The end of a char literal starting at `start` (which must be `'`), or `None`
/// when the quote opens a lifetime instead.
fn char_literal_end(c: &[char], start: usize) -> Option<usize> {
    let at = |i: usize| c.get(i).copied();
    if at(start) != Some('\'') {
        return None;
    }
    let mut i = start + 1;
    if at(i) == Some('\\') {
        i += 1;
        if at(i) == Some('u') {
            i += 1;
            if at(i) != Some('{') {
                return None;
            }
            while i < c.len() && at(i) != Some('}') {
                i += 1;
            }
        }
        i += 1;
    } else {
        i += 1;
    }
    if at(i) == Some('\'') {
        Some(i + 1)
    } else {
        None
    }
}

/// Blank every comment and literal, replacing each blanked character with a
/// space **except newlines, which are kept** so the caller's line numbers stay
/// true.
///
/// Rust block comments nest (`/* /* */ */`), so depth is tracked rather than
/// scanning for the first `*/`. An unterminated comment or literal blanks to end
/// of file — which is exactly what the compiler reads it as, so the scanner and
/// `rustc` cannot disagree about a broken file.
pub(crate) fn blank_rust_noise(src: &str) -> String {
    let c: Vec<char> = src.chars().collect();
    let mut out: Vec<char> = Vec::with_capacity(c.len());
    let mut i = 0usize;
    while i < c.len() {
        let ch = c[i];
        if ch == '/' && c.get(i + 1) == Some(&'/') {
            while i < c.len() && c[i] != '\n' {
                out.push(' ');
                i += 1;
            }
            continue;
        }
        if ch == '/' && c.get(i + 1) == Some(&'*') {
            let mut depth = 0usize;
            while i < c.len() {
                if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                    depth += 1;
                    out.extend([' ', ' ']);
                    i += 2;
                } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    out.extend([' ', ' ']);
                    i += 2;
                } else if c[i] == '\n' {
                    out.push('\n');
                    i += 1;
                } else {
                    out.push(' ');
                    i += 1;
                }
                if depth == 0 {
                    break;
                }
            }
            continue;
        }
        if matches!(ch, '"' | '\'' | 'r' | 'b' | 'c') {
            if let Some(end) = literal_end(&c, i) {
                for k in i..end {
                    out.push(if c[k] == '\n' { '\n' } else { ' ' });
                }
                i = end;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out.into_iter().collect()
}

/// Every `unsafe` site in one source file, as 1-based lines.
pub(crate) fn unsafe_lines(src: &str) -> Vec<usize> {
    let blanked = blank_rust_noise(src);
    let c: Vec<char> = blanked.chars().collect();
    let needle: Vec<char> = "unsafe".chars().collect();
    let mut lines = Vec::new();
    let mut i = 0usize;
    while i < c.len() {
        if c[i] != 'u' {
            i += 1;
            continue;
        }
        let boundary_before = i == 0 || !is_word(c[i - 1]);
        let held = c.len() >= i + needle.len() && c[i..i + needle.len()] == needle[..];
        let boundary_after = c.get(i + needle.len()).map_or(true, |n| !is_word(*n));
        if !(boundary_before && held && boundary_after) {
            i += 1;
            continue;
        }
        // What follows decides whether this is a site at all: `unsafe` naming a
        // lint (`unsafe_code`), a function (`is_unsafe`) or a path segment is
        // prose about unsafe code, not any.
        let mut j = i + needle.len();
        while c.get(j) == Some(&' ') || c.get(j) == Some(&'\t') || c.get(j) == Some(&'\r') {
            j += 1;
        }
        if c.get(j) == Some(&'\n') {
            j += 1;
            while c.get(j).is_some_and(|d| is_space(*d)) {
                j += 1;
            }
        }
        let block = c.get(j) == Some(&'{');
        let decl = ["fn", "impl", "trait", "extern"]
            .iter()
            .any(|kw| word_at(&c, j, kw));
        if block || decl {
            lines.push(1 + c[..i].iter().filter(|d| **d == '\n').count());
        }
        i += needle.len();
    }
    lines
}

fn word_at(c: &[char], at: usize, word: &str) -> bool {
    let w: Vec<char> = word.chars().collect();
    if c.len() < at + w.len() || c[at..at + w.len()] != w[..] {
        return false;
    }
    let before_ok = at == 0 || !is_word(c[at - 1]);
    let after_ok = c.get(at + w.len()).map_or(true, |n| !is_word(*n));
    before_ok && after_ok
}

/// Workspace members as `(directory, package name)`, sorted by directory.
pub fn members(root: &Path) -> Result<Vec<(String, String)>, String> {
    let raw = std::fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| format!("{}: Cargo.toml: {e}", root.display()))?;
    let list = eghil_analyzer::parse_members(&raw).map_err(|e| format!("Cargo.toml: {e}"))?;
    let mut out = Vec::new();
    for member in list {
        let path = root.join(&member).join("Cargo.toml");
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let value: toml::Value = text
            .parse()
            .map_err(|e| format!("{member}: manifest parse: {e}"))?;
        let package = value
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
            .ok_or_else(|| format!("{member}: no package name"))?
            .to_string();
        out.push((member.replace('\\', "/"), package));
    }
    out.sort();
    Ok(out)
}

/// The member that owns `rel` — the longest member directory that is a path
/// prefix of it, so `platform/eghil-sdk` cannot collect a file belonging to a
/// nested member and a file no member owns keys itself. A site outside every
/// member is exactly the kind of site a register can miss.
fn owner(members: &[(String, String)], rel: &str) -> (String, String) {
    let mut best: Option<(&String, &String)> = None;
    for (dir, package) in members {
        if rel == dir.as_str() || rel.starts_with(&format!("{dir}/")) {
            if best.is_none_or(|(b, _)| dir.len() > b.len()) {
                best = Some((dir, package));
            }
        }
    }
    match best {
        Some((dir, package)) => (dir.clone(), package.clone()),
        None => (rel.to_string(), String::new()),
    }
}

/// Scan the tree: every `.rs` file the workspace's own tree walker returns,
/// grouped by the member that owns it.
pub fn scan(root: &Path) -> Result<BTreeMap<String, LiveCrate>, String> {
    let members = members(root)?;
    let mut files = Vec::new();
    crate::collect_rs_files(root, &mut files);
    files.sort();
    let mut live: BTreeMap<String, LiveCrate> = BTreeMap::new();
    for file in files {
        let rel = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        let Ok(src) = std::fs::read_to_string(&file) else {
            continue;
        };
        for line in unsafe_lines(&src) {
            let (dir, package) = owner(&members, &rel);
            let entry = live.entry(dir).or_default();
            entry.package = package;
            entry.sites.push(Site {
                rel: rel.clone(),
                line,
            });
        }
    }
    Ok(live)
}

/// Read and parse the register. An absent register is not an empty allowlist —
/// it is the first violation, because every site in the tree would otherwise
/// report as unreviewed one crate at a time.
pub fn load(root: &Path) -> Result<Register, String> {
    let path = root.join(REGISTER_FILE);
    let raw = std::fs::read_to_string(&path)
        .map_err(|e| format!("{CODE_SCHEMA}: {}: {e}", path.display()))?;
    toml::from_str(&raw).map_err(|e| format!("{CODE_SCHEMA}: {}: {e}", path.display()))
}

/// Compare the live scan with the register. Every rule of ADR 0029 §1.
pub fn diff(live: &BTreeMap<String, LiveCrate>, reg: &Register) -> Vec<String> {
    let mut out = Vec::new();
    if reg.schema != SCHEMA {
        out.push(format!(
            "{CODE_SCHEMA}: {} carries schema {:?}, this scanner reads {SCHEMA:?}",
            REGISTER_FILE, reg.schema
        ));
    }
    for pair in reg.entries.windows(2) {
        if pair[0].package >= pair[1].package {
            out.push(format!(
                "{CODE_SCHEMA}: entries must be sorted by package and unique — {:?} precedes {:?}",
                pair[0].package, pair[1].package
            ));
        }
    }
    let sum: usize = reg.entries.iter().map(|e| e.sites).sum();
    if sum != reg.sites {
        out.push(format!(
            "{CODE_SCHEMA}: {} declares {} site(s) in total but its entries account for {sum}",
            REGISTER_FILE, reg.sites
        ));
    }
    for entry in &reg.entries {
        if entry.review.trim().is_empty() {
            out.push(format!(
                "{CODE_SCHEMA}: crate {:?} is allowlisted with no `review` reason — \
                 `--write` freezes the count, a person writes the justification",
                entry.package
            ));
        }
        if !live.contains_key(entry.path.as_str()) {
            out.push(format!(
                "{CODE_STALE}: entry for {:?} ({}) registers {} site(s) and the scan found \
                 none at that path — it is either a moved or a cleaned-up crate, and a stale \
                 ceiling is spendable budget: re-freeze with `cargo xtask unsafe-inventory \
                 --write`",
                entry.package, entry.path, entry.sites
            ));
        }
    }
    for (dir, live_crate) in live {
        match reg.entries.iter().find(|e| &e.path == dir) {
            None => {
                let shown: Vec<String> = live_crate
                    .sites
                    .iter()
                    .take(3)
                    .map(|s| format!("{}:{}", s.rel, s.line))
                    .collect();
                let more = live_crate.sites.len().saturating_sub(3);
                let where_ = if more == 0 {
                    shown.join(", ")
                } else {
                    format!("{}, +{more} more", shown.join(", "))
                };
                out.push(format!(
                    "{CODE_UNREVIEWED}: {count} site(s) in {owner} are not on {REGISTER_FILE} \
                     ({where_}) — add a reviewed entry with a reason, or remove the unsafe \
                     (ADR 0029 §1)",
                    count = live_crate.sites.len(),
                    owner = package_of(dir, live_crate),
                ));
            }
            Some(entry) if entry.sites != live_crate.sites.len() => {
                let direction = if live_crate.sites.len() > entry.sites {
                    "grew"
                } else {
                    "shrank — the ceiling must come down too, or the removed budget is spendable again"
                };
                out.push(format!(
                    "{CODE_DRIFT}: {} site(s) live in {}, the register froze {} — the surface \
                     {}; run `cargo xtask unsafe-inventory --write` and review the diff",
                    live_crate.sites.len(),
                    package_of(dir, live_crate),
                    entry.sites,
                    direction
                ));
            }
            Some(_) => {}
        }
    }
    out
}

/// The `unsafe_code` level a lints-shaped table declares, in either spelling
/// cargo accepts: the string form `unsafe_code = "forbid"`, and the table form
/// carrying `level` (written inline as `{ level = "forbid", priority = 1 }` or as
/// its own `[lints.rust.unsafe_code]` section). `None` means the key is absent,
/// which for the root is "no backstop" and for a member is "no exemption".
fn declared_lint(table: Option<&toml::Value>, key: &str) -> Option<String> {
    let value = table?.get(key)?;
    match value {
        toml::Value::String(level) => Some(level.clone()),
        other => other
            .get("level")
            .and_then(toml::Value::as_str)
            .map(str::to_string),
    }
}

/// One member's share of the backstop, as its own manifest declares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberLint {
    /// The package name, so a refusal names the crate a person owns.
    pub package: String,
    /// `[lints] workspace = true` — the opt-in that puts the member under the
    /// workspace `forbid`. Absent means the member is unguarded, not protected.
    pub inherits: bool,
    /// The member's own `unsafe_code` level, if it declares one.
    pub declared: Option<String>,
}

/// The root's `[workspace.lints.rust] unsafe_code` level, or `None` when the root
/// declares none.
pub fn root_lint_level(root: &Path) -> Result<Option<String>, String> {
    let path = root.join("Cargo.toml");
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let value: toml::Value = raw.parse().map_err(|e| format!("Cargo.toml: {e}"))?;
    Ok(declared_lint(
        value
            .get("workspace")
            .and_then(|w| w.get("lints"))
            .and_then(|l| l.get("rust")),
        "unsafe_code",
    ))
}

/// Every member's lint wiring, keyed by member directory.
pub fn member_lints(root: &Path) -> Result<BTreeMap<String, MemberLint>, String> {
    let mut out = BTreeMap::new();
    for (dir, package) in members(root)? {
        let path = root.join(&dir).join("Cargo.toml");
        let raw = std::fs::read_to_string(&path)
            .map_err(|e| format!("{CODE_LINT_WIRING}: {dir}: {}: {e}", path.display()))?;
        let value: toml::Value = raw
            .parse()
            .map_err(|e| format!("{CODE_LINT_WIRING}: {dir}: manifest parse: {e}"))?;
        let lints = value.get("lints");
        out.insert(
            dir,
            MemberLint {
                package,
                inherits: lints
                    .and_then(|l| l.get("workspace"))
                    .and_then(toml::Value::as_bool)
                    .unwrap_or(false),
                declared: declared_lint(lints.and_then(|l| l.get("rust")), "unsafe_code"),
            },
        );
    }
    Ok(out)
}

/// The backstop as the tree actually has it, so a refusal is readable and the
/// evidence row can quote the numbers it was reached from.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Backstop {
    /// What the root declares; `None` is the no-backstop case.
    pub root_level: Option<String>,
    pub members: usize,
    /// Members that inherit the workspace `forbid`.
    pub inherited: usize,
    /// Members that declare their own `unsafe_code` instead of inheriting.
    pub exempt: usize,
}

/// The wiring rule (ADR 0029 §3): a member's manifest must match the sites the
/// scan found in it, in both directions.
///
/// A site-free member must inherit, because inheritance is opt-in and an unwired
/// member is exactly the hole the register was written to close. A member that
/// carries sites must *not* inherit: it has to declare its own
/// `unsafe_code = "allow"`, which is the shape cargo allows (it refuses a member
/// that inherits and overrides) and the shape that makes the exemption visible in
/// the manifest the register entry points at.
pub fn check_wiring(root: &Path, live: &BTreeMap<String, LiveCrate>) -> (Backstop, Vec<String>) {
    let mut out = Vec::new();
    let root_level = match root_lint_level(root) {
        Ok(level) => level,
        Err(e) => return (Backstop::default(), vec![format!("{CODE_LINT_ROOT}: {e}")]),
    };
    if root_level.as_deref() != Some(FORBID) {
        out.push(match &root_level {
            None => format!(
                "{CODE_LINT_ROOT}: Cargo.toml declares no `[workspace.lints.rust] unsafe_code`, \
                 so nothing in the tree is refused by the compiler — only by this scan. Add \
                 `unsafe_code = \"{FORBID}\"` (ADR 0029 §3)"
            ),
            Some(found) => format!(
                "{CODE_LINT_ROOT}: Cargo.toml declares `{found:?}`, not `{FORBID:?}` — a weaker \
                 level is a suggestion a source file can walk back with one attribute, while \
                 `forbid` answers E0453 instead (ADR 0029 §3)"
            ),
        });
    }
    let lints = match member_lints(root) {
        Ok(lints) => lints,
        Err(e) => {
            out.push(e);
            return (
                Backstop {
                    root_level,
                    ..Default::default()
                },
                out,
            );
        }
    };
    let mut backstop = Backstop {
        root_level,
        members: lints.len(),
        ..Default::default()
    };
    for (dir, member) in &lints {
        if member.inherits {
            backstop.inherited += 1;
        }
        if member.declared.is_some() && !member.inherits {
            backstop.exempt += 1;
        }
        let sites = live.get(dir.as_str()).map_or(0, |c| c.sites.len());
        let who = format!("{dir} ({})", member.package);
        if sites == 0 {
            // One finding per manifest, not two: a local declaration is already
            // the more specific way of not inheriting, so it subsumes the gap.
            if member.declared.is_some() {
                out.push(format!(
                    "{CODE_LINT_WIRING}: {who} declares its own `unsafe_code = {:?}` while \
                     carrying no site: a crate the backstop covers for free has stepped out of \
                     it. Inherit instead and drop the local declaration",
                    member.declared.as_deref().unwrap_or_default()
                ));
            } else if !member.inherits {
                out.push(format!(
                    "{CODE_LINT_WIRING}: {who} carries no `unsafe` site and does not inherit the \
                     workspace `{FORBID}` — add `[lints]` / `workspace = true` to its manifest. \
                     Inheritance is opt-in, so a root that declares `forbid` guards only the \
                     members that ask for it (ADR 0029 §3)"
                ));
            }
            continue;
        }
        if member.inherits && member.declared.is_some() {
            out.push(format!(
                "{CODE_LINT_WIRING}: {who} sets `workspace = true` *and* declares its own \
                 `unsafe_code`: cargo refuses to load such a manifest (`cannot override \
                 `workspace.lints` in `lints``). Keep the declaration, remove the inheritance"
            ));
        } else if member.inherits {
            out.push(format!(
                "{CODE_LINT_WIRING}: {who} carries {sites} `unsafe` site(s) under the inherited \
                 `{FORBID}` and cannot compile. The exemption has to be spelled out as \
                 `[lints.rust] unsafe_code = \"{EXEMPT_LEVEL}\"` with no `workspace = true`, \
                 because cargo will not load inherit-plus-override (ADR 0029 §3)"
            ));
        } else if member.declared.as_deref() != Some(EXEMPT_LEVEL) {
            out.push(format!(
                "{CODE_LINT_WIRING}: {who} carries {sites} `unsafe` site(s) and its exemption is \
                 {} — expected `[lints.rust] unsafe_code = \"{EXEMPT_LEVEL}\"`. Anything else \
                 leaves the backstop without saying so: a member with no lint table at all \
                 inherits nothing and guards nothing, and a stricter level simply fails to \
                 build. Pair the declaration with an entry on {REGISTER_FILE}",
                match &member.declared {
                    Some(level) => format!("`{level:?}`"),
                    None => "nothing declared".to_string(),
                }
            ));
        }
    }
    (backstop, out)
}

/// Escape the one string the register carries that a person writes.
fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' | '\t' => out.push(' '),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Render the register. Deterministic: the entries are sorted by package (which
/// is also what the schema rule demands, so the generator cannot emit a file its
/// own checker refuses), the header is fixed text, and the counts come from the
/// scan rather than from the previous file.
pub fn render(live: &BTreeMap<String, LiveCrate>, prior: Option<&Register>) -> String {
    let total: usize = live.values().map(|c| c.sites.len()).sum();
    let mut out = String::from(
        "# conformance/unsafe-inventory.toml — the SEC-002 / threat-T4 reviewed\n\
         # allowlist (ADR 0029 §1). GENERATED counts: `cargo xtask unsafe-inventory\n\
         # --write`; `cargo xtask unsafe-inventory` refuses drift in either direction.\n\
         # `review` is authored, never generated: `--write` carries it forward and\n\
         # leaves a new crate's reason empty, which the schema rule refuses until a\n\
         # person writes why the sites there are trustworthy.\n\
         #\n\
         # No entry is not \"nothing to review\": a crate that gains `unsafe` and is\n\
         # absent here fails the gate at the commit that added it. Under the register sits\n\
         # the compiler backstop — [workspace.lints.rust] unsafe_code = \"forbid\" (ADR 0029\n\
         # §3) — which the crates listed below step out of by hand, member by member, and\n\
         # which this same scan checks against the sites it found.\n\n",
    );
    out.push_str(&format!("schema = {}\nsites = {total}\n\n", quote(SCHEMA)));
    let mut rows: Vec<(&String, &LiveCrate)> = live.iter().collect();
    rows.sort_by(|a, b| {
        package_of(a.0, a.1)
            .cmp(&package_of(b.0, b.1))
            .then_with(|| a.0.cmp(b.0))
    });
    for (dir, live_crate) in rows {
        let review = prior
            .and_then(|r| r.entries.iter().find(|e| &e.path == dir))
            .map(|e| e.review.as_str())
            .unwrap_or_default();
        out.push_str(&format!(
            "[[crate]]\npackage = {}\npath = {}\nsites = {}\nreview = {}\n\n",
            quote(&package_of(dir, live_crate)),
            quote(dir),
            live_crate.sites.len(),
            quote(review),
        ));
    }
    out
}

/// The package an entry is filed under: the member's own name, or the keying
/// path when no member owns the file (a site outside the workspace has no
/// package to hide behind).
fn package_of(dir: &str, live: &LiveCrate) -> String {
    if live.package.is_empty() {
        dir.to_string()
    } else {
        live.package.clone()
    }
}

/// One crate: what the scan found there and what the register claims.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub path: String,
    pub package: String,
    pub live: usize,
    /// `None` when no entry covers this crate — which is the `UNREVIEWED` case,
    /// reported rather than hidden here.
    pub registered: Option<usize>,
    pub review: Option<String>,
}

/// The whole check: the verdict plus the numbers it was reached from, so the
/// CLI and the scoreboard read one pass instead of re-scanning and hoping the
/// two agree.
pub struct Report {
    pub violations: Vec<String>,
    pub sites: usize,
    pub crates: Vec<Row>,
    /// The compiler backstop as the tree has it, wired or not (ADR 0029 §3).
    pub backstop: Backstop,
}

pub fn check(root: &Path) -> Report {
    let live = match scan(root) {
        Ok(live) => live,
        Err(e) => {
            return Report {
                violations: vec![e],
                sites: 0,
                crates: Vec::new(),
                backstop: Backstop::default(),
            }
        }
    };
    let sites: usize = live.values().map(|c| c.sites.len()).sum();
    let rows = |reg: Option<&Register>| {
        live.iter()
            .map(|(dir, c)| Row {
                path: dir.clone(),
                package: package_of(dir, c),
                live: c.sites.len(),
                registered: reg
                    .and_then(|r| r.entries.iter().find(|e| &e.path == dir))
                    .map(|e| e.sites),
                review: reg
                    .and_then(|r| r.entries.iter().find(|e| &e.path == dir))
                    .map(|e| e.review.clone()),
            })
            .collect::<Vec<_>>()
    };
    match load(root) {
        Ok(reg) => {
            let (backstop, wiring) = check_wiring(root, &live);
            let mut violations = diff(&live, &reg);
            violations.extend(wiring);
            Report {
                violations,
                sites,
                crates: rows(Some(&reg)),
                backstop,
            }
        }
        // A register that cannot be read is the blocking finding: every count
        // below it is unattributable, so the pass reports that one refusal and
        // still measures the backstop for the numbers.
        Err(e) => {
            let (backstop, _) = check_wiring(root, &live);
            Report {
                violations: vec![format!(
                    "{CODE_SCHEMA}: {sites} site(s) over {} crate(s) are waiting for a register \
                     that can be read — {e}",
                    live.len()
                )],
                sites,
                crates: rows(None),
                backstop,
            }
        }
    }
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let write = args.iter().any(|a| a == "--write");
    let as_json = args.iter().any(|a| a == "--json");
    for flag in args {
        if flag.starts_with('-') && flag != "--write" && flag != "--json" {
            println!("unsafe-inventory [!!] unknown flag {flag}");
            println!("usage: cargo xtask unsafe-inventory [--write|--json]");
            return ExitCode::FAILURE;
        }
    }

    if write {
        let live = match scan(root) {
            Ok(live) => live,
            Err(e) => {
                println!("unsafe-inventory [!!] {e}");
                return ExitCode::FAILURE;
            }
        };
        let sites: usize = live.values().map(|c| c.sites.len()).sum();
        let prior = load(root).ok();
        let text = render(&live, prior.as_ref());
        if let Err(e) = std::fs::write(root.join(REGISTER_FILE), &text) {
            println!("unsafe-inventory [!!] {REGISTER_FILE}: {e}");
            return ExitCode::FAILURE;
        }
        println!(
            "unsafe-inventory: wrote {REGISTER_FILE} — {sites} site(s) over {} crate(s), \
             `review` reasons carried forward",
            live.len()
        );
        return ExitCode::SUCCESS;
    }

    let report = check(root);
    for violation in &report.violations {
        println!("unsafe-inventory [!!] {violation}");
    }
    if as_json {
        let rows: Vec<serde_json::Value> = report
            .crates
            .iter()
            .map(|r| {
                serde_json::json!({
                    "path": r.path,
                    "package": r.package,
                    "sites": r.live,
                    "registered": r.registered,
                    "review": r.review,
                })
            })
            .collect();
        println!(
            "{}",
            serde_json::json!({
                "schema": SCHEMA,
                "register": REGISTER_FILE,
                "sites": report.sites,
                "crates": rows,
                "backstop": {
                    "root_level": report.backstop.root_level,
                    "members": report.backstop.members,
                    "inherited": report.backstop.inherited,
                    "exempt": report.backstop.exempt,
                },
                "violations": report.violations,
            })
        );
    } else if report.violations.is_empty() {
        println!(
            "unsafe-inventory: clean — {} unsafe site(s) over {} crate(s), every one on \
             {REGISTER_FILE} (SEC-002 / T4, ADR 0029)",
            report.sites,
            report.crates.len(),
        );
        for row in &report.crates {
            println!("  {:2}  {:<24} {}", row.live, row.package, row.path);
        }
        println!(
            "  backstop: root `{}` inherited by {} of {} member(s), {} exempt (ADR 0029 §3)",
            report.backstop.root_level.as_deref().unwrap_or("(none)"),
            report.backstop.inherited,
            report.backstop.members,
            report.backstop.exempt,
        );
    } else {
        println!(
            "unsafe-inventory: {} violation(s) over {} site(s) in {} crate(s)",
            report.violations.len(),
            report.sites,
            report.crates.len(),
        );
    }
    if report.violations.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway workspace: one root manifest listing the members given, and
    /// the files as `(rel, content)` pairs.
    fn fixture(tag: &str, members: &[&str], files: &[(&str, &str)]) -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "eghil-unsafe-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let list = members
            .iter()
            .map(|m| format!("\"{m}\""))
            .collect::<Vec<_>>()
            .join(", ");
        std::fs::write(
            dir.join("Cargo.toml"),
            format!("[workspace]\nmembers = [{list}]\n"),
        )
        .unwrap();
        for member in members {
            let path = dir.join(member).join("Cargo.toml");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let package = member.rsplit('/').next().unwrap().replace('-', "_");
            std::fs::write(
                path,
                format!("[package]\nname = \"{package}\"\nversion = \"0.1.0\"\n"),
            )
            .unwrap();
        }
        for (rel, content) in files {
            let path = dir.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        dir
    }

    /// Add the backstop wiring to a [`fixture`]: the root declares `level`
    /// (`None` = nothing), and each member gets the lint table named by `shape`.
    ///
    /// The four shapes worth a name:
    /// * `"inherit"` — `[lints] workspace = true`, the opt-in;
    /// * `"allow"` — the manual exemption a registered crate declares;
    /// * `"both"` — both tables, the manifest cargo refuses to load;
    /// * `"none"` — no lint table at all, the silent opt-out.
    fn wired(dir: &std::path::Path, level: Option<&str>, members: &[(&str, &str)]) {
        if let Some(level) = level {
            let raw = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
            std::fs::write(
                dir.join("Cargo.toml"),
                format!("{raw}\n[workspace.lints.rust]\nunsafe_code = \"{level}\"\n"),
            )
            .unwrap();
        }
        for (member, shape) in members {
            let table = match *shape {
                "inherit" => "[lints]\nworkspace = true\n".to_string(),
                "allow" => "[lints.rust]\nunsafe_code = \"allow\"\n".to_string(),
                "deny" => "[lints.rust]\nunsafe_code = \"deny\"\n".to_string(),
                "both" => {
                    "[lints]\nworkspace = true\n[lints.rust]\nunsafe_code = \"allow\"\n".to_string()
                }
                "none" => String::new(),
                other => panic!("unknown wiring shape {other:?}"),
            };
            let path = dir.join(member).join("Cargo.toml");
            let raw = std::fs::read_to_string(&path).unwrap();
            std::fs::write(&path, format!("{raw}\n{table}")).unwrap();
        }
    }

    /// Write a register that describes `(path, package, sites)` honestly.
    fn register(root: &std::path::Path, crates: &[(&str, &str, usize)]) {
        std::fs::create_dir_all(root.join("conformance")).unwrap();
        let sites: usize = crates.iter().map(|(_, _, sites)| sites).sum();
        let mut text = format!("schema = \"{SCHEMA}\"\nsites = {sites}\n");
        for (path, package, sites) in crates {
            text.push_str(&format!(
                "\n[[crate]]\npackage = \"{package}\"\npath = \"{path}\"\nsites = {sites}\n\
                 review = \"ADR 0029 §1 - the reason a person writes\"\n"
            ));
        }
        std::fs::write(root.join(REGISTER_FILE), text).unwrap();
    }

    // ------------------------------------------------------- the blanker

    #[test]
    fn blanking_keeps_line_numbers_and_drops_prose() {
        let src = "// unsafe in a comment\nlet x = 1;\n/// unsafe in a doc\nlet y = \"unsafe\";\n";
        let blanked = blank_rust_noise(src);
        assert!(!blanked.contains("unsafe"), "{blanked}");
        assert_eq!(
            blanked.chars().filter(|c| *c == '\n').count(),
            src.chars().filter(|c| *c == '\n').count(),
            "every newline survives, or a violation names the wrong line"
        );
    }

    #[test]
    fn block_comments_nest_the_way_rust_reads_them() {
        let src = "/* outer /* unsafe inner */ still noise */\nunsafe {}\n";
        let lines = unsafe_lines(src);
        assert_eq!(lines, vec![2], "the nested comment is one comment: {src}");
    }

    #[test]
    fn raw_byte_strings_and_escapes_do_not_leak_a_site() {
        let src = "let a = br#\"unsafe\"#;\nlet b = r##\"unsafe\"##;\nlet c = '\\'';\nunsafe {}\n";
        assert_eq!(unsafe_lines(src), vec![4]);
    }

    #[test]
    fn a_lifetime_is_not_a_string_delimiter() {
        let src = "fn f<'a>(x: &'a str) -> &'a str {\nunsafe { x }\n}\n";
        assert_eq!(unsafe_lines(src), vec![2]);
    }

    #[test]
    fn only_the_five_site_forms_count() {
        let cases = [
            ("unsafe {}", 1),
            ("unsafe fn go() {}", 1),
            ("unsafe impl Send for T {}", 1),
            ("unsafe trait Marker {}", 1),
            ("unsafe extern \"C\" {}", 1),
            ("let safe_code = 1;", 0),
            ("#![allow(unsafe_code)]", 0),
            ("fn is_unsafe(x: u8) {}", 0),
            ("// unsafe", 0),
            ("let s = \"unsafe\";", 0),
            ("let t = unsafe_thing;", 0),
        ];
        for (src, want) in cases {
            let got = unsafe_lines(&format!("{src}\n")).len();
            assert_eq!(got, want, "{src:?} scored {got}");
        }
    }

    // ---------------------------------------------------------- the gate

    #[test]
    fn an_unreviewed_crate_is_refused_by_name_not_by_count() {
        let root = fixture(
            "unreviewed",
            &["platform/eghil-new"],
            &[("platform/eghil-new/src/lib.rs", "unsafe fn go() {}\n")],
        );
        std::fs::create_dir_all(root.join("conformance")).unwrap();
        std::fs::write(
            root.join(REGISTER_FILE),
            format!("schema = \"{SCHEMA}\"\nsites = 0\n"),
        )
        .unwrap();
        let live = scan(&root).unwrap();
        let v = diff(&live, &load(&root).unwrap());
        assert_eq!(v.len(), 1, "{v:?}");
        assert!(v[0].starts_with(CODE_UNREVIEWED), "{}", v[0]);
        assert!(v[0].contains("eghil_new"), "the package is named: {}", v[0]);
        assert!(v[0].contains("platform/eghil-new/src/lib.rs:1"));
    }

    #[test]
    fn drift_counts_in_both_directions_because_the_entry_is_a_ceiling() {
        let root = fixture(
            "drift",
            &["platform/eghil-core"],
            &[("platform/eghil-core/src/lib.rs", "unsafe {}\nunsafe {}\n")],
        );
        std::fs::create_dir_all(root.join("conformance")).unwrap();
        for (frozen, want) in [(1usize, "grew"), (9usize, "shrank")] {
            std::fs::write(
                root.join(REGISTER_FILE),
                format!(
                    "schema = \"{SCHEMA}\"\nsites = {frozen}\n\n[[crate]]\npackage = \
                     \"eghil_core\"\npath = \"platform/eghil-core\"\nsites = {frozen}\nreview = \
                     \"ADR 0029 §1 - zeroing secrets with write_volatile\"\n\n"
                ),
            )
            .unwrap();
            let live = scan(&root).unwrap();
            let v = diff(&live, &load(&root).unwrap());
            assert_eq!(v.len(), 1, "{frozen} frozen against 2 live: {v:?}");
            assert!(v[0].starts_with(CODE_DRIFT), "{}", v[0]);
            assert!(v[0].contains(want), "{} must say it {want}", v[0]);
        }
    }

    #[test]
    fn an_entry_nothing_fills_is_stale() {
        let root = fixture("stale", &["platform/eghil-core"], &[]);
        std::fs::create_dir_all(root.join("conformance")).unwrap();
        std::fs::write(
            root.join(REGISTER_FILE),
            format!(
                "schema = \"{SCHEMA}\"\nsites = 2\n\n[[crate]]\npackage = \"eghil_core\"\npath \
                 = \"platform/eghil-core\"\nsites = 2\nreview = \"gone now\"\n\n"
            ),
        )
        .unwrap();
        let live = scan(&root).unwrap();
        let v = diff(&live, &load(&root).unwrap());
        assert_eq!(v.len(), 1, "{v:?}");
        assert!(v[0].starts_with(CODE_STALE), "{}", v[0]);
    }

    #[test]
    fn a_register_that_does_not_add_up_or_does_not_explain_is_refused() {
        // Two crates that really do carry sites, so nothing but the register's
        // own shape can be the offence: a total that does not equal the sum of
        // the entries, an unsorted pair, and an entry that states no reason.
        let root = fixture(
            "schema",
            &["platform/eghil-alpha", "platform/eghil-zeta"],
            &[
                (
                    "platform/eghil-alpha/src/lib.rs",
                    "unsafe {}\nunsafe fn a() {}\nfn b() {}\n",
                ),
                (
                    "platform/eghil-zeta/src/lib.rs",
                    "unsafe impl Send for T {}\n",
                ),
            ],
        );
        std::fs::create_dir_all(root.join("conformance")).unwrap();
        std::fs::write(
            root.join(REGISTER_FILE),
            "schema = \"eghil-unsafe-inventory/1\"\nsites = 9\n\n[[crate]]\npackage = \
             \"eghil_zeta\"\npath = \"platform/eghil-zeta\"\nsites = 1\nreview = \"ok\"\n\n[[crate]]\n\
             package = \"eghil_alpha\"\npath = \"platform/eghil-alpha\"\nsites = 2\nreview = \"  \
             \"\n\n",
        )
        .unwrap();
        let live = scan(&root).unwrap();
        let v = diff(&live, &load(&root).unwrap());
        assert_eq!(v.len(), 3, "{v:?}");
        assert!(v.iter().all(|x| x.starts_with(CODE_SCHEMA)), "{v:?}");
        assert!(v.iter().any(|x| x.contains("account for 3")), "{v:?}");
        assert!(v.iter().any(|x| x.contains("sorted")), "{v:?}");
        assert!(v.iter().any(|x| x.contains("reason")), "{v:?}");
    }

    #[test]
    fn a_register_that_is_right_says_nothing() {
        // The control for the test above: the same tree, honestly described, is
        // clean — so the three refusals above are the shape, not the scan. The
        // fixture declares no lint tables at all, so this asserts the register
        // rules through `diff`; the backstop rules have their own tests below.
        let root = fixture(
            "clean",
            &["platform/eghil-alpha"],
            &[(
                "platform/eghil-alpha/src/lib.rs",
                "unsafe {}\nunsafe fn a() {}\n",
            )],
        );
        std::fs::create_dir_all(root.join("conformance")).unwrap();
        let live = scan(&root).unwrap();
        std::fs::write(&root.join(REGISTER_FILE), render(&live, None)).unwrap();
        let mut reg = load(&root).unwrap();
        assert_eq!(reg.entries.len(), 1);
        assert!(reg.entries[0].review.is_empty());
        reg.entries[0].review = "ADR 0029 §1 - the reason a person writes".into();
        std::fs::write(&root.join(REGISTER_FILE), render(&live, Some(&reg))).unwrap();
        assert!(diff(&live, &load(&root).unwrap()).is_empty());
        let report = check(&root);
        assert_eq!(report.sites, 2);
    }

    #[test]
    fn an_absent_register_is_a_violation_not_an_empty_allowlist() {
        let root = fixture("absent", &["platform/eghil-core"], &[]);
        let report = check(&root);
        assert_eq!(report.violations.len(), 1, "{:?}", report.violations);
        assert!(report.violations[0].starts_with(CODE_SCHEMA));
        assert!(
            report.violations[0].contains("register that can be read"),
            "{}",
            report.violations[0]
        );
    }

    #[test]
    fn the_nested_member_keeps_its_own_sites() {
        let root = fixture(
            "nested",
            &["platform/eghil-parent", "platform/eghil-parent/eghil-child"],
            &[
                ("platform/eghil-parent/src/lib.rs", "unsafe {}\n"),
                (
                    "platform/eghil-parent/eghil-child/src/lib.rs",
                    "unsafe {}\nunsafe {}\n",
                ),
            ],
        );
        let live = scan(&root).unwrap();
        assert_eq!(live["platform/eghil-parent"].sites.len(), 1);
        assert_eq!(live["platform/eghil-parent/eghil-child"].sites.len(), 2);
        assert_eq!(
            live["platform/eghil-parent/eghil-child"].package,
            "eghil_child"
        );
    }

    #[test]
    fn a_site_outside_every_member_cannot_be_attributed_away() {
        let root = fixture(
            "orphan",
            &["platform/eghil-core"],
            &[("scratch/loose/src/lib.rs", "unsafe {}\n")],
        );
        let live = scan(&root).unwrap();
        assert!(
            live.contains_key("scratch/loose/src/lib.rs"),
            "{:?}",
            live.keys()
        );
        assert_eq!(live["scratch/loose/src/lib.rs"].package, "");
    }

    #[test]
    fn the_rendered_register_is_byte_deterministic_and_carries_the_reasons() {
        let root = fixture(
            "render",
            &["platform/eghil-core", "platform/eghil-sdk"],
            &[
                ("platform/eghil-core/src/lib.rs", "unsafe {}\n"),
                (
                    "platform/eghil-sdk/src/lib.rs",
                    "unsafe {}\nunsafe fn g() {}\n",
                ),
            ],
        );
        let live = scan(&root).unwrap();
        let prior = Register {
            schema: SCHEMA.into(),
            sites: 1,
            entries: vec![Entry {
                package: "eghil_core".into(),
                path: "platform/eghil-core".into(),
                sites: 1,
                review: "ADR 0029 §1 - `write_volatile` zeroing".into(),
            }],
        };
        let first = render(&live, Some(&prior));
        assert_eq!(
            first,
            render(&live, Some(&prior)),
            "two runs, one byte sequence"
        );
        assert!(
            first.contains("zeroing"),
            "the reason survives a re-freeze:\n{first}"
        );
        assert!(
            first.contains("review = \"\""),
            "the new crate owes a reason:\n{first}"
        );
        let reg: Register = toml::from_str(&first).unwrap();
        assert_eq!(
            reg.sites, 3,
            "the total is the sum, not the old file's number"
        );
        assert!(
            diff(&live, &reg).iter().any(|v| v.starts_with(CODE_SCHEMA)),
            "an empty reason is refused: {first}"
        );
        let filled = first.replace("review = \"\"", "review = \"the guest arena\"");
        let reg: Register = toml::from_str(&filled).unwrap();
        assert!(diff(&live, &reg).is_empty(), "{:?}", diff(&live, &reg));
    }

    #[test]
    fn a_review_reason_is_escaped_not_interpolated() {
        let mut live = BTreeMap::new();
        live.insert(
            "platform/eghil-x".to_string(),
            LiveCrate {
                package: "eghil-x".into(),
                sites: vec![Site {
                    rel: "platform/eghil-x/src/lib.rs".into(),
                    line: 1,
                }],
            },
        );
        let prior = Register {
            schema: SCHEMA.into(),
            sites: 1,
            entries: vec![Entry {
                package: "eghil-x".into(),
                path: "platform/eghil-x".into(),
                sites: 1,
                review: "host says \"hello\" \\ and means both".into(),
            }],
        };
        let text = render(&live, Some(&prior));
        let reg: Register = toml::from_str(&text).expect("the escape round-trips");
        assert_eq!(reg.entries[0].review, prior.entries[0].review);
    }

    #[test]
    fn entries_sort_by_package_so_the_generator_cannot_refuse_its_own_output() {
        // The tool must not emit a file its checker rejects: keyed by path,
        // `tooling/…` sorts last while its package sorts first.
        let root = fixture(
            "order",
            &["platform/eghil-sdk", "tooling/eghil-adapter"],
            &[
                ("platform/eghil-sdk/src/lib.rs", "unsafe {}\n"),
                ("tooling/eghil-adapter/src/lib.rs", "unsafe {}\n"),
            ],
        );
        let live = scan(&root).unwrap();
        let mut prior = Register {
            schema: SCHEMA.into(),
            sites: 2,
            entries: Vec::new(),
        };
        for (dir, c) in &live {
            prior.entries.push(Entry {
                package: c.package.clone(),
                path: dir.clone(),
                sites: c.sites.len(),
                review: "reason".into(),
            });
        }
        let text = render(&live, Some(&prior));
        let reg: Register = toml::from_str(&text).unwrap();
        let names: Vec<&str> = reg.entries.iter().map(|e| e.package.as_str()).collect();
        assert_eq!(names, ["eghil_adapter", "eghil_sdk"], "{text}");
        assert!(diff(&live, &reg).is_empty(), "{:?}", diff(&live, &reg));
    }

    // ------------------------------------------------------ the backstop
    // ADR 0029 §3: `[workspace.lints.rust] unsafe_code = "forbid"` is the
    // compiler half of SEC-002. Inheritance is opt-in per member, so the scan
    // has to check the wiring in both directions or the backstop is decorative.

    #[test]
    fn a_site_free_member_that_never_opts_in_is_the_hole_the_backstop_misses() {
        // Healthy to cargo, unguarded in fact: the root forbids, the member
        // never asks for it, and nothing in the compiler notices.
        let root = fixture("wiring-unwired", &["platform/eghil-clean"], &[]);
        register(&root, &[]);
        wired(&root, Some(FORBID), &[("platform/eghil-clean", "none")]);
        let (_, v) = check_wiring(&root, &scan(&root).unwrap());
        assert_eq!(v.len(), 1, "{v:?}");
        assert!(v[0].starts_with(CODE_LINT_WIRING), "{}", v[0]);
        assert!(v[0].contains("workspace = true"), "{}", v[0]);
        assert!(v[0].contains("platform/eghil-clean"), "{}", v[0]);
    }

    #[test]
    fn a_root_that_says_deny_is_a_suggestion_not_a_forbid() {
        // `deny` is one `#![allow(unsafe_code)]` away from `allow`; `forbid` is
        // the level cargo answers E0453 for, which is why the root must say it.
        let root = fixture("wiring-deny", &["platform/eghil-clean"], &[]);
        register(&root, &[]);
        wired(&root, Some("deny"), &[("platform/eghil-clean", "inherit")]);
        let (_, v) = check_wiring(&root, &scan(&root).unwrap());
        assert_eq!(v.len(), 1, "{v:?}");
        assert!(v[0].starts_with(CODE_LINT_ROOT), "{}", v[0]);
        assert!(v[0].contains("suggestion"), "{}", v[0]);
    }

    #[test]
    fn no_root_declaration_at_all_is_no_backstop() {
        let root = fixture("wiring-absent", &["platform/eghil-clean"], &[]);
        register(&root, &[]);
        wired(&root, None, &[("platform/eghil-clean", "inherit")]);
        let (_, v) = check_wiring(&root, &scan(&root).unwrap());
        assert_eq!(v.len(), 1, "{v:?}");
        assert!(v[0].starts_with(CODE_LINT_ROOT), "{}", v[0]);
        assert!(
            v[0].contains("no `[workspace.lints.rust] unsafe_code`"),
            "{}",
            v[0]
        );
    }

    #[test]
    fn a_clean_crate_that_declares_its_own_level_has_no_exemption_to_need() {
        // It carries nothing, so there is nothing to exempt: the declaration is
        // a crate opting out of a guard it could have had for free.
        let root = fixture("wiring-free-allow", &["platform/eghil-clean"], &[]);
        register(&root, &[]);
        wired(&root, Some(FORBID), &[("platform/eghil-clean", "allow")]);
        let (_, v) = check_wiring(&root, &scan(&root).unwrap());
        assert_eq!(v.len(), 1, "{v:?}");
        assert!(v[0].starts_with(CODE_LINT_WIRING), "{}", v[0]);
        assert!(v[0].contains("stepped out"), "{}", v[0]);
    }

    #[test]
    fn the_registered_crate_must_not_inherit_the_forbid_it_cannot_walk_back() {
        let root = fixture(
            "wiring-inherit-unsafe",
            &["platform/eghil-core"],
            &[("platform/eghil-core/src/lib.rs", "unsafe fn s() {}\n")],
        );
        register(&root, &[("platform/eghil-core", "eghil_core", 1)]);
        wired(&root, Some(FORBID), &[("platform/eghil-core", "inherit")]);
        let (_, v) = check_wiring(&root, &scan(&root).unwrap());
        assert_eq!(v.len(), 1, "{v:?}");
        assert!(v[0].starts_with(CODE_LINT_WIRING), "{}", v[0]);
        assert!(v[0].contains("cannot compile"), "{}", v[0]);
    }

    #[test]
    fn a_site_carrying_crate_with_no_lint_table_at_all_is_an_undeclared_way_out() {
        // Neither inherits nor declares: the crate is outside the backstop and
        // the manifest never says so. The register still freezes its count, but
        // that is a different control.
        let root = fixture(
            "wiring-undeclared",
            &["platform/eghil-core"],
            &[("platform/eghil-core/src/lib.rs", "unsafe fn s() {}\n")],
        );
        register(&root, &[("platform/eghil-core", "eghil_core", 1)]);
        wired(&root, Some(FORBID), &[("platform/eghil-core", "none")]);
        let (_, v) = check_wiring(&root, &scan(&root).unwrap());
        assert_eq!(v.len(), 1, "{v:?}");
        assert!(v[0].starts_with(CODE_LINT_WIRING), "{}", v[0]);
        assert!(v[0].contains("nothing declared"), "{}", v[0]);
        assert!(v[0].contains(REGISTER_FILE), "{}", v[0]);
    }

    #[test]
    fn inherit_plus_override_is_the_manifest_cargo_refuses_to_load() {
        let root = fixture(
            "wiring-both",
            &["platform/eghil-core"],
            &[("platform/eghil-core/src/lib.rs", "unsafe fn s() {}\n")],
        );
        register(&root, &[("platform/eghil-core", "eghil_core", 1)]);
        wired(&root, Some(FORBID), &[("platform/eghil-core", "both")]);
        let (_, v) = check_wiring(&root, &scan(&root).unwrap());
        assert_eq!(v.len(), 1, "{v:?}");
        assert!(v[0].starts_with(CODE_LINT_WIRING), "{}", v[0]);
        assert!(v[0].contains("cannot override"), "{}", v[0]);
    }

    #[test]
    fn the_shape_that_compiles_is_the_shape_the_rule_accepts() {
        // The control: exactly the shape W16 swept the tree into — root forbids,
        // the clean member inherits, the registered crate declares `allow`.
        let root = fixture(
            "wiring-control",
            &["platform/eghil-alpha", "platform/eghil-core"],
            &[("platform/eghil-core/src/lib.rs", "unsafe fn s() {}\n")],
        );
        register(&root, &[("platform/eghil-core", "eghil_core", 1)]);
        wired(
            &root,
            Some(FORBID),
            &[
                ("platform/eghil-alpha", "inherit"),
                ("platform/eghil-core", "allow"),
            ],
        );
        let report = check(&root);
        assert!(
            report.violations.is_empty(),
            "SEC-002 backstop (ADR 0029 §3): {:?}",
            report.violations
        );
        assert_eq!(report.backstop.root_level.as_deref(), Some(FORBID));
        assert_eq!(report.backstop.members, 2);
        assert_eq!(report.backstop.inherited, 1);
        assert_eq!(report.backstop.exempt, 1);
    }

    #[test]
    fn the_live_tree_matches_the_frozen_register() {
        // The gate, run as a test: `cargo test -p eghil-xtask` refuses an unsafe
        // surface that `conformance/unsafe-inventory.toml` no longer describes,
        // so the register cannot rot between CI runs.
        let report = check(crate::root_dir());
        assert!(
            report.violations.is_empty(),
            "SEC-002 (ADR 0029): {:?}",
            report.violations
        );
        assert_eq!(report.sites, 16, "the surface this wave reviewed");
        assert_eq!(report.crates.len(), 4);
        // W16's sweep, frozen: the root forbids, every clean member inherits,
        // and the four registered crates declare their exemption by hand.
        // ADR 0052 §1 is what makes `exempt = 4` observable at all: while
        // eghil-core, eghil-sdk, eghil-tokens and eghil-module-marker sat outside the
        // workspace the backstop scan never reached them, so this asserted 0 and
        // the sentence above described four exemptions the gate could not see.
        assert_eq!(report.backstop.root_level.as_deref(), Some(FORBID));
        // Compare against the live workspace instead of a frozen literal. The
        // invariant is "every member is accounted for", and the split is
        // mechanical: exempt crates name `unsafe_code` themselves, everyone else
        // inherits the root `forbid`. A hard-coded total only ever restates the
        // membership of the day it was written.
        let declared = eghil_analyzer::parse_members(
            &std::fs::read_to_string(crate::root_dir().join("Cargo.toml"))
                .expect("workspace manifest"),
        )
        .expect("workspace members parse");
        assert_eq!(
            report.backstop.members,
            declared.len(),
            "every declared member must be scanned by the backstop"
        );
        assert_eq!(
            report.backstop.members,
            report.backstop.inherited + report.backstop.exempt,
            "each member either inherits the root forbid or declares its exemption"
        );
    }
}
