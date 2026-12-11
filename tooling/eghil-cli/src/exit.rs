//! Stable, documented process exit codes for the `kelson` CLI.
//!
//! Before this module, every command returned either `ExitCode::SUCCESS` or
//! `ExitCode::FAILURE` and usage errors returned **success**. A script could not
//! distinguish "created the app" from "printed a usage banner", and `kelson
//! bogus` exited 0, so a CI step calling a mistyped command silently passed.
//!
//! The codes below are a public contract: they are documented in
//! `tooling/kelson-cli/CLI-REFERENCE.md` and are asserted by tests in
//! `tests/cli_tests.rs`. Adding a code is an API change; renumbering is a
//! breaking change.

/// The command completed and did what was asked.
pub const OK: u8 = 0;
/// The command line was wrong: unknown command, missing argument, bad flag,
/// mutually exclusive flags, or a value that fails parsing.
///
/// This is the code `clap` itself uses for usage errors, so help/usage failures
/// and our own validation failures agree.
pub const USAGE: u8 = 2;
/// The command is recognised but not implemented, or the named thing was not
/// found. The JSON payload says `"implementation_status": "NOT_IMPLEMENTED"`
/// so a caller can tell the two apart without parsing the message.
pub const NOT_IMPLEMENTED_OR_NOT_FOUND: u8 = 3;
/// The command refused to run because doing so would destroy or escape data:
/// a non-empty destination, a foreign `Cargo.toml`, a name with a path
/// separator, or a target that resolves outside the intended parent.
pub const REFUSED: u8 = 4;
/// A required dependency of the check is missing: no toolchain, no
/// `application.toml`, an unset or malformed `DATABASE_URL`/`APP_KEY`, or a
/// `wasm32-wasip1` target that is not installed.
pub const DEPENDENCY_MISSING: u8 = 5;
/// Verification ran and failed: a signature did not check out, a digest did not
/// match, or a manifest that was supposed to be signed was not.
pub const VERIFICATION_FAILED: u8 = 6;

/// Map a code to the `std::process::ExitCode` the runtime wants.
pub fn code(value: u8) -> std::process::ExitCode {
    std::process::ExitCode::from(value)
}
