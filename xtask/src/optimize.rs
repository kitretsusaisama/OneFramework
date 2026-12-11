//! `cargo xtask optimize` — the D23 cache lane for the fused one-crate
//! package.
//!
//! The honest acceleration is a *verified* build-cache record, not a faster
//! compiler: stage the fused package deterministically (`fuse`), key a record
//! on every input that can change its bytes, and skip Cargo only when the
//! record's identity and every recorded artifact re-hash. A miss always names
//! its reason; a record without artifacts is never a hit.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use eghil_deployment::cache::{self, CacheInput, CacheManifest, CacheVerdict, CachedArtifact};
use eghil_deployment::BuildProfile;

const PROFILE: &str = "release";
const STAGE_REL: &str = "target/fuse/kelson";
const BUILD_TARGET_REL: &str = "target/kf/fused";
const PACKAGE: &str = "kelson";

pub fn run(args: &[String], root: &Path) -> ExitCode {
    let options = match Options::parse(args) {
        Ok(options) => options,
        Err(message) => {
            println!("optimize [!!]: {message}");
            usage();
            return ExitCode::FAILURE;
        }
    };
    if options.help {
        usage();
        return ExitCode::SUCCESS;
    }

    let stage = options
        .stage
        .clone()
        .unwrap_or_else(|| root.join(STAGE_REL));
    let target_dir = root.join(BUILD_TARGET_REL);
    let profile = match BuildProfile::parse(PROFILE) {
        Ok(profile) => profile,
        Err(error) => {
            println!("optimize [!!]: {error}");
            return ExitCode::FAILURE;
        }
    };

    println!("kelson optimize — fused one-crate build cache (D23)");

    // Stage freshness is part of the identity: a record keyed on today's
    // sources must never be satisfied by artifacts built from yesterday's
    // staged tree. Re-fusing is deterministic and cheap; the fused build is
    // the expensive part. `--verify` alone does not re-stage, so it can check
    // an artifact that was built earlier without touching it.
    if !options.verify {
        let stage_args: Vec<String> = vec!["--out".into(), stage.to_string_lossy().to_string()];
        let staged = crate::fuse::run(&stage_args, root);
        if staged != ExitCode::SUCCESS {
            println!("optimize [!!]: staging failed; no cache record was written");
            return ExitCode::FAILURE;
        }
    } else if !stage.join("Cargo.toml").is_file() {
        println!(
            "optimize [!!]: no staged package at {} — run `cargo xtask fuse` first, or drop --verify",
            stage.display()
        );
        return ExitCode::FAILURE;
    }

    let source_digest = eghil_analyzer::devloop::tree_digest(&stage);
    let target = match &options.target_triple {
        Some(triple) => format!("{PACKAGE}@{triple}"),
        None => PACKAGE.to_string(),
    };
    let input = CacheInput {
        version: env!("CARGO_PKG_VERSION").to_string(),
        profile,
        target,
        output_dir: cache::artifact_path_text(root, &target_dir),
        features: cache::canonical_features(&options.features),
        toolchain: rustc_version(),
        source_digest,
    };
    let key = cache::cache_key(&input);

    println!(
        "  stage         {} ({})",
        stage.display(),
        if options.verify {
            "existing stage, not replaced"
        } else {
            "fresh fuse"
        }
    );
    println!(
        "  target        {} / {} → {}",
        input.target,
        profile.as_str(),
        target_dir.display()
    );
    println!("  source        {}…", short(&input.source_digest));
    println!("  key           {}…", short(&key));

    let existing = match cache::read_cache(root, &key) {
        Ok(record) => record,
        Err(error) => {
            println!("  cache         unreadable record: {error}");
            None
        }
    };
    let verdict = existing
        .as_ref()
        .map(|record| {
            let identity = cache::validate_cache(record, &input);
            match identity {
                CacheVerdict::Hit => cache::verify_artifacts(root, record),
                miss => miss,
            }
        })
        .unwrap_or_else(|| CacheVerdict::Miss("no record for this key".into()));

    if options.verify {
        match verdict {
            CacheVerdict::Hit => {
                println!("  cache         hit: record validates and every artifact re-hashes");
                println!("  result        verified");
                ExitCode::SUCCESS
            }
            CacheVerdict::Miss(reason) => {
                println!("  cache         miss: {reason}");
                println!("  result        not verified");
                ExitCode::FAILURE
            }
        }
    } else if options.no_build {
        let record = CacheManifest {
            schema: cache::CACHE_SCHEMA,
            key: key.clone(),
            input,
            artifacts: Vec::new(),
            built_unix: now_unix(),
            duration_ms: 0,
        };
        match cache::write_cache(root, &record) {
            Ok(path) => {
                println!("  cache         identity only: no build requested, no artifact claimed");
                println!("  record        {}", relative(root, &path));
                println!("  result        identity recorded (never a build hit)");
                ExitCode::SUCCESS
            }
            Err(error) => {
                println!("optimize [!!]: cannot write cache record: {error}");
                ExitCode::FAILURE
            }
        }
    } else if verdict.is_hit() {
        println!(
            "  cache         hit: identity and every recorded artifact verify — cargo skipped"
        );
        println!("  result        cached (0 cargo invocations)");
        ExitCode::SUCCESS
    } else {
        println!(
            "  cache         miss: {}",
            verdict.reason().unwrap_or("record cannot be a hit")
        );
        build_and_record(root, &stage, &target_dir, profile, &input, &key, &options)
    }
}

fn build_and_record(
    root: &Path,
    stage: &Path,
    target_dir: &Path,
    profile: BuildProfile,
    input: &CacheInput,
    key: &str,
    options: &Options,
) -> ExitCode {
    let mut command = Command::new("cargo");
    command
        .arg("build")
        .arg("--manifest-path")
        .arg(stage.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(target_dir);
    if profile == BuildProfile::Release {
        command.arg("--release");
    }
    if !options.features.is_empty() {
        command.arg("--features").arg(options.features.join(","));
    }
    if let Some(triple) = &options.target_triple {
        command.arg("--target").arg(triple);
    }
    if options.offline {
        command.arg("--offline");
    }
    println!("  build         {}", describe(&command));
    let start = Instant::now();
    let status = match command.status() {
        Ok(status) => status,
        Err(error) => {
            println!("optimize [!!]: cannot run cargo: {error}");
            return ExitCode::FAILURE;
        }
    };
    let duration_ms = start.elapsed().as_millis().min(u64::MAX as u128) as u64;
    if !status.success() {
        println!("optimize [!!]: cargo build failed ({status}); no cache record was written");
        return ExitCode::FAILURE;
    }

    let artifact = binary_path(target_dir, profile, options.target_triple.as_deref());
    let bytes = match std::fs::read(&artifact) {
        Ok(bytes) => bytes,
        Err(error) => {
            println!(
                "optimize [!!]: build succeeded but {} is unreadable: {error}; no record was written",
                artifact.display()
            );
            return ExitCode::FAILURE;
        }
    };
    let digest = eghil_deployment::sha256_hex(&bytes);
    let record = CacheManifest {
        schema: cache::CACHE_SCHEMA,
        key: key.to_string(),
        input: input.clone(),
        artifacts: vec![CachedArtifact {
            name: PACKAGE.to_string(),
            path: cache::artifact_path_text(root, &artifact),
            sha256: digest.clone(),
        }],
        built_unix: now_unix(),
        duration_ms,
    };
    println!(
        "  artifact      {} sha256={}… ({:.1}s)",
        relative(root, &artifact),
        short(&digest),
        duration_ms as f64 / 1000.0
    );
    match cache::write_cache(root, &record) {
        Ok(path) => {
            println!("  record        {}", relative(root, &path));
            println!("  result        built and recorded");
            ExitCode::SUCCESS
        }
        Err(error) => {
            println!("optimize [!!]: build succeeded but the record could not be written: {error}");
            ExitCode::FAILURE
        }
    }
}

fn binary_path(target_dir: &Path, profile: BuildProfile, triple: Option<&str>) -> PathBuf {
    let mut path = target_dir.to_path_buf();
    if let Some(triple) = triple {
        path.push(triple);
    }
    path.push(profile.target_dir());
    path.push(format!("{PACKAGE}{}", std::env::consts::EXE_SUFFIX));
    path
}

fn rustc_version() -> String {
    Command::new("rustc")
        .arg("--version")
        .output()
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|version| version.trim().to_string())
        .unwrap_or_else(|| "unknown".into())
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

fn short(digest: &str) -> &str {
    &digest[..12.min(digest.len())]
}

fn relative(root: &Path, path: &Path) -> String {
    cache::artifact_path_text(root, path)
}

fn describe(command: &Command) -> String {
    let mut text = command.get_program().to_string_lossy().to_string();
    for arg in command.get_args() {
        text.push(' ');
        text.push_str(&arg.to_string_lossy());
    }
    text
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    verify: bool,
    no_build: bool,
    offline: bool,
    help: bool,
    features: Vec<String>,
    target_triple: Option<String>,
    stage: Option<PathBuf>,
}

impl Options {
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Options::default();
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--verify" => options.verify = true,
                "--no-build" => options.no_build = true,
                "--offline" => options.offline = true,
                "--help" | "-h" => options.help = true,
                "--features" => {
                    i += 1;
                    let value = args
                        .get(i)
                        .ok_or_else(|| "--features needs a comma-separated list".to_string())?;
                    options.features.extend(
                        value
                            .split(',')
                            .map(|f| f.trim().to_string())
                            .filter(|f| !f.is_empty()),
                    );
                }
                "--target" => {
                    i += 1;
                    let value = args
                        .get(i)
                        .ok_or_else(|| "--target needs a target triple".to_string())?;
                    options.target_triple = Some(value.clone());
                }
                "--out" => {
                    i += 1;
                    let value = args
                        .get(i)
                        .ok_or_else(|| "--out needs a directory".to_string())?;
                    options.stage = Some(PathBuf::from(value));
                }
                other => return Err(format!("unknown flag {other}")),
            }
            i += 1;
        }
        if options.verify && options.no_build {
            return Err(
                "--verify checks a recorded build; --no-build records identity only — choose one"
                    .into(),
            );
        }
        Ok(options)
    }
}

fn usage() {
    println!("usage: cargo xtask optimize [--verify | --no-build] [--features a,b]");
    println!("                            [--target <triple>] [--offline] [--out <stage>]");
    println!();
    println!("  default      stage the fused package, then reuse the recorded build only");
    println!("               when its identity and every artifact verify; otherwise build");
    println!("               and record. A miss always names its reason.");
    println!("  --no-build   write an identity-only record (never a build hit)");
    println!("  --verify     check an existing record and its artifacts; never builds");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn options_reject_contradictory_lanes() {
        let error = Options::parse(&strings(&["--verify", "--no-build"])).unwrap_err();
        assert!(error.contains("choose one"), "{error}");
        assert!(Options::parse(&strings(&["--bogus"])).is_err());
    }

    #[test]
    fn feature_lists_are_split_and_trimmed() {
        let options =
            Options::parse(&strings(&["--features", "realtime, wasm-component-model"])).unwrap();
        assert_eq!(
            options.features,
            strings(&["realtime", "wasm-component-model"])
        );
    }

    #[test]
    fn the_artifact_lives_under_the_triple_when_one_is_named() {
        let target_dir = Path::new("target/kf/fused");
        assert_eq!(
            binary_path(target_dir, BuildProfile::Release, None),
            target_dir
                .join("release")
                .join(format!("kelson{}", std::env::consts::EXE_SUFFIX))
        );
        assert_eq!(
            binary_path(
                target_dir,
                BuildProfile::Dev,
                Some("x86_64-unknown-linux-gnu")
            ),
            target_dir
                .join("x86_64-unknown-linux-gnu")
                .join("debug")
                .join(format!("kelson{}", std::env::consts::EXE_SUFFIX))
        );
    }
}
