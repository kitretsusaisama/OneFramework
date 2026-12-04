//! `cargo xtask cache-size` — bound the build cache directory (`target/`).
//!
//! `target/` is a working directory, not an artifact: Cargo is happy to grow
//! it to whatever a build writes. The refactor programme stages trees under it
//! (`target/fuse`, `target/kf`, `target/w23`) and builds more than one profile,
//! so the cache can quietly pass any budget. This gate makes the budget
//! explicit — WP-CACHE: `target/` must stay at or below 1 GiB — and prints the
//! children that spent it, because "over budget" without a culprit is a number
//! nobody can act on.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// WP-CACHE budget for the build cache.
pub const DEFAULT_BUDGET: u64 = 1 << 30;

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let mut budget = DEFAULT_BUDGET;
    let mut target = root.join("target");
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--max" => {
                i += 1;
                let Some(raw) = args.get(i) else {
                    println!("cache-size [!!]: --max needs a size (e.g. 1gb, 800mb)");
                    return ExitCode::FAILURE;
                };
                match parse_size(raw) {
                    Some(bytes) => budget = bytes,
                    None => {
                        println!("cache-size [!!]: cannot parse size {raw:?} (try 1gb, 800mb)");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--path" => {
                i += 1;
                let Some(raw) = args.get(i) else {
                    println!("cache-size [!!]: --path needs a directory");
                    return ExitCode::FAILURE;
                };
                target = PathBuf::from(raw);
            }
            "--help" | "-h" => {
                usage();
                return ExitCode::SUCCESS;
            }
            other => {
                println!("cache-size [!!]: unknown flag {other}");
                usage();
                return ExitCode::FAILURE;
            }
        }
        i += 1;
    }

    if !target.is_dir() {
        println!(
            "cache-size: no cache at {} — nothing to bound",
            target.display()
        );
        return ExitCode::SUCCESS;
    }

    let total = dir_size(&target);
    println!(
        "cache-size: {} = {} (budget {})",
        target.display(),
        human(total),
        human(budget)
    );
    let mut children = top_children(&target);
    children.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    for (name, size) in children.iter().rev().take(8) {
        println!("  {:<16} {:>10}", name, human(*size));
    }

    if over_budget(total, budget) {
        println!(
            "cache-size [!!]: over budget by {} — reclaim with `cargo clean` (or narrow the \
             profiles you build); the limit is WP-CACHE, not a warning",
            human(total - budget)
        );
        ExitCode::FAILURE
    } else {
        println!(
            "cache-size: within budget ({} headroom)",
            human(budget - total)
        );
        ExitCode::SUCCESS
    }
}

/// A cache at exactly the budget is inside it: the rule is "not exceed".
fn over_budget(total: u64, budget: u64) -> bool {
    total > budget
}

fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_dir() {
            total += dir_size(&entry.path());
        } else {
            total += meta.len();
        }
    }
    total
}

fn top_children(dir: &Path) -> Vec<(String, u64)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().to_string(),
                dir_size(&entry.path()),
            )
        })
        .collect()
}

/// `1gb`, `800mb`, `512kib`, or a plain byte count.
fn parse_size(raw: &str) -> Option<u64> {
    let text = raw.trim().to_ascii_lowercase();
    let (digits, scale) = for_each_suffix(&text)?;
    let value: f64 = digits.parse().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    Some((value * scale as f64) as u64)
}

/// Split `1gib` / `1gb` / `1g` into the digits and a scale. `b` and `i` carry
/// no meaning on their own, so strip them first and then read one unit letter.
fn for_each_suffix(text: &str) -> Option<(&str, u64)> {
    let trimmed = text.strip_suffix('b').unwrap_or(text);
    let trimmed = trimmed.strip_suffix('i').unwrap_or(trimmed);
    let (digits, scale) = match trimmed.chars().last() {
        Some('g') => (&trimmed[..trimmed.len() - 1], 1 << 30),
        Some('m') => (&trimmed[..trimmed.len() - 1], 1 << 20),
        Some('k') => (&trimmed[..trimmed.len() - 1], 1 << 10),
        _ => (trimmed, 1),
    };
    (!digits.is_empty()).then_some((digits, scale))
}

fn human(bytes: u64) -> String {
    const GIB: f64 = (1u64 << 30) as f64;
    const MIB: f64 = (1u64 << 20) as f64;
    const KIB: f64 = (1u64 << 10) as f64;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn usage() {
    println!("usage: cargo xtask cache-size [--max <size>] [--path <dir>]");
    println!();
    println!("  default      measure `target/` against the 1 GiB WP-CACHE budget");
    println!("  --max 800mb  override the budget (accepts gb, mb, kb, or bytes)");
    println!("  --path DIR   measure another directory (default: <root>/target)");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_parse_with_units_and_bare_bytes() {
        assert_eq!(parse_size("1gb"), Some(1 << 30));
        assert_eq!(parse_size("1GiB"), Some(1 << 30));
        assert_eq!(parse_size("800mb"), Some(800 << 20));
        assert_eq!(parse_size("512kb"), Some(512 << 10));
        assert_eq!(parse_size("1073741824"), Some(1 << 30));
        assert_eq!(parse_size("nonsense"), None);
        assert_eq!(parse_size(""), None);
    }

    #[test]
    fn the_budget_is_inclusive() {
        assert!(
            !over_budget(1 << 30, 1 << 30),
            "exactly 1 GiB is within budget"
        );
        assert!(over_budget((1 << 30) + 1, 1 << 30));
    }

    #[test]
    fn a_directory_is_measured_recursively() {
        let dir = std::env::temp_dir().join(format!(
            "kelson-cache-size-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(dir.join("release/deps")).unwrap();
        std::fs::write(dir.join("release/deps/lib.rlib"), vec![0u8; 4096]).unwrap();
        std::fs::write(dir.join("release/kelson-demo.exe"), vec![0u8; 1024]).unwrap();
        assert_eq!(dir_size(&dir), 5120);
        let children = top_children(&dir);
        assert_eq!(children.len(), 1);
        assert_eq!(children[0].0, "release");
        assert_eq!(children[0].1, 5120);
        std::fs::remove_dir_all(&dir).ok();
    }
}
