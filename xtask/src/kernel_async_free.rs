//! `cargo xtask kernel-async-free`: enforce that `crates/kernel` stays async-free.
//!
//! `ADR-0051` states the kernel must not depend on an async runtime, so that the
//! lowest layer stays reusable by any consumer regardless of executor. The
//! constraint is what makes the kernel composable, and until this module existed
//! it was **unenforced**: `deps-policy.toml` and `cargo xtask dep-rules` check
//! *what the kernel depends on*, but nothing checked whether it declares async
//! functions or names an async runtime.
//!
//! Recorded in `docs/architecture/target-architecture.md` §7 as item U6.
//!
//! The check is deliberately mechanical and conservative:
//!
//! 1. No `async fn` (or `async` block) anywhere in `crates/kernel/src`.
//! 2. No dependency on `tokio`, `async-std`, `smol`, `futures` or `async-trait`.
//!
//! A doc comment that *mentions* `async fn` is not a violation — the scanner
//! strips line comments and block comments before matching, so prose describing
//! the constraint does not trip it. That distinction matters: the first version
//! of this check counted the comment in `ownership.rs`, which says the kernel is
//! "free of async and IO".

use std::path::Path;
use std::process::ExitCode;

/// Async runtimes and async-adjacent crates the kernel must not depend on.
const FORBIDDEN_CRATES: &[&str] = &[
    "tokio",
    "tokio-util",
    "async-std",
    "smol",
    "futures",
    "futures-util",
    "async-trait",
];

/// Remove `//` line comments and `/* */` block comments from Rust source.
///
/// This is not a parser. It handles the two comment forms well enough to keep
/// prose out of the matcher, and it deliberately does not try to understand
/// strings: a string literal containing `async fn` inside the kernel would be a
/// finding worth seeing anyway.
fn strip_comments(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();

    while let Some(c) = chars.next() {
        if c == '/' {
            match chars.peek() {
                Some('/') => {
                    // Line comment: consume to end of line, keep the newline.
                    for n in chars.by_ref() {
                        if n == '\n' {
                            out.push('\n');
                            break;
                        }
                    }
                }
                Some('*') => {
                    chars.next();
                    let mut prev = '\0';
                    for n in chars.by_ref() {
                        if prev == '*' && n == '/' {
                            break;
                        }
                        prev = n;
                    }
                    out.push(' ');
                }
                _ => out.push(c),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn kernel_manifest(root: &Path) -> std::path::PathBuf {
    root.join("crates").join("kernel").join("Cargo.toml")
}

fn kernel_sources(root: &Path) -> Vec<std::path::PathBuf> {
    let src = root.join("crates").join("kernel").join("src");
    let mut files = Vec::new();
    collect(&src, &mut files);
    files.sort();
    files
}

fn collect(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Find `async fn` / `async move` / `-> impl Future` in code with comments removed.
fn async_findings(root: &Path) -> Vec<(String, usize, String)> {
    let mut findings = Vec::new();
    for path in kernel_sources(root) {
        let Ok(source) = std::fs::read_to_string(&path) else {
            continue;
        };
        let stripped = strip_comments(&source);
        for (index, line) in stripped.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("async fn")
                || trimmed.contains(" async fn ")
                || trimmed.starts_with("async move")
                || trimmed.contains("impl Future")
                || trimmed.contains("Future<Output")
            {
                findings.push((
                    path.strip_prefix(root)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/"),
                    index + 1,
                    trimmed.to_string(),
                ));
            }
        }
    }
    findings
}

/// Find a forbidden async crate in the kernel manifest's dependency tables.
fn dependency_findings(root: &Path) -> Vec<String> {
    let manifest = kernel_manifest(root);
    let Ok(text) = std::fs::read_to_string(&manifest) else {
        return Vec::new();
    };
    let mut findings = Vec::new();
    let mut in_deps = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_deps = trimmed.starts_with("[dependencies]")
                || trimmed.starts_with("[dev-dependencies]")
                || trimmed.starts_with("[build-dependencies]");
            continue;
        }
        if !in_deps || trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((key, _)) = trimmed.split_once('=') else {
            continue;
        };
        let name = key.trim().trim_matches('"');
        if FORBIDDEN_CRATES.contains(&name) {
            findings.push(name.to_string());
        }
    }
    findings
}

pub fn run(root: &Path) -> ExitCode {
    let async_hits = async_findings(root);
    let dep_hits = dependency_findings(root);

    if async_hits.is_empty() && dep_hits.is_empty() {
        println!(
            "kernel-async-free: crates/kernel is async-free \
             (no async fn, no async runtime dependency)"
        );
        return ExitCode::SUCCESS;
    }

    eprintln!("kernel-async-free: ADR-0051 violated — crates/kernel must stay async-free");
    for (file, line, text) in &async_hits {
        eprintln!("  {file}:{line}: async code in the kernel: {text}");
    }
    for name in &dep_hits {
        eprintln!("  crates/kernel/Cargo.toml: forbidden async dependency `{name}`");
    }
    eprintln!();
    eprintln!("The kernel is the lowest layer and must be reusable by any consumer");
    eprintln!("regardless of executor. Move the async work up into `crates/application`,");
    eprintln!("which `deps-policy.toml` records as the lowest layer allowed to await.");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_do_not_trigger_the_scanner() {
        // This is the exact shape that made the first version of this check
        // report a false positive.
        let source = "//! keeps `crates/kernel` free of async and IO.\nfn ok() {}\n";
        assert!(!strip_comments(source).contains("async"));
    }

    #[test]
    fn real_async_code_is_found() {
        let source = "pub async fn dispose() {}\n";
        assert!(strip_comments(source).contains("async fn"));
    }

    #[test]
    fn block_comments_are_stripped() {
        let source = "/* async fn hidden() {} */\nfn ok() {}";
        assert!(!strip_comments(source).contains("hidden"));
    }
}
