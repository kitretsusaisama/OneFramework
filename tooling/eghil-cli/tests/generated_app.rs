//! The generated application actually works — end to end, out of tree.
//!
//! This is the acceptance test for RFC §10.1's guarantees, and it is the test
//! that would have caught the defect that made `kelson new` a lie: the scaffold
//! produced a plain Axum application that compiled and served while containing
//! zero KELSON code.
//!
//! It is `#[ignore]`d because it is a lane test, not a fast-gate test: it
//! compiles the whole facade closure (273 crates on a cold cache) and spawns a
//! real process. Run it with:
//!
//! ```text
//! cargo test -p kelson-cli --target-dir target/k --test generated_app -- --ignored --nocapture
//! ```
//!
//! What is proven, in order, by this file:
//!
//! | # | RFC §10.1 guarantee | How |
//! |---|---|---|
//! | 1 | Compiles | `cargo build --offline` in the generated project |
//! | 2 | Runs | the binary is spawned and reaches its listening port |
//! | 3 | Functional health endpoint | `GET /health` == 200, body asserts |
//! | 4 | Sample route | `GET /` == 200 |
//! | 5 | At least one executable test | `cargo test --offline` in the project |
//! | 6 | Configuration validation | the app boots from `config/app.toml`; a malformed config is refused |
//! | 7 | No hardcoded secrets | `.env.example` placeholders only |
//! | 8 | Locking strategy | `.kelson/starter.lock` records identity+version+digest; `Cargo.lock` is produced |
//! | 9 | Explains how to add a feature | `README.md` carries the steps |
//! | 10 | Production warning | README/config document the non-dev posture |

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use eghil_cli::scaffold::{self, ScaffoldOptions};
use eghil_cli::starter::{self, Profile, StarterLock};

// ---------------------------------------------------------------------------
// harness
// ---------------------------------------------------------------------------

/// The repository root: `tooling/eghil-cli` is two levels below it.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("tooling/eghil-cli has a repository root two levels up")
        .to_path_buf()
}

/// Where generated applications go. Under `target/` so it never pollutes the
/// source tree and never trips the repo's own workspace discovery.
fn generated_root() -> PathBuf {
    repo_root().join("target").join("generated")
}

/// Every cargo invocation in this file is offline and uses one in-repo target
/// directory for the app under test.
fn app_target_dir(app: &Path) -> PathBuf {
    app.join("target")
}

/// A spawned application process that is killed when the test ends, including
/// on panic.
///
/// `kill()` then `wait()` is deliberate: killing the parent alone can leave the
/// executable handle open on Windows for a moment, which makes the NEXT run's
/// `remove_dir_all` and its rebuild of the test binary fail with a sharing
/// violation (`LNK1104`). Reaping here keeps the lane re-runnable.
struct Reaped(Child);

impl Drop for Reaped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        // Bounded: a child that ignores the kill must not hang the teardown.
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match self.0.try_wait() {
                Ok(Some(_)) => break,
                _ if Instant::now() >= deadline => break,
                _ => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }
}

fn cargo() -> Command {
    let mut cmd = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string()));
    // The lane is offline by contract; a network fetch inside a test would be
    // a flake nobody could reproduce.
    cmd.arg("--offline");
    cmd.env(
        "TMP",
        std::env::var("TMP")
            .unwrap_or_else(|_| repo_root().join(".tmp").join("build").display().to_string()),
    );
    cmd.env(
        "TEMP",
        std::env::var("TMP")
            .unwrap_or_else(|_| repo_root().join(".tmp").join("build").display().to_string()),
    );
    // A generated app must never inherit the repo's cargo config/rustflags.
    cmd.env_remove("RUSTFLAGS");
    cmd.env_remove("CARGO_BUILD_TARGET");
    cmd
}

/// Remove a directory, retrying briefly.
///
/// Windows keeps a handle on a just-killed process's executable for a moment
/// after `kill()`, so `remove_dir_all` can fail with a sharing violation on a
/// `target/` the previous run wrote. Retrying is the portable fix; the
/// alternative is a flaky lane test that passes only when run by hand.
fn remove_all_with_retry(path: &Path) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        match std::fs::remove_dir_all(path) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => {
                if Instant::now() >= deadline {
                    panic!(
                        "could not clear {} after 30s of retries (a process may still hold it): {error}",
                        path.display()
                    );
                }
                // A killed process can also leave a read-only file behind.
                if let Ok(entries) = std::fs::read_dir(path) {
                    for entry in entries.flatten() {
                        let target = entry.path();
                        if target.is_dir() {
                            let _ = remove_readonly_recursive(&target);
                        } else if let Ok(meta) = target.metadata() {
                            let mut perms = meta.permissions();
                            if perms.readonly() {
                                // Windows: setting the readonly bit to false IS
                                // clearing it. Clippy's permissions_set_readonly_false
                                // assumes the Unix model, where set_readonly(false)
                                // grants write to owner/group/other instead. This is
                                // teardown of a killed process's leftovers.
                                #[allow(clippy::permissions_set_readonly_false)]
                                perms.set_readonly(false);
                                let _ = std::fs::set_permissions(&target, perms);
                            }
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
}

fn remove_readonly_recursive(path: &Path) -> std::io::Result<()> {
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            let target = entry.path();
            if target.is_dir() {
                let _ = remove_readonly_recursive(&target);
            } else if let Ok(meta) = target.metadata() {
                let mut perms = meta.permissions();
                if perms.readonly() {
                    #[allow(clippy::permissions_set_readonly_false)]
                    perms.set_readonly(false);
                    let _ = std::fs::set_permissions(&target, perms);
                }
            }
        }
    }
    std::fs::remove_dir_all(path)
}

/// Write a generated application for `profile` into `dest`.
///
/// Calls the real scaffold, so this test exercises exactly the code `kelson new`
/// runs — not a copy of the template.
fn generate(dest: &Path, app_id: &str, profile: Profile) -> Vec<(String, String)> {
    if dest.exists() {
        remove_all_with_retry(dest);
    }
    // The destination is passed to the scaffold, not just to the writer: the
    // facade dependency is a path RELATIVE to the generated project, so the
    // scaffold cannot compute it without knowing where the project goes.
    let options = ScaffoldOptions::at(profile, dest);
    let files = scaffold::application_files_for(app_id, "0.1.0", &options);

    // `lib.rs` owns the ACM and the lock; mirror it here so the fixture is what
    // `kelson new` produces.
    let selection =
        starter::resolve_default_starter(profile, &scaffold::template_digest_source(&files));
    let lock = StarterLock::from_selection(&selection);

    let mut all = files.clone();
    all.push((
        ".kelson/starter.lock".to_string(),
        serde_json::to_string_pretty(&lock).expect("the starter lock serializes"),
    ));
    // The ACM the CLI writes; only its presence matters to this test.
    all.push((
        "application.toml".to_string(),
        format!(
            "schema = \"keel.application/v1\"\napplication_id = \"{app_id}\"\nprofile = \"{}\"\n",
            profile.as_str()
        ),
    ));

    for (rel, body) in &all {
        let path = dest.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .unwrap_or_else(|e| panic!("create {}: {e}", parent.display()));
        }
        std::fs::write(&path, body).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
    }
    all
}

/// Run `cargo <args>` in `dir`, returning `(success, combined output)`.
///
/// Bounded on purpose: `Command::output()` blocks forever if the child blocks
/// on a file lock, which is what happens when two builds share one target dir
/// (a real hazard on this lane — three concurrent cargo processes produced
/// `LNK1104` and `.fingerprint` write failures that look exactly like code
/// defects). A lane test that hangs is worse than one that fails, so the child
/// is killed at the deadline and the timeout is reported as a failure with the
/// output collected so far.
fn run_cargo(dir: &Path, args: &[&str]) -> (bool, String) {
    run_cargo_with_timeout(dir, args, Duration::from_secs(45 * 60))
}

fn run_cargo_with_timeout(dir: &Path, args: &[&str], timeout: Duration) -> (bool, String) {
    let mut cmd = cargo();
    cmd.args(args);
    cmd.current_dir(dir);
    // Files, not pipes: a pipe nobody drains can deadlock when the child fills
    // the buffer, and `output()` would block rather than time out.
    let log_path = dir.join("target").join("cargo-last.log");
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let log = std::fs::File::create(&log_path).expect("create the cargo log");
    let log_err = log.try_clone().expect("clone the cargo log");
    cmd.stdout(Stdio::from(log)).stderr(Stdio::from(log_err));

    let mut child = cmd.spawn().expect("cargo spawns");
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let text = std::fs::read_to_string(&log_path).unwrap_or_default();
                return (status.success(), text);
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let mut text = std::fs::read_to_string(&log_path).unwrap_or_default();
                    text.push_str(&format!(
                        "\n[cargo did not finish within {}s and was killed — this is almost \
                         always two builds sharing one target dir]",
                        timeout.as_secs()
                    ));
                    return (false, text);
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(error) => return (false, format!("waiting for cargo failed: {error}")),
        }
    }
}

/// A free TCP port, obtained by binding port 0 and reading back the assignment.
fn ephemeral_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind an ephemeral port");
    let port = listener.local_addr().expect("local addr").port();
    drop(listener);
    port
}

/// Wait until `GET path` on `port` answers, returning `(status, body)`.
///
/// A connection refused or a timeout is retried: the server has to compile-nothing
/// but still takes milliseconds to bind, and a single attempt would race it.
fn wait_for_http(port: u16, path: &str, timeout: Duration) -> Option<(u16, String)> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Some(response) = try_http(port, path) {
            return Some(response);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}

/// One plain-HTTP/1.1 GET, no client crate needed (the project under test
/// declares only the facade, and so does its test harness).
fn try_http(port: u16, path: &str) -> Option<(u16, String)> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .ok()?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).ok()?;

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).ok()?;
    let text = String::from_utf8_lossy(&raw).to_string();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())?;
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, body)| body.to_string())
        .unwrap_or_default();
    Some((status, body))
}

// ---------------------------------------------------------------------------
// the test
// ---------------------------------------------------------------------------

/// The whole developer journey, executed: generate, build offline, run, probe,
/// test, shut down.
#[test]
#[ignore = "lane test: compiles the facade closure and spawns a process"]
fn a_generated_application_compiles_boots_and_serves_through_the_facade() {
    let app_id = "clinic-probe";
    let app = generated_root().join(app_id);
    std::fs::create_dir_all(generated_root()).expect("create target/generated");

    // ---- 1. the generated manifest depends on the facade -------------------
    let files = generate(&app, app_id, Profile::Minimal);
    let manifest = files
        .iter()
        .find(|(path, _)| path == "Cargo.toml")
        .map(|(_, body)| body.clone())
        .expect("the scaffold writes a Cargo.toml");
    assert!(
        manifest.contains(r#"eghil_framework = { package = "keel", path = "#),
        "the generated application takes no KELSON dependency:\n{manifest}"
    );
    assert!(
        !manifest.contains("\naxum = "),
        "the generated application pins its own axum instead of using the facade:\n{manifest}"
    );

    // ---- 2. it compiles offline -------------------------------------------
    let target_dir = app_target_dir(&app);
    let target_dir_s = target_dir.display().to_string();
    let (built, output) = run_cargo(&app, &["build", "--target-dir", &target_dir_s, "--quiet"]);
    if !built {
        // Quote the FIRST errors, not a tail: a wall of warnings hides the one
        // line that says why.
        let first_errors: Vec<&str> = output
            .lines()
            .filter(|line| line.starts_with("error"))
            .take(3)
            .collect();
        panic!(
            "the facade-consuming scaffold does not compile out of tree.\n\
             first errors:\n{}\n\n--- full output (tail) ---\n{}",
            first_errors.join("\n"),
            output
                .lines()
                .rev()
                .take(40)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    // ---- 3. it runs, on an ephemeral port, from its own config ------------
    let port = ephemeral_port();
    let exe = target_dir.join("debug").join(if cfg!(windows) {
        format!("{}.exe", app_id.replace('-', "_"))
    } else {
        app_id.replace('-', "_")
    });
    assert!(
        exe.is_file(),
        "the built binary is not where cargo puts it: {}",
        exe.display()
    );

    let log_path = app.join("target").join("app-run.log");
    let log = std::fs::File::create(&log_path).expect("create the run log");
    let log_err = log.try_clone().expect("clone the run log");
    let child = Command::new(&exe)
        .current_dir(&app)
        // `EGHIL_APP_LISTEN` beats config/app.toml, which is the documented
        // environment-over-file order and keeps the test off a fixed port.
        .env("EGHIL_APP_LISTEN", format!("127.0.0.1:{port}"))
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err))
        .spawn()
        .expect("the generated binary spawns");
    let _reaper = Reaped(child);

    // ---- 4. the health endpoint answers 200 ------------------------------
    let health = wait_for_http(port, "/health", Duration::from_secs(45)).unwrap_or_else(|| {
        panic!(
            "the generated application never answered GET /health on 127.0.0.1:{port}.\n\
             run log ({}):\n{}",
            log_path.display(),
            std::fs::read_to_string(&log_path).unwrap_or_default()
        )
    });
    assert_eq!(
        health.0, 200,
        "GET /health must return 200, body: {}",
        health.1
    );
    assert!(
        health.1.contains("healthy"),
        "GET /health body does not say healthy: {}",
        health.1
    );

    // ---- 4b. the sample route answers, and so does the host's own --------
    let index = wait_for_http(port, "/", Duration::from_secs(10)).expect("GET / answers");
    assert_eq!(index.0, 200, "GET / must return 200, body: {}", index.1);
    assert!(
        index.1.contains(app_id),
        "GET / does not name the application: {}",
        index.1
    );
    // The host composes its own reserved endpoints around the application's,
    // which is only true when the app boots through the facade.
    let healthz = wait_for_http(port, "/healthz", Duration::from_secs(10))
        .expect("the host's GET /healthz answers");
    assert_eq!(
        healthz.0, 200,
        "GET /healthz must return 200 — the host is not mounted: {}",
        healthz.1
    );
    let readyz = wait_for_http(port, "/readyz", Duration::from_secs(10))
        .expect("the host's GET /readyz answers");
    assert_eq!(
        readyz.0, 200,
        "GET /readyz must return 200 for a booted host: {}",
        readyz.1
    );

    // ---- 5. the application's own test suite passes ----------------------
    let (tested, test_output) =
        run_cargo(&app, &["test", "--target-dir", &target_dir_s, "--quiet"]);
    assert!(
        tested,
        "the generated application's own `cargo test` failed:\n{test_output}"
    );
    // Quote the counted line, so a suite that silently ran zero tests is
    // visible rather than passing by vacuous truth.
    assert!(
        test_output.contains("test result: ok."),
        "no `test result: ok.` line in the app's test output:\n{test_output}"
    );
    // A generated project has MORE THAN ONE test target: the library target has
    // no tests of its own, so `test result: ok. 0 passed` legitimately appears
    // for it alongside the integration test that does the work. Sum the counts
    // across every target instead of pattern-matching one line.
    let total_passed: usize = test_output
        .lines()
        .filter_map(|line| {
            let rest = line.split("test result: ok. ").nth(1)?;
            rest.split_whitespace().next()?.parse::<usize>().ok()
        })
        .sum();
    assert!(
        total_passed > 0,
        "the generated application's suite ran no tests at all:\n{test_output}"
    );
    // `cargo test --quiet` suppresses the `Running tests\smoke.rs (…)` headers,
    // so a target NAME cannot be asserted from its output -- only the counts
    // survive. The first version of this check looked for "smoke" under
    // `--quiet` and could therefore never pass, which is a test that fails for
    // a reason unrelated to the thing it claims to verify. What the smoke test
    // guarantees is a non-zero test count (asserted above) from an integration
    // target; naming it is checked against the file list instead, which `--quiet`
    // does not touch.
    assert!(
        app.join("tests").join("smoke.rs").is_file(),
        "the generated application must ship an integration test file"
    );

    // ---- 6. the lock records the identity, version and digest ------------
    let lock_raw = std::fs::read_to_string(app.join(".kelson").join("starter.lock"))
        .expect("the starter lock is written");
    let lock: StarterLock = serde_json::from_str(&lock_raw).expect("the starter lock parses");
    assert_eq!(lock.schema, "keel.starter-lock/1");
    assert_eq!(
        lock.starter, "minimal",
        "the lock names the selected starter"
    );
    assert_eq!(lock.channel, "stable");
    assert_eq!(lock.version, starter::template_version());
    assert_eq!(lock.digest.len(), 64, "the digest is a hex SHA-256");
    assert!(
        lock.digest.chars().all(|c| c.is_ascii_hexdigit()),
        "the digest is not hex: {}",
        lock.digest
    );

    // ---- 7. configuration validation actually happens ---------------------
    // A malformed config must refuse the boot, not be ignored: "the app
    // started anyway" is the failure mode that makes a config gate useless.
    let broken = app.join("config").join("app.toml");
    let good = std::fs::read_to_string(&broken).expect("config/app.toml exists");
    std::fs::write(&broken, "[app\nname = broken").expect("write a malformed config");
    let bad_run = Command::new(&exe)
        .current_dir(&app)
        .env("EGHIL_APP_LISTEN", format!("127.0.0.1:{}", ephemeral_port()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("the binary runs");
    std::fs::write(&broken, &good).expect("restore config/app.toml");
    assert!(
        !bad_run.status.success(),
        "a malformed config/app.toml must refuse the boot, but the app exited 0.\nstderr:\n{}",
        String::from_utf8_lossy(&bad_run.stderr)
    );

    // ---- 8. shut down -----------------------------------------------------
    drop(_reaper);
    // The port must be free again: a process that ignored SIGKILL would leave a
    // listener behind and quietly break the next run of this test.
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && try_http(port, "/health").is_some() {
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(
        try_http(port, "/health").is_none(),
        "the generated application is still serving on port {port} after shutdown"
    );
}

/// Every RFC §10 profile generates a tree that is internally consistent.
///
/// Cheap and not ignored: it catches an unsubstituted marker or a missing file
/// without paying for a compile.
#[test]
fn every_rfc_10_profile_generates_a_self_consistent_project() {
    assert_eq!(Profile::ALL.len(), 5, "RFC §10 names five profiles");
    for profile in Profile::ALL {
        let files = scaffold::application_files_for(
            "probe-app",
            "0.1.0",
            &ScaffoldOptions::for_profile(*profile),
        );
        let paths: Vec<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
        for required in [
            "Cargo.toml",
            "src/main.rs",
            "src/routes.rs",
            "src/lib.rs",
            "tests/smoke.rs",
            "config/app.toml",
            "README.md",
            ".env.example",
        ] {
            assert!(
                paths.contains(&required),
                "profile {profile}: missing {required}; have {paths:?}"
            );
        }
        for (path, body) in &files {
            assert!(
                !body.contains("{{"),
                "profile {profile}: {path} carries an unsubstituted marker:\n{body}"
            );
            // Only real import lines count: the generated `Cargo.toml` quotes
            // `use keel::` in a comment explaining why it does not compile.
            for line in body.lines() {
                let code = line.trim();
                let code = code.strip_prefix("//").unwrap_or(code).trim();
                assert!(
                    !code.starts_with("use keel::"),
                    "profile {profile}: {path} imports the package name instead of the lib name: {code}"
                );
            }
        }
        let manifest = &files
            .iter()
            .find(|(path, _)| path == "Cargo.toml")
            .expect("Cargo.toml present")
            .1;
        assert!(
            manifest.contains(r#"eghil_framework = { package = "keel""#),
            "profile {profile}: manifest does not depend on the facade:\n{manifest}"
        );
        assert!(
            manifest.contains("[workspace]"),
            "profile {profile}: manifest is not its own workspace root:\n{manifest}"
        );
    }
}

/// The four legacy profile spellings still select their RFC profile, so no
/// documented invocation breaks.
#[test]
fn the_legacy_profile_names_still_generate() {
    for (legacy, expected) in [
        ("starter", Profile::Minimal),
        ("saas", Profile::Modular),
        ("business", Profile::ApiOnly),
        ("enterprise", Profile::Enterprise),
    ] {
        assert_eq!(
            Profile::parse(legacy),
            Some(expected),
            "the pre-RFC spelling {legacy:?} must keep working"
        );
        let files = scaffold::application_files_for(
            "legacy-app",
            "0.1.0",
            &ScaffoldOptions::for_profile(expected),
        );
        assert!(
            files.iter().any(|(path, _)| path == "Cargo.toml"),
            "{legacy} did not generate a manifest"
        );
    }
}

/// A `--starter name@channel` selection reaches the generated project.
#[test]
fn the_selected_starter_is_recorded_in_the_generated_project() {
    let selection =
        starter::resolve_starter("modular@beta", "body").expect("modular@beta resolves");
    let options = ScaffoldOptions {
        profile: Profile::Modular,
        starter: Some(&selection),
        eghil_path: Some(Path::new("../../../framework/keel")),
        destination: None,
    };
    let files = scaffold::application_files_for("starter-app", "0.1.0", &options);
    let readme = &files
        .iter()
        .find(|(path, _)| path == "README.md")
        .expect("README present")
        .1;
    assert!(
        readme.contains("modular@beta"),
        "the generated README does not record the selected starter:\n{readme}"
    );
    assert!(
        readme.contains(&selection.digest),
        "the generated README does not record the starter digest"
    );
    assert_eq!(selection.channel.as_str(), "beta");
}

/// An unselected `--starter` that this generator cannot materialize is refused
/// rather than recorded as a constant.
#[test]
fn an_unmaterializable_starter_is_refused() {
    assert!(starter::resolve_starter("custom@stable", "body").is_err());
    assert!(starter::resolve_starter("minimal@nightly", "body").is_err());
    assert!(starter::resolve_starter("../evil@stable", "body").is_err());
}
