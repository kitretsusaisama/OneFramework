//! `cargo xtask bench` — the K5 change-fingerprint lane, plus the W17
//! developer-loop baseline.
//!
//! Deterministic by default: it reports how many units the D23 scheduler
//! derives from this checkout and how many Cargo targets a representative
//! edit costs, by replaying the scheduler against synthetic "previous"
//! digests. No Cargo invocation, no wall clock, no machine-dependent numbers.
//!
//! `--timing` adds an advisory wall-clock comparison on this host: the
//! unit-scoped host check that `kelson dev` runs after a kernel edit versus a
//! workspace-wide check. Wall clock is reported as measured, never as a
//! multiplier claim.
//!
//! `--baseline` is the P0-H / W6 instrument ADR 0030 decides on: it measures
//! the six developer-loop points the acceptance plan fixes (clean build, warm
//! build, one-file edit, test rebuild, minimal endpoint, supervised restart)
//! and, with `--write`, records them in `conformance/dev-loop-baseline.json`
//! bound to the host triple, toolchain, commit and source digest. A point the
//! host cannot measure is `blocked` with the probe's own words, never a
//! fabricated number; Linux and macOS are recorded as not measured until
//! someone runs the same command there.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use eghil_analyzer::devloop::{
    module_package, unit_digests, unit_schedule, workspace_source_digest, UnitSchedule,
    MODULE_UNIT_PREFIX, UNIT_CONFIG, UNIT_KERNEL,
};

/// The scheduler's host build target (the demo binary name), and the cargo
/// package selector that builds it. They differ since the W8 rename: the
/// package is `keel-host-demo`, the binary stays `kelson-demo`.
const UNIT_LANE_TARGET: &str = "kelson-demo";
const UNIT_LANE_PACKAGE: &str = "keel-host-demo";

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let mut timing = false;
    let mut baseline = false;
    let mut write = false;
    let mut clean = false;
    for arg in args {
        match arg.as_str() {
            "--timing" => timing = true,
            "--baseline" => baseline = true,
            "--write" => write = true,
            "--clean" => clean = true,
            "--help" | "-h" => {
                usage();
                return ExitCode::SUCCESS;
            }
            other => {
                println!("bench [!!]: unknown flag {other}");
                usage();
                return ExitCode::FAILURE;
            }
        }
    }
    if baseline && timing {
        println!("bench [!!]: --baseline and --timing are separate modes; pick one");
        usage();
        return ExitCode::FAILURE;
    }
    if !baseline && (write || clean) {
        println!("bench [!!]: --write and --clean only apply to --baseline");
        usage();
        return ExitCode::FAILURE;
    }
    if baseline {
        return run_baseline(root, write, clean);
    }

    let members = workspace_members(root);
    let digests = unit_digests(root);
    let units_total = digests.len();
    let module_units: Vec<String> = digests
        .keys()
        .filter(|unit| unit.starts_with(MODULE_UNIT_PREFIX))
        .cloned()
        .collect();
    let data_units = units_total
        .saturating_sub(module_units.len() + usize::from(digests.contains_key(UNIT_KERNEL)));

    println!("kelson bench — change-fingerprint lane (K5)");
    println!("  workspace            {}", root.display());
    println!("  workspace members    {members} packages (baseline: one `cargo check --workspace`)");
    println!(
        "  units tracked        {units_total} (kernel={}, modules={}, data-only={data_units})",
        if digests.contains_key(UNIT_KERNEL) {
            "yes"
        } else {
            "no"
        },
        module_units.len()
    );

    let unchanged = replay(root, &digests, None, "unchanged tree");
    print_lane(&unchanged);

    if digests.contains_key(UNIT_CONFIG) {
        let config = replay(root, &digests, Some(UNIT_CONFIG), "config edit");
        print_lane(&config);
        if !config.targets.is_empty() {
            println!(
                "  bench [!!]: a data-only edit scheduled cargo target(s) {:?}",
                config.targets
            );
            return ExitCode::FAILURE;
        }
    }

    if let Some(module) = module_units.first() {
        let name = module.trim_start_matches(MODULE_UNIT_PREFIX);
        let package = module_package(root, name);
        let label = match &package {
            Some(package) => format!("module edit ({name} → {package})"),
            None => format!("module edit ({name}, no package: host fallback)"),
        };
        let module_lane = replay(root, &digests, Some(module), &label);
        print_lane(&module_lane);
        if package.is_some() && module_lane.targets.len() != 1 {
            println!(
                "  bench [!!]: one module edit scheduled {} cargo target(s), expected exactly 1",
                module_lane.targets.len()
            );
            return ExitCode::FAILURE;
        }
    }

    if digests.contains_key(UNIT_KERNEL) {
        let kernel = replay(root, &digests, Some(UNIT_KERNEL), "kernel edit");
        print_lane(&kernel);
        if kernel.targets != vec![UNIT_LANE_TARGET.to_string()] {
            println!(
                "  bench [!!]: a kernel edit must schedule exactly the host target {UNIT_LANE_TARGET}"
            );
            return ExitCode::FAILURE;
        }
    }

    let cold = replay(root, &digests, Some(""), "cold cache (no previous digests)");
    print_lane(&cold);

    println!("  verdict              deterministic: unit counts and Cargo invocations only");

    if !timing {
        println!(
            "  timing               not run (add --timing for an advisory one-host wall clock)"
        );
        return ExitCode::SUCCESS;
    }
    run_timing(root)
}

/// Replay the scheduler against a synthetic previous state. `None` leaves the
/// digests untouched (the unchanged lane); `Some("")` starts cold; any unit
/// name marks exactly that unit as edited.
fn replay(
    root: &Path,
    current: &BTreeMap<String, String>,
    edited: Option<&str>,
    label: &str,
) -> Lane {
    let previous = match edited {
        None => current.clone(),
        Some("") => BTreeMap::new(),
        Some(unit) => {
            let mut previous = current.clone();
            previous.insert(unit.to_string(), format!("bench-{unit}-edit"));
            previous
        }
    };
    let schedule: UnitSchedule = unit_schedule(root, &previous);
    Lane {
        label: label.to_string(),
        dirty: schedule.decisions.len(),
        targets: schedule.build_targets(),
    }
}

struct Lane {
    label: String,
    dirty: usize,
    targets: Vec<String>,
}

fn print_lane(lane: &Lane) {
    let targets = if lane.targets.is_empty() {
        "none".to_string()
    } else {
        lane.targets.join(", ")
    };
    println!(
        "  {:<28} {} dirty → {} cargo target(s): {}",
        lane.label,
        lane.dirty,
        lane.targets.len(),
        targets
    );
}

fn workspace_members(root: &Path) -> usize {
    std::fs::read_to_string(root.join("Cargo.toml"))
        .ok()
        .and_then(|raw| raw.parse::<toml::Value>().ok())
        .and_then(|parsed| {
            parsed
                .get("workspace")
                .and_then(|workspace| workspace.get("members"))
                .and_then(|members| members.as_array())
                .map(Vec::len)
        })
        .unwrap_or(0)
}

fn run_timing(root: &Path) -> ExitCode {
    println!();
    println!("  timing               advisory, one host, this checkout");
    let unit_args = ["check", "-p", UNIT_LANE_PACKAGE, "--quiet"];
    let baseline_args = ["check", "--workspace", "--quiet"];
    // Warm the whole graph once, untimed: timing a lane that is still
    // compiling its dependencies measures the checkout, not the scheduler.
    match time_cargo(root, &baseline_args) {
        Ok(_) => println!(
            "  warm-up              cargo {}   (untimed)",
            baseline_args.join(" ")
        ),
        Err(error) => {
            println!("  bench [!!]: warm-up failed: {error}");
            return ExitCode::FAILURE;
        }
    }
    let unit = match time_cargo(root, &unit_args) {
        Ok(duration) => duration,
        Err(error) => {
            println!("  bench [!!]: unit lane failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    let baseline = match time_cargo(root, &baseline_args) {
        Ok(duration) => duration,
        Err(error) => {
            println!("  bench [!!]: baseline failed: {error}");
            return ExitCode::FAILURE;
        }
    };
    println!(
        "  unit lane            cargo {}   {:.1} s",
        unit_args.join(" "),
        unit.as_secs_f64()
    );
    println!(
        "  baseline             cargo {}   {:.1} s",
        baseline_args.join(" "),
        baseline.as_secs_f64()
    );
    let ratio = if baseline.as_secs_f64() > 0.0 {
        unit.as_secs_f64() / baseline.as_secs_f64() * 100.0
    } else {
        0.0
    };
    if unit <= baseline {
        println!("  verdict              warm unit lane ≤ warm workspace check ({ratio:.0}%)");
    } else {
        println!(
            "  verdict              advisory: warm unit lane {ratio:.0}% of the workspace check on this run"
        );
        println!(
            "  note                 wall clock is machine state, not evidence; the deterministic lanes above are the gate"
        );
    }
    ExitCode::SUCCESS
}

fn time_cargo(root: &Path, args: &[&str]) -> Result<Duration, String> {
    let start = Instant::now();
    let output = Command::new("cargo")
        .args(args)
        .current_dir(root)
        .output()
        .map_err(|error| format!("cannot run cargo: {error}"))?;
    let elapsed = start.elapsed();
    if !output.status.success() {
        return Err(format!(
            "{}:\n{}",
            output.status,
            tail_of(&output.stderr, 1200)
        ));
    }
    Ok(elapsed)
}

/// The last `max` characters of a byte stream, as text.
fn tail_of(bytes: &[u8], max: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    let tail: String = text
        .chars()
        .rev()
        .take(max)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    tail.trim().to_string()
}

// ---- W17 developer-loop baseline (P0-H / W6, ADR 0030 §7) ----

/// The report token. It stays `/1` while nothing outside the repository
/// consumes the file; a shape change that a consumer would see bumps it.
const BASELINE_SCHEMA: &str = "keel-dev-baseline/1";
const BASELINE_FILE: &str = "conformance/dev-loop-baseline.json";
const BASELINE_SAMPLES: usize = 50;
const BASELINE_BOOT_TIMEOUT: Duration = Duration::from_secs(180);

/// The six points the acceptance plan §P0-H fixes, in report order. A missing
/// point is a malformed report, not a silent omission.
const BASELINE_POINT_IDS: [&str; 6] = [
    "clean-build",
    "warm-build",
    "one-file-edit",
    "test-rebuild",
    "minimal-endpoint",
    "supervised-restart",
];

#[derive(Clone, Copy, PartialEq)]
enum Status {
    Measured,
    Skipped,
    Blocked,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Measured => "measured",
            Status::Skipped => "skipped",
            Status::Blocked => "blocked",
        }
    }
}

struct BaselinePoint {
    id: &'static str,
    label: &'static str,
    status: Status,
    seconds: Option<f64>,
    detail: String,
}

impl BaselinePoint {
    fn measured(id: &'static str, label: &'static str, elapsed: Duration, detail: String) -> Self {
        Self {
            id,
            label,
            status: Status::Measured,
            seconds: Some(round_to(elapsed.as_secs_f64(), 3)),
            detail,
        }
    }

    /// A point this run deliberately did not take. Recorded, never guessed.
    fn skipped(id: &'static str, label: &'static str, detail: impl Into<String>) -> Self {
        Self {
            id,
            label,
            status: Status::Skipped,
            seconds: None,
            detail: detail.into(),
        }
    }

    /// A point this host could not take, carrying the probe's own words.
    fn blocked(id: &'static str, label: &'static str, detail: impl Into<String>) -> Self {
        Self {
            id,
            label,
            status: Status::Blocked,
            seconds: None,
            detail: detail.into(),
        }
    }
}

fn round_to(value: f64, places: i32) -> f64 {
    let factor = 10f64.powi(places);
    (value * factor).round() / factor
}

fn run_baseline(root: &Path, write: bool, clean: bool) -> ExitCode {
    let identity = crate::evidence::identity(root);
    let measured_at = match crate::sbom::resolve_timestamp(None) {
        Ok(timestamp) => timestamp,
        Err(error) => {
            println!("bench [!!]: {error}");
            return ExitCode::FAILURE;
        }
    };
    let source_digest = workspace_source_digest(root);

    println!("kelson bench — developer-loop baseline (P0-H / W6, ADR 0030)");
    println!("  host                 {}", identity.host_triple);
    println!("  target os            {}", std::env::consts::OS);
    let commit = match (&identity.commit, identity.dirty) {
        (Some(commit), Some(true)) => format!("{commit} (dirty tree)"),
        (Some(commit), Some(false)) => format!("{commit} (clean tree)"),
        (Some(commit), None) => commit.clone(),
        (None, _) => "unavailable (not a git checkout)".to_string(),
    };
    println!("  commit               {commit}");
    println!("  source digest        {source_digest}");
    println!("  measured at          {measured_at}");
    println!();

    let mut points = vec![
        if clean {
            measure_clean_build(root)
        } else {
            BaselinePoint::skipped(
                "clean-build",
                "clean build",
                "not measured: pass --clean (it deletes target/ and pays the full workspace build)",
            )
        },
        measure_warm_build(root),
        measure_one_file_edit(root),
        measure_test_rebuild(root),
    ];
    let (endpoint, restart) = measure_endpoint_and_restart(root);
    points.push(endpoint);
    points.push(restart);
    for point in &points {
        print_point(point);
    }

    let report = report_json(&identity, &source_digest, &measured_at, &points);
    if let Err(error) = validate_report(&report) {
        println!("bench [!!]: baseline report is not well-formed: {error}");
        return ExitCode::FAILURE;
    }

    if write {
        let path = root.join(BASELINE_FILE);
        let json = match serde_json::to_string_pretty(&report) {
            Ok(json) => json,
            Err(error) => {
                println!("bench [!!]: cannot render the report: {error}");
                return ExitCode::FAILURE;
            }
        };
        if let Err(error) = std::fs::write(&path, format!("{json}\n")) {
            println!("bench [!!]: cannot write {}: {error}", path.display());
            return ExitCode::FAILURE;
        }
        println!("  report               wrote {BASELINE_FILE}");
    } else {
        println!("  report               dry run: pass --write to record {BASELINE_FILE}");
    }
    println!(
        "  note                 one host, this checkout; Linux and macOS stay NOT RUN \
         until the same command is run there"
    );
    ExitCode::SUCCESS
}

fn print_point(point: &BaselinePoint) {
    match point.seconds {
        Some(seconds) => println!(
            "  {:<20} {:<9} {:>8.3} s   {}",
            point.id,
            point.status.as_str(),
            seconds,
            point.detail
        ),
        None => println!(
            "  {:<20} {:<9} {:>10}   {}",
            point.id,
            point.status.as_str(),
            "-",
            point.detail
        ),
    }
}

fn measure_clean_build(root: &Path) -> BaselinePoint {
    const ID: &str = "clean-build";
    const LABEL: &str = "clean build";
    println!("kelson bench: cargo clean (untimed)");
    match Command::new("cargo")
        .arg("clean")
        .current_dir(root)
        .output()
    {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            return BaselinePoint::blocked(
                ID,
                LABEL,
                format!(
                    "cargo clean failed ({}): {}",
                    output.status,
                    tail_of(&output.stderr, 800)
                ),
            );
        }
        Err(error) => {
            return BaselinePoint::blocked(ID, LABEL, format!("cannot run cargo clean: {error}"));
        }
    }
    match time_cargo(root, &["check", "--workspace", "--quiet"]) {
        Ok(elapsed) => BaselinePoint::measured(
            ID,
            LABEL,
            elapsed,
            "cargo clean, then cargo check --workspace --quiet".to_string(),
        ),
        Err(error) => BaselinePoint::blocked(
            ID,
            LABEL,
            format!("cargo check --workspace after clean: {error}"),
        ),
    }
}

fn measure_warm_build(root: &Path) -> BaselinePoint {
    const ID: &str = "warm-build";
    const LABEL: &str = "warm build";
    // Warm first, then time: timing a lane that is still compiling its
    // dependencies measures the checkout, not the developer loop.
    if let Err(error) = time_cargo(root, &["check", "--workspace", "--quiet"]) {
        return BaselinePoint::blocked(ID, LABEL, format!("warm-up check failed: {error}"));
    }
    match time_cargo(root, &["check", "--workspace", "--quiet"]) {
        Ok(elapsed) => BaselinePoint::measured(
            ID,
            LABEL,
            elapsed,
            "one untimed warm-up, then cargo check --workspace --quiet".to_string(),
        ),
        Err(error) => BaselinePoint::blocked(ID, LABEL, format!("warm check failed: {error}")),
    }
}

fn measure_one_file_edit(root: &Path) -> BaselinePoint {
    const ID: &str = "one-file-edit";
    const LABEL: &str = "one-file edit";
    let path = root.join("platform/eghil-core/src/lib.rs");
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return BaselinePoint::blocked(
                ID,
                LABEL,
                format!("cannot read {}: {error}", path.display()),
            );
        }
    };
    // Identical bytes: the mtime moves, the tree does not. Cargo recompiles
    // the crate a developer's edit would recompile, and no content is lost.
    if let Err(error) = std::fs::write(&path, &bytes) {
        return BaselinePoint::blocked(
            ID,
            LABEL,
            format!("cannot touch {}: {error}", path.display()),
        );
    }
    match time_cargo(root, &["check", "-p", UNIT_LANE_PACKAGE, "--quiet"]) {
        Ok(elapsed) => BaselinePoint::measured(
            ID,
            LABEL,
            elapsed,
            format!(
                "rewrote platform/eghil-core/src/lib.rs with identical bytes (mtime only), \
                 then cargo check -p {UNIT_LANE_PACKAGE} --quiet"
            ),
        ),
        Err(error) => {
            BaselinePoint::blocked(ID, LABEL, format!("check after the one-file edit: {error}"))
        }
    }
}

fn measure_test_rebuild(root: &Path) -> BaselinePoint {
    const ID: &str = "test-rebuild";
    const LABEL: &str = "test rebuild";
    match time_cargo(root, &["test", "-p", "keel-http", "--no-run", "--quiet"]) {
        Ok(elapsed) => BaselinePoint::measured(
            ID,
            LABEL,
            elapsed,
            "cargo test -p keel-http --no-run --quiet (test binaries rebuilt, not run)".to_string(),
        ),
        Err(error) => BaselinePoint::blocked(ID, LABEL, format!("test rebuild failed: {error}")),
    }
}

/// Boot the demo twice: once to sample the minimal endpoint, once to time the
/// supervised restart. Returns the two points in report order.
fn measure_endpoint_and_restart(root: &Path) -> (BaselinePoint, BaselinePoint) {
    const ENDPOINT: &str = "minimal-endpoint";
    const RESTART: &str = "supervised-restart";
    let blocked_pair = |detail: String| {
        (
            BaselinePoint::blocked(ENDPOINT, "minimal endpoint", detail.clone()),
            BaselinePoint::blocked(RESTART, "supervised restart", detail),
        )
    };

    println!("kelson bench: cargo build -p {UNIT_LANE_PACKAGE} (boot prerequisite, untimed)");
    match Command::new("cargo")
        .args(["build", "-p", UNIT_LANE_PACKAGE, "--quiet"])
        .current_dir(root)
        .output()
    {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            return blocked_pair(format!(
                "host build failed ({}): {}",
                output.status,
                tail_of(&output.stderr, 800)
            ));
        }
        Err(error) => return blocked_pair(format!("cannot run cargo build: {error}")),
    }

    let exe = root
        .join("target")
        .join("debug")
        .join(format!("kelson-demo{}", std::env::consts::EXE_SUFFIX));
    if !exe.is_file() {
        return blocked_pair(format!("build succeeded but {} is missing", exe.display()));
    }
    let config = root.join("config").join("dev.toml");
    if !config.is_file() {
        return blocked_pair(format!("no dev config at {}", config.display()));
    }
    let port = match free_port() {
        Ok(port) => port,
        Err(error) => return blocked_pair(error),
    };
    let addr = format!("127.0.0.1:{port}");
    let log_dir = root.join("target").join("dev-baseline");
    if let Err(error) = std::fs::create_dir_all(&log_dir) {
        return blocked_pair(format!("cannot create {}: {error}", log_dir.display()));
    }

    let (mut child, boot, log_note) =
        match boot_demo(root, &exe, &config, &addr, &log_dir, "endpoint") {
            Ok(booted) => booted,
            Err(error) => return blocked_pair(error),
        };
    let mut samples = Vec::with_capacity(BASELINE_SAMPLES);
    for index in 0..BASELINE_SAMPLES {
        match probe_health(&addr) {
            Ok(elapsed) => samples.push(elapsed.as_secs_f64() * 1000.0),
            Err(error) => {
                kill_and_wait(&mut child);
                return (
                    BaselinePoint::blocked(
                        ENDPOINT,
                        "minimal endpoint",
                        format!(
                            "sample {} of {BASELINE_SAMPLES} failed: {error}; {log_note}",
                            index + 1
                        ),
                    ),
                    BaselinePoint::blocked(
                        RESTART,
                        "supervised restart",
                        "not measured: the endpoint could not be sampled, so its boot was not repeated",
                    ),
                );
            }
        }
    }
    kill_and_wait(&mut child);

    let p50 = percentile(&samples, 0.50).unwrap_or(0.0);
    let p95 = percentile(&samples, 0.95).unwrap_or(0.0);
    let endpoint = BaselinePoint {
        id: ENDPOINT,
        label: "minimal endpoint",
        status: Status::Measured,
        seconds: Some(round_to(p50 / 1000.0, 6)),
        detail: format!(
            "{BASELINE_SAMPLES} GET /healthz over raw TCP: p50 {p50:.3} ms, p95 {p95:.3} ms, \
             first response {:.3} s after spawn; {log_note}",
            boot.as_secs_f64()
        ),
    };

    let restart = match boot_demo(root, &exe, &config, &addr, &log_dir, "restart") {
        Ok((mut child, first, log_note)) => {
            kill_and_wait(&mut child);
            BaselinePoint::measured(
                RESTART,
                "supervised restart",
                first,
                format!(
                    "kill + respawn (no socket handoff, in-flight requests are lost), \
                     first 200 from GET /healthz {:.3} s after spawn; {log_note}",
                    first.as_secs_f64()
                ),
            )
        }
        Err(error) => BaselinePoint::blocked(RESTART, "supervised restart", error),
    };
    (endpoint, restart)
}

/// Spawn the demo on `addr`, wait for its first `/healthz` 200, and return the
/// child plus the spawn-to-first-response time. Output goes to a log file the
/// caller can cite when the probe fails.
fn boot_demo(
    root: &Path,
    exe: &Path,
    config: &Path,
    addr: &str,
    log_dir: &Path,
    tag: &str,
) -> Result<(Child, Duration, String), String> {
    let log_path = log_dir.join(format!("demo-{tag}.log"));
    let log = File::create(&log_path)
        .map_err(|error| format!("cannot create {}: {error}", log_path.display()))?;
    let log_err = log
        .try_clone()
        .map_err(|error| format!("cannot clone {} handle: {error}", log_path.display()))?;
    let started = Instant::now();
    let mut child = Command::new(exe)
        .current_dir(root)
        .env("EGHIL_CONFIG", config)
        .env("EGHIL_LISTEN", addr)
        .env("RUST_LOG", "warn")
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err))
        .spawn()
        .map_err(|error| format!("cannot spawn {}: {error}", exe.display()))?;
    let deadline = Instant::now() + BASELINE_BOOT_TIMEOUT;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "demo exited during boot ({status}); log {}: {}",
                log_path.display(),
                log_tail(&log_path)
            ));
        }
        match probe_health(addr) {
            Ok(_) => {
                let first = started.elapsed();
                return Ok((
                    child,
                    first,
                    format!(
                        "config/dev.toml + EGHIL_LISTEN={addr}; log {}",
                        log_path.display()
                    ),
                ));
            }
            Err(error) => {
                if Instant::now() >= deadline {
                    kill_and_wait(&mut child);
                    return Err(format!(
                        "no 200 from GET /healthz on {addr} within {} s: {error}; log {}: {}",
                        BASELINE_BOOT_TIMEOUT.as_secs(),
                        log_path.display(),
                        log_tail(&log_path)
                    ));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

/// Last ~1200 characters of the demo log, for a failure that must carry the
/// probe's own words.
fn log_tail(path: &Path) -> String {
    std::fs::read(path)
        .map(|bytes| tail_of(&bytes, 1200))
        .unwrap_or_else(|error| format!("(cannot read the log: {error})"))
}

fn free_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|error| format!("cannot reserve an ephemeral port: {error}"))?;
    let port = listener
        .local_addr()
        .map_err(|error| format!("cannot read the reserved port: {error}"))?
        .port();
    drop(listener);
    Ok(port)
}

/// One raw-TCP `GET /healthz`; a non-200 is an error, not a sample.
fn probe_health(addr: &str) -> Result<Duration, String> {
    let started = Instant::now();
    let socket = addr
        .parse()
        .map_err(|error| format!("bad address {addr:?}: {error}"))?;
    let mut stream = TcpStream::connect_timeout(&socket, Duration::from_secs(2))
        .map_err(|error| format!("connect {addr}: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|error| format!("set read timeout: {error}"))?;
    stream
        .write_all(
            format!("GET /healthz HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .map_err(|error| format!("write request: {error}"))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| format!("read response: {error}"))?;
    let status = response
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| {
            format!(
                "no status line in the response: {:?}",
                response.chars().take(80).collect::<String>()
            )
        })?;
    if status != 200 {
        return Err(format!("GET /healthz answered {status}"));
    }
    Ok(started.elapsed())
}

fn kill_and_wait(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Nearest-rank percentile over raw samples; `None` only when empty.
fn percentile(samples: &[f64], fraction: f64) -> Option<f64> {
    if samples.is_empty() {
        return None;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rank = (fraction * sorted.len() as f64).ceil().max(1.0) as usize;
    Some(sorted[rank.min(sorted.len()) - 1])
}

fn report_json(
    identity: &crate::evidence::Identity,
    source_digest: &str,
    measured_at: &str,
    points: &[BaselinePoint],
) -> serde_json::Value {
    let points: Vec<serde_json::Value> = points
        .iter()
        .map(|point| {
            serde_json::json!({
                "id": point.id,
                "label": point.label,
                "status": point.status.as_str(),
                "seconds": point.seconds,
                "detail": point.detail,
            })
        })
        .collect();
    serde_json::json!({
        "schema": BASELINE_SCHEMA,
        "tool": identity.tool,
        "host_triple": identity.host_triple,
        "target_os": std::env::consts::OS,
        "profile": "dev",
        "git_commit": identity.commit,
        "git_dirty": identity.dirty,
        "cargo_lock_sha256": identity.cargo_lock,
        "source_sha256": source_digest,
        "measured_at": measured_at,
        "points": points,
        "not_measured": [
            {"platform": "linux", "reason": "not measured: run `cargo xtask bench --baseline` on Linux and record its report"},
            {"platform": "macos", "reason": "not measured: run `cargo xtask bench --baseline` on macOS and record its report"},
        ],
    })
}

/// Fail-closed shape check, pure over the report: all six points exactly once,
/// a known status, a duration exactly when measured, and a reason whenever a
/// point is not measured. A `blocked` number would be a fabricated one.
fn validate_report(report: &serde_json::Value) -> Result<(), String> {
    let schema = report.get("schema").and_then(|value| value.as_str());
    if schema != Some(BASELINE_SCHEMA) {
        return Err(format!(
            "schema must be {BASELINE_SCHEMA:?}, got {schema:?}"
        ));
    }
    for field in [
        "tool",
        "host_triple",
        "profile",
        "cargo_lock_sha256",
        "source_sha256",
        "measured_at",
    ] {
        if report
            .get(field)
            .and_then(|value| value.as_str())
            .map(str::is_empty)
            .unwrap_or(true)
        {
            return Err(format!("{field} must be a non-empty string"));
        }
    }
    let points = report
        .get("points")
        .and_then(|value| value.as_array())
        .ok_or("points must be an array")?;
    let mut seen = std::collections::BTreeSet::new();
    for point in points {
        let id = point
            .get("id")
            .and_then(|value| value.as_str())
            .ok_or("every point needs a string id")?;
        if !BASELINE_POINT_IDS.contains(&id) {
            return Err(format!("unknown point id {id:?}"));
        }
        if !seen.insert(id) {
            return Err(format!("duplicate point id {id:?}"));
        }
        if point
            .get("label")
            .and_then(|value| value.as_str())
            .map(str::is_empty)
            .unwrap_or(true)
        {
            return Err(format!("point {id:?} needs a non-empty label"));
        }
        let status = point
            .get("status")
            .and_then(|value| value.as_str())
            .ok_or_else(|| format!("point {id:?} needs a string status"))?;
        let seconds = point
            .get("seconds")
            .filter(|value| !value.is_null())
            .map(|value| {
                value
                    .as_f64()
                    .ok_or_else(|| format!("point {id:?}: seconds must be a number or null"))
            })
            .transpose()?;
        match status {
            "measured" => {
                let value = seconds
                    .ok_or_else(|| format!("point {id:?} is measured but carries no seconds"))?;
                if !value.is_finite() || value < 0.0 {
                    return Err(format!("point {id:?} has an impossible duration {value}"));
                }
            }
            "skipped" | "blocked" => {
                if seconds.is_some() {
                    return Err(format!("point {id:?} is {status} but carries a duration"));
                }
                if point
                    .get("detail")
                    .and_then(|value| value.as_str())
                    .map(str::trim)
                    .map(str::is_empty)
                    .unwrap_or(true)
                {
                    return Err(format!("point {id:?} is {status} and must say why"));
                }
            }
            other => return Err(format!("point {id:?} has unknown status {other:?}")),
        }
    }
    for id in BASELINE_POINT_IDS {
        if !seen.contains(id) {
            return Err(format!("point {id:?} is missing"));
        }
    }
    let not_measured = report
        .get("not_measured")
        .and_then(|value| value.as_array())
        .ok_or("not_measured must be an array")?;
    for platform in ["linux", "macos"] {
        let reasoned = not_measured.iter().any(|entry| {
            entry.get("platform").and_then(|value| value.as_str()) == Some(platform)
                && entry
                    .get("reason")
                    .and_then(|value| value.as_str())
                    .map(|reason| !reason.trim().is_empty())
                    .unwrap_or(false)
        });
        if !reasoned {
            return Err(format!(
                "not_measured must carry a reasoned {platform} entry"
            ));
        }
    }
    Ok(())
}

fn usage() {
    println!("usage: cargo xtask bench [--timing | --baseline [--write] [--clean]]");
    println!();
    println!("  default    deterministic unit/target counts (no Cargo invocation)");
    println!("  --timing   add an advisory wall-clock comparison on this host");
    println!("  --baseline P0-H/W6 developer-loop baseline: six timed points on this host,");
    println!("             a skipped/blocked point carries the probe's own words");
    println!("  --write    with --baseline: record conformance/dev-loop-baseline.json");
    println!("  --clean    with --baseline: delete target/ first and measure the clean build");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_root(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kelson-bench-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or_default()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(root: &Path, rel: &str, body: &str) {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, body).unwrap();
    }

    #[test]
    fn members_are_counted_from_the_workspace_manifest() {
        let root = fixture_root("members");
        write(
            &root,
            "Cargo.toml",
            "[workspace]\nmembers = [\"a\", \"b\", \"c\"]\n",
        );
        assert_eq!(workspace_members(&root), 3);
        assert_eq!(workspace_members(&fixture_root("empty")), 0);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn replays_cost_exactly_one_module_build_and_zero_for_data() {
        let root = fixture_root("replay");
        write(&root, "Cargo.toml", "[workspace]\nmembers = [\"a\"]\n");
        write(&root, "config/dev.toml", "a = 1\n");
        write(
            &root,
            "examples/app-billing/Cargo.toml",
            "[package]\nname = \"billing\"\n\n[dependencies]\nkelson = \"x\"\n",
        );
        write(&root, "examples/app-billing/src/lib.rs", "pub fn a() {}\n");
        write(
            &root,
            "examples/app-reports/Cargo.toml",
            "[package]\nname = \"reports\"\n\n[dependencies]\nkelson = \"x\"\n",
        );
        write(&root, "examples/app-reports/src/lib.rs", "pub fn b() {}\n");

        let digests = unit_digests(&root);
        let unchanged = replay(&root, &digests, None, "unchanged");
        assert_eq!(unchanged.dirty, 0);
        assert!(unchanged.targets.is_empty());

        let config = replay(&root, &digests, Some(UNIT_CONFIG), "config");
        assert_eq!(config.dirty, 1);
        assert!(config.targets.is_empty(), "data-only edits never build");

        let module = replay(&root, &digests, Some("module:billing"), "module");
        assert_eq!(module.dirty, 1);
        assert_eq!(module.targets, vec!["billing".to_string()]);

        let cold = replay(&root, &digests, Some(""), "cold");
        assert_eq!(cold.dirty, digests.len());
        assert!(cold.targets.contains(&"billing".to_string()));
        assert!(cold.targets.contains(&"reports".to_string()));
        assert!(cold.targets.contains(&UNIT_LANE_TARGET.to_string()));
        std::fs::remove_dir_all(&root).ok();
    }

    fn sample_identity() -> crate::evidence::Identity {
        crate::evidence::Identity {
            tool: "xtask 0.0.0".to_string(),
            host_triple: "x86_64-pc-windows-msvc".to_string(),
            commit: Some("abc123".to_string()),
            dirty: Some(true),
            cargo_lock: "lock-sha".to_string(),
        }
    }

    fn sample_report() -> serde_json::Value {
        let points = vec![
            BaselinePoint::measured(
                "clean-build",
                "clean build",
                Duration::from_millis(2500),
                "cargo check --workspace after clean".to_string(),
            ),
            BaselinePoint::measured(
                "warm-build",
                "warm build",
                Duration::from_millis(100),
                "warm check".to_string(),
            ),
            BaselinePoint::measured(
                "one-file-edit",
                "one-file edit",
                Duration::from_millis(900),
                "mtime-only rewrite".to_string(),
            ),
            BaselinePoint::measured(
                "test-rebuild",
                "test rebuild",
                Duration::from_millis(400),
                "cargo test --no-run".to_string(),
            ),
            BaselinePoint {
                id: "minimal-endpoint",
                label: "minimal endpoint",
                status: Status::Measured,
                seconds: Some(0.0004),
                detail: "50 GET /healthz samples".to_string(),
            },
            BaselinePoint::skipped(
                "supervised-restart",
                "supervised restart",
                "not measured: the endpoint could not be sampled",
            ),
        ];
        report_json(
            &sample_identity(),
            "source-sha",
            "2026-10-29T00:00:00Z",
            &points,
        )
    }

    #[test]
    fn a_well_formed_report_validates_and_keeps_point_order() {
        let report = sample_report();
        validate_report(&report).expect("the sample report is valid");
        let ids: Vec<&str> = report["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|point| point["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, BASELINE_POINT_IDS.to_vec());
        assert!(
            report["points"][5]["seconds"].is_null(),
            "skipped carries no number"
        );
        assert_eq!(report["points"][5]["status"], "skipped");
        assert_eq!(report["schema"], BASELINE_SCHEMA);
    }

    #[test]
    fn validation_refuses_a_measured_point_without_a_duration() {
        let mut report = sample_report();
        report["points"][0]["seconds"] = serde_json::Value::Null;
        let error = validate_report(&report).expect_err("a measured point needs seconds");
        assert!(error.contains("carries no seconds"), "{error}");
    }

    #[test]
    fn validation_refuses_a_blocked_point_that_carries_a_duration() {
        let mut report = sample_report();
        report["points"][4]["status"] = serde_json::json!("blocked");
        let error = validate_report(&report).expect_err("blocked must not carry a number");
        assert!(error.contains("carries a duration"), "{error}");
    }

    #[test]
    fn validation_refuses_a_missing_point() {
        let mut report = sample_report();
        report["points"].as_array_mut().unwrap().pop();
        let error = validate_report(&report).expect_err("all six points are required");
        assert!(error.contains("supervised-restart"), "{error}");
        assert!(error.contains("missing"), "{error}");
    }

    /// The speed-ambition ledger (ADR 0030 §6-7): every published claim names
    /// the publisher-rule fields, a `measured` claim's evidence exists in the
    /// tree, and the three W17 entries cannot disappear.
    #[test]
    fn the_performance_ledger_is_well_formed_and_its_evidence_exists() {
        let root = crate::root_dir();
        let path = root.join("conformance/performance-ledger.toml");
        let raw = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()));
        let parsed: toml::Value = raw.parse().expect("the ledger parses as TOML");
        assert_eq!(
            parsed.get("schema").and_then(|value| value.as_integer()),
            Some(1),
            "the ledger carries schema = 1"
        );
        let entries = parsed
            .get("entry")
            .and_then(|value| value.as_array())
            .expect("the ledger carries [[entry]] tables");
        let required = [
            "W6-WINDOWS-DEV-LOOP",
            "PERF-003-ROUTER-EQUIVALENCE",
            "PERF-004-ZERO-ALLOCATION",
        ];
        let mut seen = std::collections::BTreeSet::new();
        for entry in entries {
            let id = entry
                .get("id")
                .and_then(|value| value.as_str())
                .expect("id");
            assert!(seen.insert(id.to_string()), "duplicate ledger id {id}");
            for field in [
                "gate",
                "workload",
                "component",
                "baseline",
                "hardware",
                "measurement_boundary",
                "profile",
                "reason",
            ] {
                assert!(
                    entry
                        .get(field)
                        .and_then(|value| value.as_str())
                        .map(|text| !text.trim().is_empty())
                        .unwrap_or(false),
                    "{id}: {field} must be non-empty (the publisher rule names every field)"
                );
            }
            let status = entry
                .get("status")
                .and_then(|value| value.as_str())
                .expect("status");
            match status {
                "measured" => {
                    let evidence = entry
                        .get("evidence")
                        .and_then(|value| value.as_str())
                        .filter(|text| !text.trim().is_empty())
                        .unwrap_or_else(|| {
                            panic!("{id}: a measured claim must name its evidence file")
                        });
                    assert!(
                        root.join(evidence).is_file(),
                        "{id}: evidence {evidence} must exist in the tree"
                    );
                }
                "open" | "not-applicable" => {}
                other => panic!("{id}: unknown status {other:?}"),
            }
            if let Some(evidence) = entry.get("evidence").and_then(|value| value.as_str()) {
                assert!(
                    root.join(evidence).is_file(),
                    "{id}: evidence {evidence} must exist in the tree"
                );
            }
        }
        for id in required {
            assert!(seen.contains(id), "the W17 entry {id} must stay registered");
        }
    }

    #[test]
    fn percentiles_use_nearest_rank() {
        assert_eq!(percentile(&[], 0.5), None);
        assert_eq!(percentile(&[10.0, 20.0, 30.0, 40.0], 0.50), Some(20.0));
        let hundred: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(percentile(&hundred, 0.50), Some(50.0));
        assert_eq!(percentile(&hundred, 0.95), Some(95.0));
    }
}
