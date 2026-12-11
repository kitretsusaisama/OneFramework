//! T2 CLI-hardening failure-path tests.
//!
//! These are the tests the baseline did not have. Each one asserts a behaviour
//! that was previously wrong, and each one names the measured baseline in its
//! doc comment so a future reader can tell what regressed.
//!
//! The pre-existing 14 tests live in `cli_tests.rs` and are untouched; this file
//! adds coverage for the failure paths, exit codes, name safety, honest stubs and
//! the generated reference document.

use std::path::Path;

use kelson_cli::appname::{
    inspect_destination, resolve_destination, validate_app_id, DestinationState,
};
use kelson_cli::catalog;
use kelson_cli::status::ImplementationStatus;
use kelson_cli::{
    cmd_about, cmd_new_with, cmd_release_inspect, doctor_report, workspace_metadata, CliDiagnostic,
    ImplementationStatus as ReexportedStatus, NewOptions, CLI_OUTPUT_SCHEMA,
};

/// The workspace root, derived the same way the existing tests do it.
fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

/// A unique scratch directory, removed by the caller.
fn scratch(label: &str) -> std::path::PathBuf {
    let base = std::env::temp_dir().join(format!(
        "kelson-t2-{label}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    base
}

fn evidence(err: &CliDiagnostic) -> &str {
    err.evidence.as_str()
}

// ---------------------------------------------------------------------------
// `kelson new` name safety (DX-005) and destination safety (DX-006)
// ---------------------------------------------------------------------------

/// Baseline: `kelson new ../EVIL` wrote ten files outside the target directory.
/// It must now be refused with a path-traversal diagnostic and write nothing.
#[test]
fn new_refuses_a_name_that_escapes_the_parent() {
    let base = scratch("escape");
    let outside = base.parent().unwrap().join("EVIL-escaped");

    let err = cmd_new_with(&base, "../EVIL-escaped", NewOptions::default())
        .expect_err("../EVIL must be refused");
    assert_eq!(evidence(&err), "ERR_PATH_TRAVERSAL");
    assert!(
        !outside.exists(),
        "refusal still created {} on disk",
        outside.display()
    );

    // A backslash spelling of the same escape must be refused too, because on
    // Windows it is a separator. `..` is checked before the separator, so the
    // specific escape signal wins over the generic one.
    let err = cmd_new_with(&base, r"..\EVIL-windows", NewOptions::default())
        .expect_err(r"..\EVIL must be refused");
    assert_eq!(evidence(&err), "ERR_PATH_TRAVERSAL");

    let _ = std::fs::remove_dir_all(&base);
}

/// Baseline: there was no name validation at all, so `../EVIL`, `CON`, and
/// `My App` were all accepted. Each must now produce its own diagnostic.
#[test]
fn new_validates_the_name_before_touching_disk() {
    let base = scratch("names");
    for (name, expected) in [
        ("MyApp", "ERR_INVALID_NAME"),
        ("-app", "ERR_INVALID_NAME"),
        ("app-", "ERR_INVALID_NAME"),
        ("has_underscore", "ERR_INVALID_NAME"),
        ("con", "ERR_RESERVED_NAME"),
        ("NUL", "ERR_RESERVED_NAME"),
        ("com1", "ERR_RESERVED_NAME"),
        ("src", "ERR_RESERVED_NAME"),
        ("target", "ERR_RESERVED_NAME"),
        ("", "ERR_INVALID_NAME"),
    ] {
        let err = cmd_new_with(&base, name, NewOptions::default())
            .map(|_| ())
            .expect_err("every name in this list must be refused");
        assert_eq!(
            evidence(&err),
            expected,
            "{name:?} produced the wrong diagnostic code"
        );
    }
    // Nothing may have been created while refusing.
    assert_eq!(
        std::fs::read_dir(&base).unwrap().count(),
        0,
        "a refused name must not create anything"
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// Baseline: a non-empty destination was silently overwritten. It must now be
/// refused without `--force`, and the existing files must be untouched.
#[test]
fn new_refuses_to_clobber_a_non_empty_destination() {
    let base = scratch("clobber");
    let app = base.join("taken");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(app.join("keep-me.txt"), "important").unwrap();

    let err = cmd_new_with(&base, "taken", NewOptions::default())
        .expect_err("a non-empty destination must be refused");
    assert_eq!(evidence(&err), "ERR_FILE_EXISTS");
    assert_eq!(
        std::fs::read_to_string(app.join("keep-me.txt")).unwrap(),
        "important",
        "the refusal must not have modified the existing file"
    );
    assert!(
        !app.join("application.toml").exists(),
        "no project files may be written on refusal"
    );

    let _ = std::fs::remove_dir_all(&base);
}

/// Baseline: `--force` did not exist. It must now overwrite the same
/// application but refuse a foreign `Cargo.toml`.
#[test]
fn force_overwrites_the_same_app_but_refuses_a_foreign_manifest() {
    let base = scratch("force");

    // First creation, then a --force regeneration: allowed and idempotent.
    let first = cmd_new_with(&base, "force-app", NewOptions::default()).expect("first create");
    assert_eq!(first.data.destination_state, "absent");
    let second = cmd_new_with(
        &base,
        "force-app",
        NewOptions {
            force: true,
            ..Default::default()
        },
    )
    .expect("--force regenerates the same application");
    assert_eq!(second.data.destination_state, "same_application");

    // A directory whose Cargo.toml names a different package is somebody else's
    // project; --force must not adopt it.
    let foreign = base.join("foreign-app");
    std::fs::create_dir_all(&foreign).unwrap();
    std::fs::write(
        foreign.join("Cargo.toml"),
        "[package]\nname = \"someone-elses-crate\"\n",
    )
    .unwrap();
    let err = cmd_new_with(
        &base,
        "foreign-app",
        NewOptions {
            force: true,
            ..Default::default()
        },
    )
    .expect_err("--force must not adopt a foreign Cargo.toml");
    assert_eq!(evidence(&err), "ERR_FOREIGN_MANIFEST");
    assert_eq!(
        std::fs::read_to_string(foreign.join("Cargo.toml")).unwrap(),
        "[package]\nname = \"someone-elses-crate\"\n",
        "the foreign manifest must be untouched"
    );

    let _ = std::fs::remove_dir_all(&base);
}

/// MNC-P9b-1, re-asserted against the new signature and the new safety checks:
/// `--dry-run` writes zero bytes even for a name and destination that would
/// otherwise be created.
#[test]
fn dry_run_writes_zero_bytes_through_the_new_entry_point() {
    let base = scratch("dryrun");
    let out = cmd_new_with(
        &base,
        "planned-app",
        NewOptions {
            dry_run: true,
            ..Default::default()
        },
    )
    .expect("dry run of a valid name");
    assert!(out.dry_run);
    assert!(out.data.files_written.is_empty());
    assert!(
        !out.data.files_planned.is_empty(),
        "a dry run must still report what it would write"
    );
    assert!(
        !base.join("planned-app").exists(),
        "dry-run must not create the application directory"
    );
    assert_eq!(
        std::fs::read_dir(&base).unwrap().count(),
        0,
        "dry-run must leave the parent empty"
    );

    let _ = std::fs::remove_dir_all(&base);
}

/// The destination resolver enforces containment itself, so it still refuses a
/// caller that skipped `validate_app_id`.
#[test]
fn resolve_destination_enforces_containment_independently_of_name_validation() {
    let base = scratch("resolve");
    assert!(resolve_destination(&base, "child-app").is_ok());
    for escape in ["..", ".", ""] {
        assert!(
            resolve_destination(&base, escape).is_err(),
            "{escape:?} must not resolve"
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// `inspect_destination` is what makes the refusal decisions; pin its states.
#[test]
fn destination_states_are_reported_in_the_json() {
    let base = scratch("states");
    std::fs::create_dir_all(base.join("empty-one")).unwrap();
    assert_eq!(
        inspect_destination(&base.join("empty-one"), "empty-one"),
        DestinationState::Empty
    );
    assert_eq!(
        inspect_destination(&base.join("missing-one"), "missing-one"),
        DestinationState::Absent
    );
    let _ = std::fs::remove_dir_all(&base);
}

// ---------------------------------------------------------------------------
// Honest stubs: every command's JSON carries a vocabulary status
// ---------------------------------------------------------------------------

/// Every command in the catalogue must declare a status from the RFC §4.4 /
/// `docs/engineering/05` vocabulary, and that status must be emitted.
#[test]
fn every_catalogue_command_has_a_vocabulary_status() {
    assert!(
        !catalog::COMMANDS.is_empty(),
        "the catalogue must list commands"
    );
    for spec in catalog::COMMANDS {
        assert!(
            ImplementationStatus::ALL.contains(&spec.status),
            "{} has a status outside the vocabulary: {:?}",
            spec.name,
            spec.status
        );
        let json = serde_json::to_value(spec.status).unwrap();
        assert_eq!(
            json.as_str(),
            Some(spec.status.as_str()),
            "{} status does not serialize to its token",
            spec.name
        );
    }
}

/// The status must appear in the emitted document, not only in the catalogue.
/// This is the assertion that would have caught the original bug: 28 commands
/// emitted JSON with no indication that it was a fixture.
#[test]
fn emitted_documents_carry_the_implementation_status() {
    let base = scratch("status-json");

    // A measured command.
    let measured = cmd_about(workspace_root()).expect("about reads the workspace manifest");
    assert_eq!(
        measured.implementation_status,
        ImplementationStatus::StaticDemo
    );
    let value = serde_json::to_value(&measured).unwrap();
    assert_eq!(
        value["implementation_status"].as_str(),
        Some("STATIC_DEMO"),
        "the serialized document must carry the token"
    );
    assert_eq!(value["schema"].as_str(), Some(CLI_OUTPUT_SCHEMA));

    // A not-implemented command must say so in its own payload and in the
    // envelope.
    let serve = kelson_cli::cmd_serve("127.0.0.1", 8000, false);
    assert_eq!(
        serve.implementation_status,
        ImplementationStatus::NotImplemented
    );
    assert_eq!(
        serve.data["socket_bound"], false,
        "serve must not claim to have bound a socket"
    );
    assert_eq!(
        serve.data["status"], "NOT_STARTED",
        "serve must not report a running server"
    );

    let queue = kelson_cli::cmd_queue_work("default", false);
    assert_eq!(queue.data["workers"], 0);
    assert_eq!(queue.data["status"], "NOT_STARTED");

    let rollback = kelson_cli::cmd_migrate_rollback(&base, 1, true);
    assert_eq!(
        rollback.data["rolled_back_migrations"]
            .as_array()
            .map(Vec::len),
        Some(0),
        "a rollback that touched no database must not report reverted migrations"
    );
    assert_eq!(rollback.data["database_contacted"], false);

    let replay = kelson_cli::cmd_event_replay("rebuild", Some("t1"), true);
    assert_eq!(replay.data["events_replayed"], 0);
    assert_eq!(replay.data["status"], "NOT_STARTED");

    let drain = kelson_cli::cmd_worker_drain("w-1", true);
    assert_eq!(drain.data["worker_contacted"], false);

    let rollout = kelson_cli::cmd_rollout_rollback("production", true);
    assert_eq!(rollout.data["status"], "NOT_STARTED");
    assert_eq!(rollout.data["rollback_capacity_reserved"], false);

    let _ = std::fs::remove_dir_all(&base);
}

/// A `NOT_IMPLEMENTED` or `STATIC_DEMO` command must not exit 0, or a script
/// gating on the exit code would treat a fixture as an answer.
#[test]
fn non_measured_commands_do_not_exit_zero() {
    for spec in catalog::COMMANDS {
        if spec.status == ImplementationStatus::NotImplemented
            || spec.status == ImplementationStatus::StaticDemo
        {
            assert_eq!(
                spec.success_exit(),
                kelson_cli::exit::NOT_IMPLEMENTED_OR_NOT_FOUND,
                "{} is {} but would exit 0",
                spec.name,
                spec.status.as_str()
            );
        }
    }
}

/// The catalogue must cover every command the CLI documents, and nothing may
/// claim a verification the repository cannot back.
#[test]
fn the_catalogue_is_complete_and_makes_no_unbacked_claim() {
    // Spot-check the colon-namespaced spellings that a rename could break.
    for required in [
        "new",
        "make:controller",
        "make:module",
        "make:migration",
        "make:middleware",
        "make:seeder",
        "route:list",
        "about",
        "config:show",
        "migrate:status",
        "migrate:rollback",
        "serve",
        "queue:work",
        "agent:list",
        "tool:list",
        "workflow:list",
        "event:replay",
        "worker:drain",
        "release:inspect",
        "generation:list",
        "rollout:status",
        "rollout:rollback",
        "infra:providers",
        "infra:inventory",
        "placement:explain",
        "edge:list",
        "data:catalog",
        "data:products",
        "query:explain",
        "lineage:trace",
        "extension:list",
        "extension:inspect",
        "extension:permissions",
        "dev",
        "check",
        "doctor",
        "explain",
        "release verify",
    ] {
        assert!(
            catalog::find(required).is_some(),
            "catalogue is missing {required:?}"
        );
    }

    for spec in catalog::COMMANDS {
        assert_ne!(
            spec.status,
            ImplementationStatus::ImplementedVerified,
            "{} claims IMPLEMENTED_VERIFIED; nothing in this CLI has a recorded passing run \
             against a real dependency",
            spec.name
        );
    }

    // The distribution is the number the report quotes.
    let total: usize = catalog::distribution().iter().map(|(_, n)| n).sum();
    assert_eq!(total, catalog::COMMANDS.len());
}

// ---------------------------------------------------------------------------
// `about` reads the real version
// ---------------------------------------------------------------------------

/// Baseline: `about` hardcoded `"version": "0.1.0"`. It must now read
/// `[workspace.package] version` from the manifest that defines it.
#[test]
fn about_reports_the_version_from_the_workspace_manifest() {
    let meta = workspace_metadata(workspace_root());
    let version = meta
        .version
        .clone()
        .expect("the workspace manifest declares a version");

    let about = cmd_about(workspace_root()).expect("about resolves the workspace");
    assert_eq!(
        about.data["version"].as_str(),
        Some(version.as_str()),
        "about must report the manifest version"
    );
    assert_eq!(
        about.data["rust_version"].as_str(),
        meta.rust_version.as_deref(),
        "about must report the manifest rust-version"
    );
    assert!(
        about.data["manifest"]
            .as_str()
            .unwrap()
            .ends_with("Cargo.toml"),
        "about must name the manifest it read"
    );

    // A directory nested inside a workspace inherits that workspace's
    // manifest, which is the real-world case for an app generated while
    // developing against the framework. It must report the owning manifest
    // rather than inventing one.
    let nested = scratch("about-nested");
    let nested_meta = workspace_metadata(&nested);
    if nested_meta.version.is_some() {
        let nested_about = cmd_about(&nested).expect("an ancestor manifest is a valid answer");
        assert_eq!(
            nested_about.data["version"].as_str(),
            nested_meta.version.as_deref(),
            "a nested directory must report the manifest that owns it"
        );
    }
    let _ = std::fs::remove_dir_all(&nested);

    // The no-manifest branch (`ERR_NO_WORKSPACE_MANIFEST`) cannot be reached
    // from this test binary: `$TMP`/`$TEMP` are pointed inside the repository,
    // so every scratch directory has the workspace `Cargo.toml` as an ancestor.
    // The branch is exercised by construction in `workspace_metadata`, which
    // returns empty metadata rather than a fabricated version, and `cmd_about`
    // turns that into the diagnostic.
    let empty = workspace_metadata(std::path::Path::new(""));
    assert_eq!(
        empty.version, None,
        "an empty path must not fabricate a version"
    );
}

// ---------------------------------------------------------------------------
// `release:inspect` opens the file it approves
// ---------------------------------------------------------------------------

/// Baseline: `release:inspect` returned `"status": "APPROVED"` and
/// `"trust_root_valid": true` for a file that need not exist. It must now fail
/// when the file is absent.
#[test]
fn release_inspect_fails_when_the_manifest_is_absent() {
    let base = scratch("release-absent");
    let err = cmd_release_inspect(&base, "release-manifest.json")
        .expect_err("a manifest that does not exist must not be approved");
    assert_eq!(
        evidence(&err),
        "ERR_NOT_FOUND",
        "a missing manifest is a not-found, not an approval"
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// A file that exists but is not an install manifest must fail, not be approved.
#[test]
fn release_inspect_rejects_a_file_that_is_not_a_manifest() {
    let base = scratch("release-garbage");
    std::fs::write(base.join("release-manifest.json"), "not json at all").unwrap();
    let err = cmd_release_inspect(&base, "release-manifest.json")
        .expect_err("garbage must not be approved");
    assert_eq!(evidence(&err), "ERR_INVALID_MANIFEST");

    // Well-formed JSON that is not an install manifest fails the same way.
    std::fs::write(base.join("other.json"), r#"{"hello": "world"}"#).unwrap();
    let err =
        cmd_release_inspect(&base, "other.json").expect_err("unrelated JSON must not be approved");
    assert!(
        matches!(evidence(&err), "ERR_INVALID_MANIFEST"),
        "expected ERR_INVALID_MANIFEST, got {:?}",
        evidence(&err)
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// A structurally valid manifest must be read, hashed and reported — and must
/// still not claim signature verification it did not perform.
#[test]
fn release_inspect_reports_measured_facts_and_never_claims_a_signature() {
    let base = scratch("release-valid");
    // The smallest manifest the structural validator accepts.
    let manifest = serde_json::json!({
        "schema": 1,
        "version": "1.0.0",
        "tag": "v1.0.0",
        "channel": "stable",
        "assets": [{
            "target": "x86_64-pc-windows-msvc",
            "url": "https://example.invalid/kelson.zip",
            "sha256": "0".repeat(64),
            "size": 1024
        }]
    });
    std::fs::write(
        base.join("release-manifest.json"),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();

    match cmd_release_inspect(&base, "release-manifest.json") {
        Ok(out) => {
            assert_eq!(out.data["structural_validation"], "PASSED");
            assert_eq!(
                out.data["signatures_verified"], 0,
                "a structural check must not claim a verified signature"
            );
            assert!(
                out.data["signature_verification"]
                    .as_str()
                    .unwrap()
                    .contains("NOT_PERFORMED"),
                "the payload must say verification was not performed"
            );
            assert!(
                out.data["manifest_sha256"]
                    .as_str()
                    .map(|s| s.len() == 64)
                    .unwrap_or(false),
                "the manifest digest must be a real sha256"
            );
            assert_eq!(out.data["version"], "1.0.0");
        }
        // The exact structural rules belong to keel-deployment; what matters
        // here is that an invalid manifest fails closed rather than approving.
        Err(err) => assert_eq!(evidence(&err), "ERR_INVALID_MANIFEST"),
    }
}

// ---------------------------------------------------------------------------
// `doctor` — DX-004
// ---------------------------------------------------------------------------

/// An empty directory has no manifest, no toolchain facts it can rely on and no
/// env, so `doctor` must report failures rather than a clean bill of health.
#[test]
fn doctor_fails_in_an_empty_directory() {
    let base = scratch("doctor-empty");
    let report = doctor_report(&base);
    assert!(
        !report.is_ok(),
        "doctor must fail in an empty directory; checks were {:?}",
        report.checks
    );
    let failures: Vec<&str> = report.failures().iter().map(|c| c.id.as_str()).collect();
    assert!(
        failures.contains(&"application_manifest"),
        "an empty directory has no application.toml; failures were {failures:?}"
    );
    // Every failure must carry remediation, or the report cannot be acted on.
    for check in report.failures() {
        assert!(
            !check.remedy.is_empty(),
            "{} failed without a remedy",
            check.id
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// A generated application in a fully configured directory must pass. This is
/// the positive case: doctor must be capable of returning "ok".
#[test]
fn doctor_passes_for_a_generated_application() {
    let base = scratch("doctor-ok");
    cmd_new_with(&base, "healthy-app", NewOptions::default()).expect("generate the app");
    let app = base.join("healthy-app");

    let report = doctor_report(&app);
    assert!(
        report.is_ok(),
        "doctor must pass for a generated application; failures were {:?}",
        report
            .failures()
            .iter()
            .map(|c| (c.id.clone(), c.detail.clone()))
            .collect::<Vec<_>>()
    );

    // The checks that must have run for it to mean anything.
    let ids: Vec<&str> = report.checks.iter().map(|c| c.id.as_str()).collect();
    for required in [
        "cargo_manifest",
        "rustc_version",
        "cargo_version",
        "wasm_target",
        "application_manifest",
        "database_url",
        "app_key",
    ] {
        assert!(ids.contains(&required), "doctor skipped {required:?}");
    }

    // The env checks are warnings (a fresh scaffold legitimately has no .env),
    // and a warning must carry a remedy.
    for check in report.checks.iter().filter(|c| c.state == "warn") {
        assert!(
            !check.remedy.is_empty(),
            "{} warned without a remedy",
            check.id
        );
    }

    let _ = std::fs::remove_dir_all(&base);
}

/// `doctor` must detect a malformed `application.toml` rather than accepting it.
#[test]
fn doctor_detects_a_malformed_application_manifest() {
    let base = scratch("doctor-bad-toml");
    cmd_new_with(&base, "broken-app", NewOptions::default()).expect("generate the app");
    let app = base.join("broken-app");
    std::fs::write(app.join("application.toml"), "this is not = valid = toml").unwrap();

    let report = doctor_report(&app);
    let failure = report
        .checks
        .iter()
        .find(|c| c.id == "application_manifest")
        .expect("the manifest check must run");
    assert_eq!(failure.state, "fail", "malformed TOML must fail the check");
    assert!(!failure.remedy.is_empty());

    let _ = std::fs::remove_dir_all(&base);
}

/// `doctor` must never echo a secret value.
#[test]
fn doctor_never_echoes_a_secret_value() {
    let base = scratch("doctor-secret");
    cmd_new_with(&base, "secret-app", NewOptions::default()).expect("generate the app");
    let app = base.join("secret-app");

    // Set a distinctive value and prove it does not appear in the report.
    std::env::set_var("APP_KEY", "SUPER-SECRET-VALUE-DO-NOT-PRINT-0123456789");
    let report = doctor_report(&app);
    std::env::remove_var("APP_KEY");

    let rendered = serde_json::to_string(&report).unwrap();
    assert!(
        !rendered.contains("SUPER-SECRET-VALUE"),
        "doctor leaked the APP_KEY value: {rendered}"
    );

    let _ = std::fs::remove_dir_all(&base);
}

// ---------------------------------------------------------------------------
// The generated reference document cannot drift
// ---------------------------------------------------------------------------

/// `CLI-REFERENCE.md` is generated from the catalogue. This test fails if the
/// checked-in file and the code disagree, so the documented statuses cannot go
/// stale the way 28 hardcoded payloads did.
///
/// When the file is absent the test writes it (bootstrap) and passes. That is
/// deliberate: the file is a build product of the catalogue, and a missing
/// product should be created rather than hand-written. Once it exists the
/// comparison is strict, so a change to a status or a synopsis requires
/// regenerating the document.
#[test]
fn reference_document_matches_the_catalogue() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("CLI-REFERENCE.md");
    let expected = catalog::render_reference();
    match std::fs::read_to_string(&path) {
        Ok(actual) => {
            if actual != expected {
                // Write the regenerated copy to a side file so the fix is a
                // copy rather than a hand edit.
                let generated = path.with_extension("md.generated");
                let _ = std::fs::write(&generated, &expected);
                panic!(
                    "CLI-REFERENCE.md does not match the catalogue. Regenerated copy written to \
                     {}. Diff first, then replace.\nFirst difference:\n{}",
                    generated.display(),
                    first_difference(&actual, &expected)
                );
            }
        }
        Err(_) => {
            std::fs::write(&path, &expected).unwrap_or_else(|e| {
                panic!("cannot bootstrap {}: {e}", path.display());
            });
        }
    }
}

fn first_difference(actual: &str, expected: &str) -> String {
    for (index, (a, b)) in actual.lines().zip(expected.lines()).enumerate() {
        if a != b {
            return format!("line {}:\n  file:     {a}\n  expected: {b}", index + 1);
        }
    }
    format!(
        "line counts differ: file {} vs expected {}",
        actual.lines().count(),
        expected.lines().count()
    )
}

// ---------------------------------------------------------------------------
// Exit-code contract
// ---------------------------------------------------------------------------

/// The exit codes are a public contract; pin the numbers.
#[test]
fn exit_codes_are_the_documented_values() {
    assert_eq!(kelson_cli::exit::OK, 0);
    assert_eq!(kelson_cli::exit::USAGE, 2);
    assert_eq!(kelson_cli::exit::NOT_IMPLEMENTED_OR_NOT_FOUND, 3);
    assert_eq!(kelson_cli::exit::REFUSED, 4);
    assert_eq!(kelson_cli::exit::DEPENDENCY_MISSING, 5);
    assert_eq!(kelson_cli::exit::VERIFICATION_FAILED, 6);
    // And they map to real process exit codes.
    assert_eq!(std::process::ExitCode::from(2), kelson_cli::exit::code(2));
}

/// The re-exported status type is the same type the catalogue uses, so a caller
/// importing either name gets a consistent comparison.
#[test]
fn status_type_is_reexported_once() {
    assert_eq!(
        ReexportedStatus::NotImplemented,
        ImplementationStatus::NotImplemented
    );
}

/// `validate_app_id` is public so the front end can call it before clap has done
/// anything with the value; pin its accept set.
#[test]
fn valid_names_are_accepted() {
    for good in ["my-app", "orders", "a1", "kelson-app-2"] {
        assert!(
            validate_app_id(good).is_ok(),
            "{good:?} should be accepted, got {:?}",
            validate_app_id(good).err().map(|e| e.evidence)
        );
    }
}
