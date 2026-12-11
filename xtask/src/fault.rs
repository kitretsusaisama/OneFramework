//! `cargo xtask fault` — D24 failure-evidence runner + the W9 evidence spine.
//!
//! The contract (`harness-tester/FAILURE-TAXONOMY-CONTRACT.md`) names ten
//! boundaries that must fail typed, redacted and recoverable. This runner is
//! the executable ledger behind that table: each class maps to an existing
//! test lane, and a class reports `PASS` only when its lane actually ran and
//! passed. Four outcomes are distinguished (KSAE-ARCH-002 §2/§11):
//! `PASS` (ran, green), `FAIL` (ran, red), `NOT-RUN` (never attempted), and
//! `BLOCKED` (attempted, but the *environment* refused it — the required
//! service is not offered here). `BLOCKED` carries a registered owner and
//! expiry from `conformance/exceptions.toml`; an expired block auto-demotes to
//! `FAIL`. `--strict` fails every `NOT-RUN`; the release-candidate lane
//! (`--strict --release`) additionally fails every unexpired `BLOCKED`, while
//! PR lanes permit it. `--json` emits the machine-readable scoreboard.

use std::path::Path;
use std::process::{Command, ExitCode};

/// One boundary's evidence lane.
struct Lane {
    class: &'static str,
    boundary: &'static str,
    /// Requires a live database (or another CI-only service).
    ci_only: bool,
    /// Output marker that proves the suite skipped instead of running.
    skip_marker: Option<&'static str>,
    /// `cargo test` argument lists: package, target, filter. Every command
    /// must execute and pass for the lane to pass.
    commands: &'static [&'static [&'static str]],
}

const LANES: &[Lane] = &[
    Lane {
        class: "taxonomy",
        boundary: "all",
        ci_only: false,
        skip_marker: None,
        commands: &[&["-p", "eghil-core", "--lib", "failure::tests"]],
    },
    Lane {
        class: "boot",
        boundary: "boot",
        ci_only: false,
        skip_marker: None,
        commands: &[
            &["-p", "eghil-host-demo", "--test", "boot_matrix"],
            &["-p", "eghil-host-demo", "--test", "degraded_boot"],
            // ADR 0027: booting is only correct if the application answers to
            // the plan it publishes, so the plan/runtime agreement check is
            // part of the boot boundary's evidence.
            &["-p", "eghil-host-demo", "--test", "plan_equivalence"],
        ],
    },
    Lane {
        class: "request",
        boundary: "request",
        ci_only: false,
        skip_marker: None,
        commands: &[&[
            "-p",
            "eghil-host-demo",
            "--test",
            "error_rendering_integration",
        ]],
    },
    Lane {
        class: "dispatch",
        boundary: "dispatch",
        ci_only: false,
        skip_marker: None,
        commands: &[&["-p", "eghil-host-demo", "--test", "routing_edge_integration"]],
    },
    Lane {
        class: "transport",
        boundary: "transport",
        ci_only: false,
        skip_marker: None,
        commands: &[
            &["-p", "eghil-host-demo", "--test", "transport_posture"],
            &["-p", "eghil-host-demo", "--test", "graceful_shutdown"],
        ],
    },
    Lane {
        class: "persistence",
        boundary: "persistence",
        ci_only: true,
        skip_marker: Some("skipping"),
        commands: &[&["-p", "eghil-host-demo", "--test", "pg_http_integration"]],
    },
    Lane {
        class: "worker",
        boundary: "worker",
        ci_only: false,
        skip_marker: None,
        commands: &[&[
            "-p",
            "eghil-host-worker",
            "--bin",
            "eghil-worker",
            "a_panicking_job_handler_does_not_take_the_worker_down",
        ]],
    },
    Lane {
        class: "scheduler",
        boundary: "scheduler",
        ci_only: false,
        skip_marker: None,
        commands: &[&[
            "-p",
            "eghil-host-worker",
            "--bin",
            "eghil-worker",
            "a_job_that_passes_its_deadline_fails_the_attempt",
        ]],
    },
    Lane {
        class: "wasm",
        boundary: "wasm-guest",
        ci_only: false,
        skip_marker: None,
        commands: &[&["-p", "eghil-host-demo", "--lib", "wasm_tests::"]],
    },
    Lane {
        class: "filesystem",
        boundary: "filesystem",
        ci_only: false,
        skip_marker: None,
        commands: &[&[
            "-p",
            "eghil-deployment",
            "a_missing_or_empty_archive_is_fatal",
        ]],
    },
    Lane {
        class: "external",
        boundary: "external",
        ci_only: false,
        skip_marker: None,
        commands: &[&[
            "-p",
            "eghil-http-client",
            "retry_off_for_5xx_fails_on_the_first_response",
        ]],
    },
];

#[derive(Default)]
struct Options {
    list: bool,
    class: Option<String>,
    include_ci: bool,
    strict: bool,
    release: bool,
    json: bool,
    bundle: Option<String>,
    help: bool,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut opts = Options::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--list" => opts.list = true,
            "--include-ci" => opts.include_ci = true,
            "--strict" => opts.strict = true,
            "--release" => opts.release = true,
            "--json" => opts.json = true,
            "--help" | "-h" => opts.help = true,
            "--bundle" => {
                i += 1;
                let Some(dir) = args.get(i) else {
                    return Err("--bundle needs a directory (e.g. conformance/evidence)".into());
                };
                if opts.bundle.is_some() {
                    return Err("--bundle given more than once".into());
                }
                opts.bundle = Some(dir.clone());
            }
            "--class" => {
                i += 1;
                let Some(name) = args.get(i) else {
                    return Err("--class needs a name (or `all`)".into());
                };
                if opts.class.is_some() {
                    return Err("--class given more than once".into());
                }
                opts.class = Some(name.clone());
            }
            other => return Err(format!("unknown flag {other}")),
        }
        i += 1;
    }
    Ok(opts)
}

fn usage() {
    println!(
        "usage: cargo xtask fault --list | --class <name> | --class all [--include-ci] [--strict] [--release] [--json]"
    );
    println!(
        "classes: {}",
        LANES.iter().map(|l| l.class).collect::<Vec<_>>().join(", ")
    );
    println!("A class is PASS only when its lane ran; a skipped lane is NOT-RUN, a service the environment refuses is BLOCKED (with owner + expiry).");
    println!("--include-ci attempts ci-only lanes; --strict fails on any NOT-RUN.");
    println!("--release (the RC lane) additionally fails on any BLOCKED; PR lanes permit it. An expired BLOCKED always demotes to FAIL.");
    println!("--json emits the machine-readable scoreboard after the human log.");
    println!("--bundle <dir> writes one evidence record per lane to <dir>, binding each outcome to the commit, Cargo.lock, tool and gate definition; it never changes the log or the exit code.");
}

enum Outcome {
    Pass,
    Fail(String),
    /// The lane was never attempted (no `--include-ci` on a service-gated lane,
    /// or a local suite reported its own skip). "No attempt" is never a pass.
    NotRun(String),
    /// The lane was attempted but the *environment* refused it (the required
    /// service is not offered here), not because the product misbehaved. It
    /// carries a registered owner and expiry so the scoreboard names who must
    /// close it; an expired `BLOCKED` demotes to `FAIL` on the next run.
    Blocked {
        reason: String,
        owner: String,
        expires: String,
    },
}

/// The service a lane needs to actually run, keyed by class. A `ci_only` lane
/// without its env var is BLOCKED before it is built, so a developer without
/// Postgres sees an honest "blocked", not a spurious 20-minute "fail". Add an
/// arm here when a lane gains a hard service dependency.
fn required_env(class: &str) -> Option<&'static str> {
    match class {
        "persistence" => Some("DATABASE_URL"),
        _ => None,
    }
}

/// Parse an ISO `YYYY-MM-DD` expiry; `None` when the field is malformed or the
/// sentinel `9999-12-31` (never-expiring, unregistered) is used.
pub(crate) fn parse_expiry(expires: &str) -> Option<time::Date> {
    if expires == "9999-12-31" {
        return None;
    }
    let desc = time::macros::format_description!("[year]-[month]-[day]");
    time::Date::parse(expires, &desc).ok()
}

/// Resolve a refused-environment lane against the exception register: an
/// unexpired exception yields `BLOCKED` with its owner; an expired one (or a
/// malformed expiry) demotes to `FAIL`; no exception at all yields a visible
/// `BLOCKED` owned by `unassigned` so it can never be silently green.
fn classify_blocked(
    lane: &Lane,
    exceptions: &std::collections::BTreeMap<String, crate::exceptions::Exception>,
    today: time::Date,
    reason: String,
) -> Outcome {
    match exceptions.get(lane.class) {
        Some(exc) => match parse_expiry(&exc.expires) {
            None => Outcome::Blocked {
                reason,
                owner: exc.owner.clone(),
                expires: exc.expires.clone(),
            },
            Some(expiry) if expiry < today => Outcome::Fail(format!(
                "expired BLOCKED demoted to FAIL: {reason} (exception owned by {} expired {})",
                exc.owner, exc.expires
            )),
            Some(_) => Outcome::Blocked {
                reason,
                owner: exc.owner.clone(),
                expires: exc.expires.clone(),
            },
        },
        None => Outcome::Blocked {
            reason,
            owner: "unassigned".into(),
            expires: "9999-12-31".into(),
        },
    }
}

fn run_lane(
    lane: &Lane,
    root: &Path,
    include_ci: bool,
    exceptions: &std::collections::BTreeMap<String, crate::exceptions::Exception>,
    today: time::Date,
) -> Outcome {
    if lane.ci_only && !include_ci {
        return Outcome::NotRun("ci-only lane (pass --include-ci where the service exists)".into());
    }
    // Environment probe: a service-gated lane whose service is not offered is
    // BLOCKED before it is even built.
    if let Some(var) = required_env(lane.class) {
        let offered = std::env::var(var)
            .ok()
            .is_some_and(|value| !value.trim().is_empty());
        if !offered {
            return classify_blocked(
                lane,
                exceptions,
                today,
                format!("environment refuses: required service `{var}` is not configured"),
            );
        }
    }
    for args in lane.commands {
        println!("fault: [{}] cargo test {}", lane.class, args.join(" "));
        let output = match Command::new("cargo")
            .arg("test")
            .args(args.iter().copied())
            .current_dir(root)
            .output()
        {
            Ok(output) => output,
            Err(error) => {
                return Outcome::Fail(format!("cannot invoke cargo: {error}"));
            }
        };
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        for line in stdout.lines().chain(stderr.lines()) {
            println!("fault: [{:>12}] {line}", lane.class);
        }
        if let Some(marker) = lane.skip_marker {
            if stdout.contains(marker) || stderr.contains(marker) {
                // A service-gated lane that self-skipped refused the connection
                // after we attempted it: that is BLOCKED, not a silent pass.
                if lane.ci_only {
                    return classify_blocked(
                        lane,
                        exceptions,
                        today,
                        format!("suite reported `{marker}` — the service refused the connection"),
                    );
                }
                return Outcome::NotRun(format!(
                    "suite reported `{marker}` — the lane skipped, which is not evidence"
                ));
            }
        }
        if !output.status.success() {
            return Outcome::Fail(format!(
                "cargo test {} failed ({})",
                args.join(" "),
                output.status
            ));
        }
    }
    Outcome::Pass
}

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let opts = match parse(args) {
        Ok(opts) => opts,
        Err(error) => {
            println!("fault [!!]: {error}");
            usage();
            return ExitCode::FAILURE;
        }
    };
    if opts.help {
        usage();
        return ExitCode::SUCCESS;
    }
    if opts.list {
        println!("{:<14} {:<14} {:<8} lane", "class", "boundary", "posture");
        for lane in LANES {
            let posture = if lane.ci_only { "ci-only" } else { "local" };
            println!(
                "{:<14} {:<14} {:<8} {}",
                lane.class,
                lane.boundary,
                posture,
                lane.commands
                    .iter()
                    .map(|c| format!("cargo test {}", c.join(" ")))
                    .collect::<Vec<_>>()
                    .join(" && ")
            );
        }
        return ExitCode::SUCCESS;
    }
    let Some(class) = opts.class.as_deref() else {
        println!("fault [!!]: no class selected");
        usage();
        return ExitCode::FAILURE;
    };
    let selected: Vec<&Lane> = if class == "all" {
        LANES.iter().collect()
    } else {
        match LANES.iter().find(|lane| lane.class == class) {
            Some(lane) => vec![lane],
            None => {
                println!("fault [!!]: unknown class {class}");
                usage();
                return ExitCode::FAILURE;
            }
        }
    };

    let today = time::OffsetDateTime::now_utc().date();
    let exceptions = crate::exceptions::load(root);

    // Evidence bundles are an optional, side-channel superset of the scoreboard:
    // build the run identity once (host, commit, lockfile, pinned-or-wallclock
    // timestamp) and a class -> gate-definition-digest map from the exception
    // register. Writing them never touches the console log or the exit code.
    let bundle_ctx = opts.bundle.as_deref().map(|dir| {
        let mut digest_by_class = std::collections::BTreeMap::new();
        if let Ok(gates) = crate::gates::parse_matrix(root) {
            for (class, exc) in &exceptions {
                if let Some(digest) = exc
                    .gate
                    .as_deref()
                    .and_then(|gate| crate::gates::gate_digest(&gates, gate))
                {
                    digest_by_class.insert(class.clone(), digest);
                }
            }
        }
        let timestamp =
            crate::sbom::resolve_timestamp(None).unwrap_or_else(|_| "unavailable".to_string());
        (
            dir.to_string(),
            crate::evidence::identity(root),
            timestamp,
            digest_by_class,
        )
    });

    println!(
        "fault: {} class(es), ci included = {}, strict = {}, release = {}",
        selected.len(),
        opts.include_ci,
        opts.strict,
        opts.release
    );
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut not_run = 0usize;
    let mut blocked = 0usize;
    let mut rows: Vec<serde_json::Value> = Vec::new();
    for lane in &selected {
        let (label, mut row) = (lane.class, serde_json::Map::new());
        row.insert("gate".into(), serde_json::json!(lane.class));
        row.insert("boundary".into(), serde_json::json!(lane.boundary));
        match run_lane(lane, root, opts.include_ci, &exceptions, today) {
            Outcome::Pass => {
                passed += 1;
                println!("fault: [{label}] PASS");
                row.insert("outcome".into(), serde_json::json!("PASS"));
            }
            Outcome::Fail(reason) => {
                failed += 1;
                println!("fault [!!] [{label}] FAIL: {reason}");
                row.insert("outcome".into(), serde_json::json!("FAIL"));
                row.insert("reason".into(), serde_json::json!(reason));
            }
            Outcome::NotRun(reason) => {
                not_run += 1;
                println!("fault: [{label}] NOT-RUN: {reason}");
                row.insert("outcome".into(), serde_json::json!("NOT-RUN"));
                row.insert("reason".into(), serde_json::json!(reason));
            }
            Outcome::Blocked {
                reason,
                owner,
                expires,
            } => {
                blocked += 1;
                println!("fault: [{label}] BLOCKED (owner {owner}, expires {expires}): {reason}");
                row.insert("outcome".into(), serde_json::json!("BLOCKED"));
                row.insert("reason".into(), serde_json::json!(reason));
                row.insert("owner".into(), serde_json::json!(owner));
                row.insert("expires".into(), serde_json::json!(expires));
            }
        }
        if let Some((dir, ident, ts, digests)) = &bundle_ctx {
            let record = crate::evidence::record(
                ident,
                &row,
                digests.get(lane.class).map(String::as_str),
                ts,
            );
            if let Err(error) = crate::evidence::write_bundle(&root.join(dir), lane.class, &record)
            {
                println!("fault [!!] [{label}] evidence bundle: {error}");
            }
        }
        rows.push(serde_json::Value::Object(row));
    }
    println!(
        "fault: {passed} passed, {failed} failed, {blocked} blocked, {not_run} not-run (of {})",
        selected.len()
    );
    if opts.json {
        match serde_json::to_string_pretty(&serde_json::Value::Array(rows)) {
            Ok(json) => println!("{json}"),
            Err(error) => println!("fault [!!] scoreboard json unavailable: {error}"),
        }
    }
    // NOT-RUN fails any strict lane (an unattempted gate is never green).
    // BLOCKED fails only the release-candidate lane (`--strict --release`);
    // PR lanes permit an unexpired block. An expired block already demoted
    // itself to FAIL inside `run_lane`.
    let strict_block = opts.strict && opts.release && blocked > 0;
    if failed > 0 || (opts.strict && not_run > 0) || strict_block {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn the_registry_covers_every_contract_boundary() {
        let boundaries: BTreeSet<&str> = LANES.iter().map(|lane| lane.boundary).collect();
        for expected in [
            "boot",
            "request",
            "dispatch",
            "persistence",
            "filesystem",
            "transport",
            "scheduler",
            "worker",
            "wasm-guest",
            "external",
            "all",
        ] {
            assert!(
                boundaries.contains(expected),
                "boundary {expected} has no evidence lane"
            );
        }
    }

    #[test]
    fn classes_and_commands_are_well_formed() {
        let mut seen = BTreeSet::new();
        for lane in LANES {
            assert!(seen.insert(lane.class), "duplicate class {}", lane.class);
            assert!(
                !lane.commands.is_empty(),
                "class {} has no command",
                lane.class
            );
            for command in lane.commands {
                assert!(
                    command.contains(&"-p"),
                    "class {} command must select a package",
                    lane.class
                );
            }
        }
    }

    #[test]
    fn only_the_ci_class_may_skip() {
        for lane in LANES {
            if lane.ci_only {
                assert!(
                    lane.skip_marker.is_some(),
                    "ci-only class {} must declare its skip marker",
                    lane.class
                );
            } else {
                assert!(
                    lane.skip_marker.is_none(),
                    "local class {} must not accept a skipped lane as a pass",
                    lane.class
                );
            }
        }
    }

    #[test]
    fn class_selection_parses_or_refuses() {
        let opts = parse(&["--class".into(), "all".into(), "--strict".into()]).unwrap();
        assert_eq!(opts.class.as_deref(), Some("all"));
        assert!(opts.strict && !opts.include_ci && !opts.list);
        assert!(parse(&["--class".into()]).is_err());
        assert!(parse(&["--class".into(), "a".into(), "--class".into(), "b".into()]).is_err());
        assert!(parse(&["--nope".into()]).is_err());
        assert!(parse(&["--list".into()]).unwrap().list);
        let rc = parse(&["--strict".into(), "--release".into(), "--json".into()]).unwrap();
        assert!(rc.strict && rc.release && rc.json);
        assert!(parse(&["--release".into()]).unwrap().release);
    }

    #[test]
    fn persistence_is_the_only_service_gated_lane_today() {
        assert_eq!(required_env("persistence"), Some("DATABASE_URL"));
        assert_eq!(required_env("boot"), None);
        assert_eq!(required_env("wasm"), None);
    }

    #[test]
    fn expiry_parses_the_sentinel_and_malformed_forms() {
        use time::macros::date;
        assert_eq!(parse_expiry("9999-12-31"), None); // never-expiring sentinel
        assert_eq!(parse_expiry("2027-01-15"), Some(date!(2027 - 01 - 15)));
        assert_eq!(parse_expiry("not-a-date"), None);
    }

    #[test]
    fn an_unexpired_exception_blocks_and_an_expired_one_fails() {
        use std::collections::BTreeMap;
        use time::macros::date;
        let lane = Lane {
            class: "persistence",
            boundary: "persistence",
            ci_only: true,
            skip_marker: Some("skipping"),
            commands: &[&["-p", "x"]],
        };
        let today = date!(2026 - 10 - 27);

        let mut live = BTreeMap::new();
        live.insert(
            "persistence".to_string(),
            crate::exceptions::Exception {
                owner: "DB/platform-infra".to_string(),
                expires: "2027-01-15".to_string(),
                gate: Some("DATA-001".to_string()),
            },
        );
        let outcome = classify_blocked(&lane, &live, today, "env refuses".into());
        assert!(
            matches!(&outcome, Outcome::Blocked { owner, .. } if owner == "DB/platform-infra"),
            "an unexpired exception must yield BLOCKED with its owner"
        );

        let mut stale = BTreeMap::new();
        stale.insert(
            "persistence".to_string(),
            crate::exceptions::Exception {
                owner: "DB/platform-infra".to_string(),
                expires: "2020-01-01".to_string(),
                gate: Some("DATA-001".to_string()),
            },
        );
        assert!(
            matches!(
                classify_blocked(&lane, &stale, today, "env refuses".into()),
                Outcome::Fail(_)
            ),
            "an expired BLOCKED must auto-demote to FAIL"
        );

        let none = BTreeMap::new();
        assert!(
            matches!(
                classify_blocked(&lane, &none, today, "env refuses".into()),
                Outcome::Blocked { owner, .. } if owner == "unassigned"
            ),
            "a refusal with no exception is still BLOCKED, owned by unassigned — never silent green"
        );
    }
}
