//! MSRV / toolchain drift gate (`GOV-02` / L-01):
//! Ensures `Cargo.toml` `workspace.package.rust-version`, `rust-toolchain.toml`
//! `channel`, and any in-repo `.github/workflows/*.yml` toolchain pins agree.

use std::path::Path;
use std::process::ExitCode;

pub fn run(root: &Path) -> ExitCode {
    match check(root) {
        Ok(ver) => {
            println!("msrv-check: clean (MSRV == channel == {ver})");
            ExitCode::SUCCESS
        }
        Err(e) => {
            println!("msrv-check [!!]: {e}");
            ExitCode::FAILURE
        }
    }
}

pub fn check(root: &Path) -> Result<String, String> {
    let ws_rust_version = read_workspace_rust_version(root)?;
    let toolchain_channel = read_rust_toolchain_channel(root)?;
    let mut errs = Vec::new();

    if !channel_matches_msrv(&ws_rust_version, &toolchain_channel) {
        errs.push(format!(
            "MSRV drift: Cargo.toml rust-version '{ws_rust_version}' != rust-toolchain.toml channel '{toolchain_channel}'"
        ));
    }

    let wf_dir = root.join(".github").join("workflows");
    if wf_dir.is_dir() {
        let entries = std::fs::read_dir(&wf_dir)
            .map_err(|e| format!("cannot read {}: {e}", wf_dir.display()))?;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("yml") {
                if let Some(pin) = extract_toolchain_pin(&p)? {
                    if !channel_matches_msrv(&ws_rust_version, &pin) {
                        errs.push(format!(
                            "{}: toolchain pin '{pin}' != '{ws_rust_version}'",
                            p.display()
                        ));
                    }
                }
            }
        }
    }

    if errs.is_empty() {
        Ok(ws_rust_version)
    } else {
        Err(errs.join("\n"))
    }
}

fn channel_matches_msrv(msrv: &str, channel: &str) -> bool {
    let norm_channel = channel.strip_suffix(".0").unwrap_or(channel);
    let norm_msrv = msrv.strip_suffix(".0").unwrap_or(msrv);
    norm_channel == norm_msrv
}

fn read_workspace_rust_version(root: &Path) -> Result<String, String> {
    let raw = std::fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| format!("cannot read Cargo.toml: {e}"))?;
    let val: toml::Value = raw.parse().map_err(|e| format!("Cargo.toml parse: {e}"))?;
    val.get("workspace")
        .and_then(|w| w.get("package"))
        .and_then(|p| p.get("rust-version"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "Cargo.toml missing workspace.package.rust-version".to_string())
}

fn read_rust_toolchain_channel(root: &Path) -> Result<String, String> {
    let raw = std::fs::read_to_string(root.join("rust-toolchain.toml"))
        .map_err(|e| format!("cannot read rust-toolchain.toml: {e}"))?;
    let val: toml::Value = raw
        .parse()
        .map_err(|e| format!("rust-toolchain.toml parse: {e}"))?;
    val.get("toolchain")
        .and_then(|t| t.get("channel"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "rust-toolchain.toml missing toolchain.channel".to_string())
}

fn extract_toolchain_pin(wf: &Path) -> Result<Option<String>, String> {
    let raw =
        std::fs::read_to_string(wf).map_err(|e| format!("cannot read {}: {e}", wf.display()))?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("toolchain:") {
            let pin = rest.trim().trim_matches('"').trim_matches('\'');
            if pin.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                return Ok(Some(pin.to_string()));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_msrv_passes() {
        let dir = std::env::temp_dir().join(format!("eghil_msrv_ok_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace.package]\nrust-version = \"1.92\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("rust-toolchain.toml"),
            "[toolchain]\nchannel = \"1.92.0\"\n",
        )
        .unwrap();
        assert_eq!(check(&dir).unwrap(), "1.92");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mismatched_msrv_fails() {
        let dir = std::env::temp_dir().join(format!("eghil_msrv_bad_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace.package]\nrust-version = \"1.89\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("rust-toolchain.toml"),
            "[toolchain]\nchannel = \"1.92.0\"\n",
        )
        .unwrap();
        let err = check(&dir).unwrap_err();
        assert!(err.contains("MSRV drift"), "unexpected err: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
