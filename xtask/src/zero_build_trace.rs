//! `cargo xtask zero-build-trace` — the two-layer no-rebuild measurement.
//!
//! This is the only place in the repository that may state a compiler-invocation
//! count. ADR 0052 §Decision 4 exists because a test used to emit such counts by
//! reading an enum; the counts here come from the operating system instead.
//!
//! **Layer 1 — `RUSTC_WRAPPER`.** `Cargo` is told to launch every compilation
//! through this executable (see `EGHIL_RUSTC_WRAP_MODE` in `main`), which appends one
//! NDJSON record and then execs the real `rustc`. It counts what Cargo dispatches
//! and nothing else.
//!
//! **Layer 2 — kernel process tracing.** A `Microsoft-Windows-Kernel-Process`
//! session records every process creation on the machine for the lane's duration,
//! and `build::trace` filters it to the compiler images. It sees what a build script
//! or a custom tool spawns on its own, which is exactly what Layer 1 cannot.
//!
//! Neither layer alone is a proof, and the report encodes that:
//! `ZeroBuildTraceReport::measured` leaves `zero_build_guarantee` false, and only
//! [`ZeroBuildTraceReport::with_wrapper_layer`] can set it, and only when the two
//! counts agree at zero.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicU64, Ordering};

use build::trace::{KernelProcessSession, TraceError, TraceStatus, ZeroBuildTraceReport};

/// The lane's scratch: ETL, converted XML and the wrapper log. Deliberately under
/// `target/`, so a measurement leaves no tracked file behind.
fn session_dir(root: &Path, session_id: &str) -> PathBuf {
    root.join("target")
        .join("zero-build-trace")
        .join(session_id)
}

/// Layer 1's ledger for this lane. Each process gets an isolated directory so
/// concurrent qualification runs cannot truncate or mix each other's counts.
fn wrapper_log(root: &Path, session_id: &str) -> PathBuf {
    session_dir(root, session_id).join("rustc-counter.ndjson")
}

static SESSION_SEQUENCE: AtomicU64 = AtomicU64::new(1);

fn safe_session_id(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    let safe = if safe.is_empty() {
        "kelson-zerobuild"
    } else {
        safe.as_str()
    };
    // PID isolates different processes; the monotonic in-process suffix also
    // isolates two concurrent invocations using the same human-readable name.
    let sequence = SESSION_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{safe}-pid-{}-run-{sequence}", std::process::id())
}

/// The committed artefact, written only under `--write`.
const EVIDENCE_PATH: &str = "conformance/evidence/zero-build-trace.json";

/// One validated NDJSON record per wrapped `rustc` launch. The caller creates
/// the empty file before executing the lane; a missing, unreadable or malformed
/// ledger is therefore missing evidence, never a zero-compiler result.
fn count_wrapper(log: &Path) -> Result<usize, String> {
    let raw = std::fs::read_to_string(log)
        .map_err(|error| format!("cannot read wrapper ledger {}: {error}", log.display()))?;
    let mut count = 0usize;
    for (index, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let record: serde_json::Value = serde_json::from_str(line).map_err(|error| {
            format!(
                "malformed wrapper ledger record at line {}: {error}",
                index + 1
            )
        })?;
        if record
            .get("crate")
            .and_then(serde_json::Value::as_str)
            .is_none()
            || record.get("rustc").and_then(serde_json::Value::as_u64) != Some(1)
        {
            return Err(format!(
                "invalid wrapper ledger record at line {}",
                index + 1
            ));
        }
        count = count.saturating_add(1);
    }
    Ok(count)
}

fn stamp() -> String {
    let epoch = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|v| v.parse().ok());
    build::trace::timestamp(epoch)
}

/// Emit, print, and optionally commit a report, then map it onto an exit code.
///
/// Exit `0` only when both layers agree at zero. `1` means the lane ran and the
/// claim failed — a compiler was seen, or the two layers disagree. `2` means the
/// lane did not execute, which is not a pass and never will be.
fn finish(report: ZeroBuildTraceReport, root: &Path, write: bool) -> ExitCode {
    let text = match serde_json::to_string_pretty(&report) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("zero-build-trace: cannot serialize the report: {e}");
            return ExitCode::FAILURE;
        }
    };
    println!("{text}");

    if write {
        let path = root.join(EVIDENCE_PATH);
        if let Err(e) = std::fs::write(&path, format!("{text}\n")) {
            eprintln!("zero-build-trace: cannot write {}: {e}", path.display());
            return ExitCode::FAILURE;
        }
        eprintln!("zero-build-trace: wrote {}", path.display());
    }

    match report.status {
        TraceStatus::NotRun => {
            eprintln!(
                "zero-build-trace: NOT_RUN — {}",
                report
                    .reason
                    .unwrap_or_else(|| "no reason recorded".to_string())
            );
            ExitCode::from(2)
        }
        TraceStatus::Violation => {
            eprintln!(
                "zero-build-trace: VIOLATION — the kernel saw {} compiler launch(es): {}",
                report.compiler_invocations.unwrap_or(0),
                report.violating_images.join(", ")
            );
            ExitCode::FAILURE
        }
        TraceStatus::Pass if !report.zero_build_guarantee => {
            eprintln!(
                "zero-build-trace: the kernel layer passed but the claim does not hold — {}",
                report
                    .reason
                    .clone()
                    .unwrap_or_else(|| "layers did not agree".to_string())
            );
            ExitCode::FAILURE
        }
        TraceStatus::Pass => {
            eprintln!(
                "zero-build-trace: PASS — {} process event(s) traced, 0 compiler launches on \
                 both layers",
                report.events_observed
            );
            ExitCode::SUCCESS
        }
    }
}

/// `cargo xtask zero-build-trace [--write] [--name <session>] -- <command> [args…]`
///
/// With no lane after `--`, this refuses rather than guessing at a workload: the
/// stub that used to live here already answered `NOT_RUN`, and that posture is
/// kept, now with the report shape the acceptance lanes consume.
pub fn run(args: &[String], root: &Path) -> ExitCode {
    let write = args.iter().any(|a| a == "--write");
    let sep = args.iter().position(|a| a == "--");
    let lane: Vec<String> = match sep {
        Some(i) => args[i + 1..].to_vec(),
        None => args
            .iter()
            .filter(|a| !a.starts_with("--"))
            .cloned()
            .collect(),
    };
    let session_name = args
        .iter()
        .position(|a| a == "--name")
        .and_then(|i| args.get(i + 1))
        .cloned()
        .unwrap_or_else(|| "kelson-zerobuild".to_string());

    if lane.is_empty() {
        return finish(
            ZeroBuildTraceReport::not_run(
                "no lane was supplied. Usage: `cargo xtask zero-build-trace [--write] -- \
                 <command> [args…]`. A workload is required because the claim is about a \
                 specific supported runtime-only change; naming no change measures nothing, \
                 and `NOT_RUN` is not a pass (AGENTS.md §2.3).",
                stamp(),
            ),
            root,
            write,
        );
    }

    let session_id = safe_session_id(&session_name);
    let dir = session_dir(root, &session_id);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return finish(
            ZeroBuildTraceReport::not_run(
                format!(
                    "cannot create the lane scratch directory {}: {e}",
                    dir.display()
                ),
                stamp(),
            ),
            root,
            write,
        );
    }
    let log = wrapper_log(root, &session_id);
    // Truncate, so this lane's count is this lane's count. The shared fixed temp
    // path this replaced accumulated across runs and reported the previous
    // lane's compilers.
    if let Err(e) = std::fs::write(&log, "") {
        return finish(
            ZeroBuildTraceReport::not_run(
                format!("cannot reset the wrapper ledger {}: {e}", log.display()),
                stamp(),
            ),
            root,
            write,
        );
    }

    let wrapper = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            return finish(
                ZeroBuildTraceReport::not_run(
                    format!("cannot locate this executable to act as RUSTC_WRAPPER: {e}"),
                    stamp(),
                ),
                root,
                write,
            );
        }
    };

    // Layer 2 starts before the workload, so every process the lane spawns falls
    // inside the session. A failure here is reported, not degraded away.
    let session = match KernelProcessSession::start(&session_id, &dir) {
        Ok(session) => Some(session),
        Err(err) => {
            eprintln!("zero-build-trace: kernel session refused, running Layer 1 only: {err}");
            None
        }
    };

    let lane_result = Command::new(&lane[0])
        .args(&lane[1..])
        .current_dir(root)
        .env("RUSTC_WRAPPER", &wrapper)
        .env("EGHIL_RUSTC_WRAP_MODE", "1")
        .env("EGHIL_RUSTC_COUNTER_LOG", &log)
        .output();

    let traced = match (session, lane_result) {
        (Some(session), Ok(output)) if output.status.success() => Some(session.stop()),
        (Some(session), Ok(output)) => {
            // Stop the session first, then abandon the lane. Dropping without
            // `stop` would leave a live kernel trace running on the machine.
            let _ = session.stop();
            let code = output.status.code().unwrap_or(-1);
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return finish(
                ZeroBuildTraceReport::not_run(
                    format!(
                        "the lane command `{}` exited {code}; a workload that failed cannot \
                         prove anything about what it did not compile: {}",
                        lane.join(" "),
                        if detail.is_empty() {
                            "no stderr".to_string()
                        } else {
                            detail
                        }
                    ),
                    stamp(),
                ),
                root,
                write,
            );
        }
        (Some(session), Err(e)) => {
            let _ = session.stop();
            return finish(
                ZeroBuildTraceReport::not_run(
                    format!("cannot launch the lane command `{}`: {e}", lane.join(" ")),
                    stamp(),
                ),
                root,
                write,
            );
        }
        (None, Ok(output)) if output.status.success() => None,
        (None, Ok(output)) => {
            let code = output.status.code().unwrap_or(-1);
            return finish(
                ZeroBuildTraceReport::not_run(
                    format!(
                        "layer 2 never started and the lane command exited {code}; there is \
                         no kernel observation to fall back on"
                    ),
                    stamp(),
                ),
                root,
                write,
            );
        }
        (None, Err(e)) => {
            return finish(
                ZeroBuildTraceReport::not_run(
                    format!("cannot launch the lane command `{}`: {e}", lane.join(" ")),
                    stamp(),
                ),
                root,
                write,
            );
        }
    };

    let observed = match count_wrapper(&log) {
        Ok(count) => count,
        Err(error) => {
            return finish(
                ZeroBuildTraceReport::not_run(
                    format!("wrapper evidence is unavailable: {error}"),
                    stamp(),
                ),
                root,
                write,
            );
        }
    };

    let Some(traced) = traced else {
        // Layer 1 ran and counted, Layer 2 did not. That is a missing
        // observation, not a zero, so the number travels inside the reason.
        return finish(
            ZeroBuildTraceReport::not_run(
                format!(
                    "layer 2 (kernel process tracing) did not produce a trace, so the lane \
                     is unverified even though layer 1 counted {observed} rustc launch(es): a \
                     single layer cannot establish the no-rebuild contract (ADR 0052 §4)"
                ),
                stamp(),
            ),
            root,
            write,
        );
    };

    let report = match traced {
        Ok(trace) => ZeroBuildTraceReport::measured(&trace, stamp()).with_wrapper_layer(observed),
        Err(err) => {
            let reason = match &err {
                TraceError::AccessDenied { .. } => format!(
                    "{err} — run this command from an elevated shell, or the contract stays \
                     UNVERIFIED on this host"
                ),
                other => format!("{other}"),
            };
            ZeroBuildTraceReport::not_run(format!("{reason} (layer 1 counted {observed})"), stamp())
        }
    };

    finish(report, root, write)
}

#[cfg(test)]
mod tests {
    use super::safe_session_id;

    #[test]
    fn same_name_gets_distinct_session_directories_within_one_process() {
        let first = safe_session_id("rollout / canary");
        let second = safe_session_id("rollout / canary");
        assert_ne!(first, second);
        assert!(first.starts_with("rollout___canary-pid-"));
        assert!(!first.contains('/'));
    }
}
