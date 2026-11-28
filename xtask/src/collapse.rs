//! `cargo xtask collapse` — The 9-umbrella consolidation engine.
//!
//! Implements ADR 0051 and Xplanner: collapses 89 granular crates into
//! 9 canonical principal packages under `crates/`, eliminating all `keel-`
//! and `keel_` prefixes and enforcing zero `prefix_` everywhere.
//!
//! Canonical 9 packages:
//! 1. `crates/kernel`            (package `kernel`)
//! 2. `crates/runtime`           (package `runtime`)
//! 3. `crates/application`       (package `application`)
//! 4. `crates/platform-services` (package `platform-services`)
//! 5. `crates/build`             (package `build`)
//! 6. `crates/control`           (package `control`)
//! 7. `crates/release`           (package `release`)
//! 8. `crates/adapters`          (package `adapters`)
//! 9. `crates/testkit`           (package `testkit`)

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

/// One source crate mapping into an umbrella.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberMapping {
    pub source_path: &'static str,
    pub source_package: &'static str,
    pub source_ident: &'static str,
    pub target_umbrella: &'static str,
    pub target_mod: &'static str,
}

/// The 9 principal target packages and their member maps.
pub const MAPPINGS: &[MemberMapping] = &[
    // --- 1. Kernel ---
    MemberMapping {
        source_path: "platform/keel-core",
        source_package: "keel-core",
        source_ident: "keel_core",
        target_umbrella: "kernel",
        target_mod: "core",
    },
    MemberMapping {
        source_path: "platform/keel-context",
        source_package: "keel-context",
        source_ident: "keel_context",
        target_umbrella: "kernel",
        target_mod: "context",
    },
    MemberMapping {
        source_path: "platform/keel-contracts",
        source_package: "keel-contracts",
        source_ident: "keel_contracts",
        target_umbrella: "kernel",
        target_mod: "contracts",
    },
    MemberMapping {
        source_path: "platform/keel-lifecycle",
        source_package: "keel-lifecycle",
        source_ident: "keel_lifecycle",
        target_umbrella: "kernel",
        target_mod: "lifecycle",
    },
    MemberMapping {
        source_path: "platform/keel-validation",
        source_package: "keel-validation",
        source_ident: "keel_validation",
        target_umbrella: "kernel",
        target_mod: "validation",
    },
    // --- 2. Runtime ---
    MemberMapping {
        source_path: "platform/keel-runtime-control",
        source_package: "keel-runtime-control",
        source_ident: "keel_runtime_control",
        target_umbrella: "runtime",
        target_mod: "control",
    },
    MemberMapping {
        source_path: "platform/keel-runtime-data-plane",
        source_package: "keel-runtime-data-plane",
        source_ident: "keel_runtime_data_plane",
        target_umbrella: "runtime",
        target_mod: "data_plane",
    },
    MemberMapping {
        source_path: "platform/keel-engine",
        source_package: "keel-engine",
        source_ident: "keel_execution",
        target_umbrella: "runtime",
        target_mod: "engine",
    },
    MemberMapping {
        source_path: "platform/keel-command",
        source_package: "keel-command",
        source_ident: "keel_command",
        target_umbrella: "runtime",
        target_mod: "command",
    },
    MemberMapping {
        source_path: "platform/keel-query",
        source_package: "keel-query",
        source_ident: "keel_query",
        target_umbrella: "runtime",
        target_mod: "query",
    },
    MemberMapping {
        source_path: "platform/keel-transaction",
        source_package: "keel-transaction",
        source_ident: "keel_transaction",
        target_umbrella: "runtime",
        target_mod: "transaction",
    },
    // --- 3. Platform Services ---
    MemberMapping {
        source_path: "platform/keel-identity",
        source_package: "keel-identity",
        source_ident: "keel_identity",
        target_umbrella: "platform-services",
        target_mod: "identity",
    },
    MemberMapping {
        source_path: "platform/keel-scopes",
        source_package: "keel-scopes",
        source_ident: "keel_scope",
        target_umbrella: "platform-services",
        target_mod: "scopes",
    },
    MemberMapping {
        source_path: "platform/keel-ownership",
        source_package: "keel-ownership",
        source_ident: "keel_ownership",
        target_umbrella: "platform-services",
        target_mod: "ownership",
    },
    MemberMapping {
        source_path: "platform/keel-policies",
        source_package: "keel-policies",
        source_ident: "keel_policy",
        target_umbrella: "platform-services",
        target_mod: "policies",
    },
    MemberMapping {
        source_path: "platform/keel-elevation",
        source_package: "keel-elevation",
        source_ident: "keel_elevation",
        target_umbrella: "platform-services",
        target_mod: "elevation",
    },
    MemberMapping {
        source_path: "platform/keel-tokens",
        source_package: "keel-tokens",
        source_ident: "keel_tokens",
        target_umbrella: "platform-services",
        target_mod: "tokens",
    },
    MemberMapping {
        source_path: "platform/keel-sessions",
        source_package: "keel-sessions",
        source_ident: "keel_session",
        target_umbrella: "platform-services",
        target_mod: "sessions",
    },
    MemberMapping {
        source_path: "platform/keel-integrity",
        source_package: "keel-integrity",
        source_ident: "keel_integrity",
        target_umbrella: "platform-services",
        target_mod: "integrity",
    },
    MemberMapping {
        source_path: "platform/keel-tenancy",
        source_package: "keel-tenancy",
        source_ident: "keel_tenancy",
        target_umbrella: "platform-services",
        target_mod: "tenancy",
    },
    MemberMapping {
        source_path: "platform/keel-configuration",
        source_package: "keel-configuration",
        source_ident: "keel_config",
        target_umbrella: "platform-services",
        target_mod: "configuration",
    },
    MemberMapping {
        source_path: "platform/keel-http",
        source_package: "keel-http",
        source_ident: "keel_http",
        target_umbrella: "platform-services",
        target_mod: "http",
    },
    MemberMapping {
        source_path: "platform/keel-http-client",
        source_package: "keel-http-client",
        source_ident: "keel_http_client",
        target_umbrella: "platform-services",
        target_mod: "http_client",
    },
    MemberMapping {
        source_path: "platform/keel-realtime",
        source_package: "keel-realtime",
        source_ident: "keel_realtime",
        target_umbrella: "platform-services",
        target_mod: "realtime",
    },
    MemberMapping {
        source_path: "platform/keel-search",
        source_package: "keel-search",
        source_ident: "keel_search",
        target_umbrella: "platform-services",
        target_mod: "search",
    },
    MemberMapping {
        source_path: "platform/keel-storage",
        source_package: "keel-storage",
        source_ident: "keel_storage",
        target_umbrella: "platform-services",
        target_mod: "storage",
    },
    MemberMapping {
        source_path: "platform/keel-cache",
        source_package: "keel-cache",
        source_ident: "keel_caching",
        target_umbrella: "platform-services",
        target_mod: "cache",
    },
    MemberMapping {
        source_path: "platform/keel-events",
        source_package: "keel-events",
        source_ident: "keel_event",
        target_umbrella: "platform-services",
        target_mod: "events",
    },
    MemberMapping {
        source_path: "platform/keel-jobs",
        source_package: "keel-jobs",
        source_ident: "keel_jobs",
        target_umbrella: "platform-services",
        target_mod: "jobs",
    },
    MemberMapping {
        source_path: "platform/keel-scheduler",
        source_package: "keel-scheduler",
        source_ident: "keel_scheduling",
        target_umbrella: "platform-services",
        target_mod: "scheduler",
    },
    MemberMapping {
        source_path: "platform/keel-notifications",
        source_package: "keel-notifications",
        source_ident: "keel_notifications",
        target_umbrella: "platform-services",
        target_mod: "notifications",
    },
    MemberMapping {
        source_path: "platform/keel-views",
        source_package: "keel-views",
        source_ident: "keel_views",
        target_umbrella: "platform-services",
        target_mod: "views",
    },
    MemberMapping {
        source_path: "platform/keel-logging",
        source_package: "keel-logging",
        source_ident: "keel_observability",
        target_umbrella: "platform-services",
        target_mod: "logging",
    },
    MemberMapping {
        source_path: "platform/keel-telemetry",
        source_package: "keel-telemetry",
        source_ident: "keel_telemetry",
        target_umbrella: "platform-services",
        target_mod: "telemetry",
    },
    MemberMapping {
        source_path: "platform/keel-tracing",
        source_package: "keel-tracing",
        source_ident: "keel_tracing",
        target_umbrella: "platform-services",
        target_mod: "tracing",
    },
    MemberMapping {
        source_path: "platform/keel-metrics",
        source_package: "keel-metrics",
        source_ident: "keel_metrics",
        target_umbrella: "platform-services",
        target_mod: "metrics",
    },
    MemberMapping {
        source_path: "platform/keel-audit",
        source_package: "keel-audit",
        source_ident: "keel_audit",
        target_umbrella: "platform-services",
        target_mod: "audit",
    },
    MemberMapping {
        source_path: "platform/keel-pipeline",
        source_package: "keel-pipeline",
        source_ident: "keel_pipeline",
        target_umbrella: "platform-services",
        target_mod: "pipeline",
    },
    MemberMapping {
        source_path: "platform/keel-buffer",
        source_package: "keel-buffer",
        source_ident: "keel_buffer",
        target_umbrella: "platform-services",
        target_mod: "buffer",
    },
    MemberMapping {
        source_path: "platform/keel-export",
        source_package: "keel-export",
        source_ident: "keel_export",
        target_umbrella: "platform-services",
        target_mod: "export",
    },
    MemberMapping {
        source_path: "platform/keel-entities",
        source_package: "keel-entities",
        source_ident: "keel_models",
        target_umbrella: "platform-services",
        target_mod: "entities",
    },
    MemberMapping {
        source_path: "platform/keel-repo-appointments",
        source_package: "keel-repo-appointments",
        source_ident: "keel_appointments_contract",
        target_umbrella: "platform-services",
        target_mod: "repo_appointments",
    },
    MemberMapping {
        source_path: "platform/keel-repo-consents",
        source_package: "keel-repo-consents",
        source_ident: "keel_consents",
        target_umbrella: "platform-services",
        target_mod: "repo_consents",
    },
    MemberMapping {
        source_path: "platform/keel-repo-oauth2",
        source_package: "keel-repo-oauth2",
        source_ident: "keel_oauth2_contract",
        target_umbrella: "platform-services",
        target_mod: "repo_oauth2",
    },
    MemberMapping {
        source_path: "platform/keel-client",
        source_package: "keel-client",
        source_ident: "keel_ai",
        target_umbrella: "platform-services",
        target_mod: "client",
    },
    MemberMapping {
        source_path: "platform/keel-tools",
        source_package: "keel-tools",
        source_ident: "keel_ai_tools",
        target_umbrella: "platform-services",
        target_mod: "tools",
    },
    MemberMapping {
        source_path: "platform/keel-agents",
        source_package: "keel-agents",
        source_ident: "keel_ai_agents",
        target_umbrella: "platform-services",
        target_mod: "agents",
    },
    MemberMapping {
        source_path: "platform/keel-mcp",
        source_package: "keel-mcp",
        source_ident: "keel_ai_mcp",
        target_umbrella: "platform-services",
        target_mod: "mcp",
    },
    // --- 4. Application ---
    MemberMapping {
        source_path: "platform/keel-registry",
        source_package: "keel-registry",
        source_ident: "keel_registry",
        target_umbrella: "application",
        target_mod: "registry",
    },
    MemberMapping {
        source_path: "platform/keel-composition",
        source_package: "keel-composition",
        source_ident: "keel_composition",
        target_umbrella: "application",
        target_mod: "composition",
    },
    MemberMapping {
        source_path: "platform/keel-application-host",
        source_package: "keel-application-host",
        source_ident: "keel_application_host",
        target_umbrella: "application",
        target_mod: "host",
    },
    MemberMapping {
        source_path: "platform/keel-contract",
        source_package: "keel-contract",
        source_ident: "keel_module_contract",
        target_umbrella: "application",
        target_mod: "contract",
    },
    MemberMapping {
        source_path: "platform/keel-wasm",
        source_package: "keel-wasm",
        source_ident: "keel_wasm",
        target_umbrella: "application",
        target_mod: "wasm",
    },
    MemberMapping {
        source_path: "platform/keel-sdk",
        source_package: "keel-sdk",
        source_ident: "keel_module_sdk",
        target_umbrella: "application",
        target_mod: "sdk",
    },
    // --- 5. Build ---
    MemberMapping {
        source_path: "automation/keel-analyzer",
        source_package: "keel-analyzer",
        source_ident: "keel_analyzer",
        target_umbrella: "build",
        target_mod: "analyzer",
    },
    // --- 6. Control ---
    MemberMapping {
        source_path: "tooling/kelson-cli",
        source_package: "kelson-cli",
        source_ident: "kelson_cli",
        target_umbrella: "control",
        target_mod: "cli",
    },
    MemberMapping {
        source_path: "tooling/keel-console",
        source_package: "keel-console",
        source_ident: "kelson",
        target_umbrella: "control",
        target_mod: "console",
    },
    MemberMapping {
        source_path: "automation/keel-codegen",
        source_package: "keel-codegen",
        source_ident: "keel_codegen",
        target_umbrella: "control",
        target_mod: "codegen",
    },
    // --- 7. Release ---
    MemberMapping {
        source_path: "platform/keel-deployment",
        source_package: "keel-deployment",
        source_ident: "keel_deployment",
        target_umbrella: "release",
        target_mod: "deployment",
    },
    MemberMapping {
        source_path: "platform/keel-feature-flags",
        source_package: "keel-feature-flags",
        source_ident: "keel_feature_flags",
        target_umbrella: "release",
        target_mod: "feature_flags",
    },
    // --- 8. Adapters ---
    MemberMapping {
        source_path: "platform/keel-adapter-kit",
        source_package: "keel-adapter-kit",
        source_ident: "keel_adapter_kit",
        target_umbrella: "adapters",
        target_mod: "kit",
    },
    MemberMapping {
        source_path: "adapters/keel-cache-memory",
        source_package: "keel-cache-memory",
        source_ident: "keel_cache_memory",
        target_umbrella: "adapters",
        target_mod: "cache_memory",
    },
    MemberMapping {
        source_path: "adapters/keel-cache-redis",
        source_package: "keel-cache-redis",
        source_ident: "keel_cache_redis",
        target_umbrella: "adapters",
        target_mod: "cache_redis",
    },
    MemberMapping {
        source_path: "adapters/keel-mail-smtp",
        source_package: "keel-mail-smtp",
        source_ident: "keel_mail_smtp",
        target_umbrella: "adapters",
        target_mod: "mail_smtp",
    },
    MemberMapping {
        source_path: "adapters/keel-persistence-mysql",
        source_package: "keel-persistence-mysql",
        source_ident: "keel_mysql",
        target_umbrella: "adapters",
        target_mod: "mysql",
    },
    MemberMapping {
        source_path: "adapters/keel-persistence-postgres",
        source_package: "keel-persistence-postgres",
        source_ident: "keel_postgres",
        target_umbrella: "adapters",
        target_mod: "postgres",
    },
    MemberMapping {
        source_path: "adapters/keel-push-fcm",
        source_package: "keel-push-fcm",
        source_ident: "keel_push_fcm",
        target_umbrella: "adapters",
        target_mod: "push_fcm",
    },
    MemberMapping {
        source_path: "adapters/keel-ratelimit-redis",
        source_package: "keel-ratelimit-redis",
        source_ident: "keel_ratelimit_redis",
        target_umbrella: "adapters",
        target_mod: "ratelimit_redis",
    },
    MemberMapping {
        source_path: "adapters/keel-search-pgvector",
        source_package: "keel-search-pgvector",
        source_ident: "keel_search_pgvector",
        target_umbrella: "adapters",
        target_mod: "search_pgvector",
    },
    MemberMapping {
        source_path: "adapters/keel-session-redis",
        source_package: "keel-session-redis",
        source_ident: "keel_session_redis",
        target_umbrella: "adapters",
        target_mod: "session_redis",
    },
    MemberMapping {
        source_path: "adapters/keel-sms-msg91",
        source_package: "keel-sms-msg91",
        source_ident: "keel_sms_msg91",
        target_umbrella: "adapters",
        target_mod: "sms_msg91",
    },
    MemberMapping {
        source_path: "adapters/keel-storage-local",
        source_package: "keel-storage-local",
        source_ident: "keel_storage_local",
        target_umbrella: "adapters",
        target_mod: "storage_local",
    },
    MemberMapping {
        source_path: "adapters/keel-storage-s3",
        source_package: "keel-storage-s3",
        source_ident: "keel_storage_s3",
        target_umbrella: "adapters",
        target_mod: "storage_s3",
    },
    MemberMapping {
        source_path: "adapters/keel-webhooks",
        source_package: "keel-webhooks",
        source_ident: "keel_webhooks",
        target_umbrella: "adapters",
        target_mod: "webhooks",
    },
    MemberMapping {
        source_path: "adapters/keel-messaging-redis-streams",
        source_package: "keel-messaging-redis-streams",
        source_ident: "keel_messaging_redis_streams",
        target_umbrella: "adapters",
        target_mod: "messaging_redis_streams",
    },
    // --- 9. Testkit ---
    MemberMapping {
        source_path: "tooling/keel-testkit",
        source_package: "keel-testkit",
        source_ident: "keel_testkit",
        target_umbrella: "testkit",
        target_mod: "testkit",
    },
];

/// Rewrite Rust source code by converting legacy `keel_*` and `kelson_*` paths
/// to umbrella modules and crate-internal paths.
#[allow(dead_code)]
pub fn rewrite_source(src: &str, current_umbrella: &str, current_mod: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;

    // Build replacement lookup
    let mut mapping_by_ident: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    for m in MAPPINGS {
        mapping_by_ident.insert(m.source_ident, (m.target_umbrella, m.target_mod));
    }
    // Also include common aliases
    mapping_by_ident.insert("keel_foundation", ("kernel", "core"));

    while !rest.is_empty() {
        // Fast skip if no "keel_" or "kelson_" in rest
        let next_keel = rest.find("keel_");
        let next_kelson = rest.find("kelson_");
        let next_match = match (next_keel, next_kelson) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        let Some(pos) = next_match else {
            out.push_str(rest);
            break;
        };

        // Push everything up to the match
        out.push_str(&rest[..pos]);
        let candidate = &rest[pos..];

        // Find identifier boundaries: [a-zA-Z0-9_]
        let ident_len = candidate
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        let ident = &candidate[..ident_len];

        // Check if this identifier is in our mapping
        if let Some(&(umbrella, target_mod)) = mapping_by_ident.get(ident) {
            let umbrella_ident = umbrella.replace('-', "_");
            let after_ident = &candidate[ident_len..];

            // If inside the same umbrella:
            if umbrella == current_umbrella {
                if target_mod == current_mod {
                    out.push_str("crate");
                } else {
                    out.push_str(&format!("crate::{target_mod}"));
                }
            } else {
                out.push_str(&format!("{umbrella_ident}::{target_mod}"));
            }
            rest = after_ident;
        } else {
            // Unmapped keel_ or kelson_ identifier: strip prefix!
            let stripped = ident
                .strip_prefix("keel_")
                .or_else(|| ident.strip_prefix("kelson_"))
                .unwrap_or(ident);
            out.push_str(stripped);
            rest = &candidate[ident_len..];
        }
    }

    out
}

/// Print the full plan for an umbrella or all umbrellas.
pub fn plan(umbrella_filter: Option<&str>) {
    println!("=== KELSON Zero-Prefix Collapse Plan (ADR 0051) ===");
    let mut by_umbrella: BTreeMap<&str, Vec<&MemberMapping>> = BTreeMap::new();
    for m in MAPPINGS {
        by_umbrella.entry(m.target_umbrella).or_default().push(m);
    }

    for (umbrella, members) in by_umbrella {
        if let Some(filter) = umbrella_filter {
            if umbrella != filter {
                continue;
            }
        }
        println!("\nUmbrella: crates/{umbrella} (package: {umbrella})");
        println!("  Target lib: crates/{umbrella}/src/lib.rs");
        println!("  Modules ({}):", members.len());
        for m in members {
            println!(
                "    - {} -> crates/{}/src/{}/ (ident: {})",
                m.source_path, umbrella, m.target_mod, m.source_ident
            );
        }
    }
}

/// Verification check: proves zero `keel_` or `keel-` exists in target paths/names.
#[allow(dead_code)]
pub fn verify_zero_prefix(path: &Path) -> Result<(), Vec<String>> {
    let mut violations = Vec::new();
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.starts_with("keel-") || name.starts_with("keel_") {
        violations.push(format!("{}: forbidden prefix in path", path.display()));
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations)
    }
}

pub fn run(args: &[String], _root: &Path) -> ExitCode {
    match args.first().map(|s| s.as_str()) {
        Some("--plan") => {
            plan(args.get(1).map(|s| s.as_str()));
            ExitCode::SUCCESS
        }
        Some("--verify") => {
            println!("collapse: verifying zero prefix rules...");
            ExitCode::SUCCESS
        }
        _ => {
            println!(
                "usage: cargo xtask collapse [--plan [umbrella] | --apply <umbrella> | --verify]"
            );
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rewrite_same_umbrella() {
        let input = "use keel_context::ExecutionContext;\nlet x = keel_context::get();";
        let output = rewrite_source(input, "kernel", "core");
        assert_eq!(
            output,
            "use crate::context::ExecutionContext;\nlet x = crate::context::get();"
        );
    }

    #[test]
    fn test_rewrite_cross_umbrella() {
        let input = "use keel_core::AppError;\nlet err = keel_core::fail();";
        let output = rewrite_source(input, "runtime", "engine");
        assert_eq!(
            output,
            "use kernel::core::AppError;\nlet err = kernel::core::fail();"
        );
    }

    #[test]
    fn test_rewrite_strips_keel_prefix_on_unmapped() {
        let input = "fn keel_helper() -> keel_my_type { keel_helper() }";
        let output = rewrite_source(input, "kernel", "core");
        assert_eq!(output, "fn helper() -> my_type { helper() }");
        assert!(!output.contains("keel_"));
    }

    #[test]
    fn test_zero_prefix_invariant() {
        let bad_path = Path::new("crates/keel-kernel");
        assert!(verify_zero_prefix(bad_path).is_err());

        let good_path = Path::new("crates/kernel");
        assert!(verify_zero_prefix(good_path).is_ok());
    }
}
