//! Standalone runner for the W12 managed-source fixtures.
//!
//! It deliberately has no dependencies and no workspace membership. The user
//! chooses the target cache with `CARGO_TARGET_DIR`; the runner inherits it for
//! the child cargo processes.
//!
//! `auto-003` is a negative fixture: success means `cargo check` failed **and**
//! the diagnostic named the user-authored `src/app.rs:10`, not the generated
//! wrapper.

use std::path::PathBuf;
use std::process::{Command, ExitCode, Output};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("runner lives under managed-source/")
        .join(name)
}

fn cargo(args: &[&str], manifest: &PathBuf) -> Output {
    Command::new("cargo")
        .args(args)
        .arg("--manifest-path")
        .arg(manifest)
        .output()
        .unwrap_or_else(|e| panic!("spawn cargo for {}: {e}", manifest.display()))
}

fn cargo_with_trailer(args: &[&str], manifest: &PathBuf, trailer: &[&str]) -> Output {
    Command::new("cargo")
        .args(args)
        .arg("--manifest-path")
        .arg(manifest)
        .args(trailer)
        .output()
        .unwrap_or_else(|e| panic!("spawn cargo for {}: {e}", manifest.display()))
}

fn print_output(output: &Output) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !stdout.trim().is_empty() {
        println!("--- stdout ---\n{stdout}");
    }
    if !stderr.trim().is_empty() {
        eprintln!("--- stderr ---\n{stderr}");
    }
}

fn positive(name: &str) -> bool {
    let manifest = fixture(name).join("Cargo.toml");
    let output = cargo(&["test", "--locked", "-j", "1"], &manifest);
    if output.status.success() {
        println!("{name}: PASS (cargo test --locked -j 1)");
        true
    } else {
        eprintln!("{name}: FAIL (cargo test)");
        print_output(&output);
        false
    }
}

fn negative(name: &str) -> bool {
    let manifest = fixture(name).join("Cargo.toml");
    let source = std::fs::read_to_string(fixture(name).join("src").join("app.rs"))
        .unwrap_or_else(|e| panic!("read negative fixture source: {e}"));
    let line = source
        .lines()
        .position(|line| line.contains("let missing") && line.contains("MissingType"))
        .map(|index| index + 1)
        .expect("negative fixture must contain the MissingType binding");

    let output = cargo(&["check", "--locked", "-j", "1"], &manifest);
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
    .replace('\\', "/");
    if output.status.success() {
        eprintln!("{name}: FAIL (cargo check unexpectedly succeeded)");
        print_output(&output);
        return false;
    }
    let needle = format!("src/app.rs:{line}:");
    if !combined.contains(&needle) {
        eprintln!("{name}: FAIL (diagnostic did not name user source src/app.rs:{line})");
        print_output(&output);
        return false;
    }
    if !combined.contains("MissingType") {
        eprintln!("{name}: FAIL (expected MissingType diagnostic was absent)");
        print_output(&output);
        return false;
    }
    println!("{name}: PASS (expected failure; diagnostic names src/app.rs:{line})");
    true
}

fn tooling(name: &str) -> bool {
    let manifest = fixture(name).join("Cargo.toml");
    println!("{name}: AUTO-004 tooling probe");
    let steps: [(&str, &[&str], &[&str]); 4] = [
        ("fmt --check", &["fmt"], &["--", "--check"]),
        (
            "clippy --all-targets -D warnings",
            &[
                "clippy",
                "--locked",
                "-j",
                "1",
                "--no-deps",
                "--all-targets",
            ],
            &["--", "-D", "warnings"],
        ),
        (
            "doc --no-deps",
            &["doc", "--locked", "-j", "1", "--no-deps"],
            &[],
        ),
        ("cargo test", &["test", "--locked", "-j", "1"], &[]),
    ];
    let mut ok = true;
    for (label, args, trailer) in steps {
        let output = cargo_with_trailer(args, &manifest, trailer);
        if output.status.success() {
            println!("  {label}: PASS");
        } else {
            eprintln!("  {label}: FAIL");
            print_output(&output);
            ok = false;
        }
    }
    ok
}

fn main() -> ExitCode {
    let command = std::env::args().nth(1).unwrap_or_else(|| "all".to_string());
    let ok = match command.as_str() {
        "auto-001" => positive("auto-001-single-file"),
        "auto-002" => positive("auto-002-multi-file"),
        "auto-003" => negative("auto-003-diagnostics"),
        "auto-004" => tooling("auto-001-single-file") && tooling("auto-002-multi-file"),
        "all" => {
            let one = positive("auto-001-single-file");
            let two = positive("auto-002-multi-file");
            let three = negative("auto-003-diagnostics");
            one && two && three
        }
        other => {
            eprintln!("usage: managed-source-runner [auto-001|auto-002|auto-003|auto-004|all]");
            eprintln!("unknown command: {other}");
            return ExitCode::FAILURE;
        }
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
