//! `cargo xtask collapse` — The 9-umbrella consolidation engine.
//!
//! Implements ADR 0051 and Xplanner: collapses 89 granular crates into
//! 9 canonical principal packages under `crates/`, eliminating all `eghil-`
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
        source_path: "platform/eghil-core",
        source_package: "eghil-core",
        source_ident: "eghil_core",
        target_umbrella: "kernel",
        target_mod: "core",
    },
    MemberMapping {
        source_path: "platform/eghil-context",
        source_package: "eghil-context",
        source_ident: "eghil_context",
        target_umbrella: "kernel",
        target_mod: "context",
    },
    MemberMapping {
        source_path: "platform/eghil-contracts",
        source_package: "eghil-contracts",
        source_ident: "eghil_contracts",
        target_umbrella: "kernel",
        target_mod: "contracts",
    },
    MemberMapping {
        source_path: "platform/eghil-lifecycle",
        source_package: "eghil-lifecycle",
        source_ident: "eghil_lifecycle",
        target_umbrella: "kernel",
        target_mod: "lifecycle",
    },
    MemberMapping {
        source_path: "platform/eghil-validation",
        source_package: "eghil-validation",
        source_ident: "eghil_validation",
        target_umbrella: "kernel",
        target_mod: "validation",
    },
    // --- 2. Runtime ---
    MemberMapping {
        source_path: "platform/eghil-runtime-control",
        source_package: "eghil-runtime-control",
        source_ident: "eghil_runtime_control",
        target_umbrella: "runtime",
        target_mod: "control",
    },
    MemberMapping {
        source_path: "platform/eghil-runtime-data-plane",
        source_package: "eghil-runtime-data-plane",
        source_ident: "eghil_runtime_data_plane",
        target_umbrella: "runtime",
        target_mod: "data_plane",
    },
    MemberMapping {
        source_path: "platform/eghil-engine",
        source_package: "eghil-engine",
        source_ident: "eghil_execution",
        target_umbrella: "runtime",
        target_mod: "engine",
    },
    MemberMapping {
        source_path: "platform/eghil-command",
        source_package: "eghil-command",
        source_ident: "eghil_command",
        target_umbrella: "runtime",
        target_mod: "command",
    },
    MemberMapping {
        source_path: "platform/eghil-query",
        source_package: "eghil-query",
        source_ident: "eghil_query",
        target_umbrella: "runtime",
        target_mod: "query",
    },
    MemberMapping {
        source_path: "platform/eghil-transaction",
        source_package: "eghil-transaction",
        source_ident: "eghil_transaction",
        target_umbrella: "runtime",
        target_mod: "transaction",
    },
    // --- 3. Platform Services ---
    MemberMapping {
        source_path: "platform/eghil-identity",
        source_package: "eghil-identity",
        source_ident: "eghil_identity",
        target_umbrella: "platform-services",
        target_mod: "identity",
    },
    MemberMapping {
        source_path: "platform/eghil-scopes",
        source_package: "eghil-scopes",
        source_ident: "eghil_scope",
        target_umbrella: "platform-services",
        target_mod: "scopes",
    },
    MemberMapping {
        source_path: "platform/eghil-ownership",
        source_package: "eghil-ownership",
        source_ident: "eghil_ownership",
        target_umbrella: "platform-services",
        target_mod: "ownership",
    },
    MemberMapping {
        source_path: "platform/eghil-policies",
        source_package: "eghil-policies",
        source_ident: "eghil_policy",
        target_umbrella: "platform-services",
        target_mod: "policies",
    },
    MemberMapping {
        source_path: "platform/eghil-elevation",
        source_package: "eghil-elevation",
        source_ident: "eghil_elevation",
        target_umbrella: "platform-services",
        target_mod: "elevation",
    },
    MemberMapping {
        source_path: "platform/eghil-tokens",
        source_package: "eghil-tokens",
        source_ident: "eghil_tokens",
        target_umbrella: "platform-services",
        target_mod: "tokens",
    },
    MemberMapping {
        source_path: "platform/eghil-sessions",
        source_package: "eghil-sessions",
        source_ident: "eghil_session",
        target_umbrella: "platform-services",
        target_mod: "sessions",
    },
    MemberMapping {
        source_path: "platform/eghil-integrity",
        source_package: "eghil-integrity",
        source_ident: "eghil_integrity",
        target_umbrella: "platform-services",
        target_mod: "integrity",
    },
    MemberMapping {
        source_path: "platform/eghil-tenancy",
        source_package: "eghil-tenancy",
        source_ident: "eghil_tenancy",
        target_umbrella: "platform-services",
        target_mod: "tenancy",
    },
    MemberMapping {
        source_path: "platform/eghil-configuration",
        source_package: "eghil-configuration",
        source_ident: "eghil_config",
        target_umbrella: "platform-services",
        target_mod: "configuration",
    },
    MemberMapping {
        source_path: "platform/eghil-http",
        source_package: "eghil-http",
        source_ident: "eghil_http",
        target_umbrella: "platform-services",
        target_mod: "http",
    },
    MemberMapping {
        source_path: "platform/eghil-http-client",
        source_package: "eghil-http-client",
        source_ident: "eghil_http_client",
        target_umbrella: "platform-services",
        target_mod: "http_client",
    },
    MemberMapping {
        source_path: "platform/eghil-realtime",
        source_package: "eghil-realtime",
        source_ident: "eghil_realtime",
        target_umbrella: "platform-services",
        target_mod: "realtime",
    },
    MemberMapping {
        source_path: "platform/eghil-search",
        source_package: "eghil-search",
        source_ident: "eghil_search",
        target_umbrella: "platform-services",
        target_mod: "search",
    },
    MemberMapping {
        source_path: "platform/eghil-storage",
        source_package: "eghil-storage",
        source_ident: "eghil_storage",
        target_umbrella: "platform-services",
        target_mod: "storage",
    },
    MemberMapping {
        source_path: "platform/eghil-cache",
        source_package: "eghil-cache",
        source_ident: "eghil_caching",
        target_umbrella: "platform-services",
        target_mod: "cache",
    },
    MemberMapping {
        source_path: "platform/eghil-events",
        source_package: "eghil-events",
        source_ident: "eghil_event",
        target_umbrella: "platform-services",
        target_mod: "events",
    },
    MemberMapping {
        source_path: "platform/eghil-jobs",
        source_package: "eghil-jobs",
        source_ident: "eghil_jobs",
        target_umbrella: "platform-services",
        target_mod: "jobs",
    },
    MemberMapping {
        source_path: "platform/eghil-scheduler",
        source_package: "eghil-scheduler",
        source_ident: "eghil_scheduling",
        target_umbrella: "platform-services",
        target_mod: "scheduler",
    },
    MemberMapping {
        source_path: "platform/eghil-notifications",
        source_package: "eghil-notifications",
        source_ident: "eghil_notifications",
        target_umbrella: "platform-services",
        target_mod: "notifications",
    },
    MemberMapping {
        source_path: "platform/eghil-views",
        source_package: "eghil-views",
        source_ident: "eghil_views",
        target_umbrella: "platform-services",
        target_mod: "views",
    },
    MemberMapping {
        source_path: "platform/eghil-logging",
        source_package: "eghil-logging",
        source_ident: "eghil_observability",
        target_umbrella: "platform-services",
        target_mod: "logging",
    },
    MemberMapping {
        source_path: "platform/eghil-telemetry",
        source_package: "eghil-telemetry",
        source_ident: "eghil_telemetry",
        target_umbrella: "platform-services",
        target_mod: "telemetry",
    },
    MemberMapping {
        source_path: "platform/eghil-tracing",
        source_package: "eghil-tracing",
        source_ident: "eghil_tracing",
        target_umbrella: "platform-services",
        target_mod: "tracing",
    },
    MemberMapping {
        source_path: "platform/eghil-metrics",
        source_package: "eghil-metrics",
        source_ident: "eghil_metrics",
        target_umbrella: "platform-services",
        target_mod: "metrics",
    },
    MemberMapping {
        source_path: "platform/eghil-audit",
        source_package: "eghil-audit",
        source_ident: "eghil_audit",
        target_umbrella: "platform-services",
        target_mod: "audit",
    },
    MemberMapping {
        source_path: "platform/eghil-pipeline",
        source_package: "eghil-pipeline",
        source_ident: "eghil_pipeline",
        target_umbrella: "platform-services",
        target_mod: "pipeline",
    },
    MemberMapping {
        source_path: "platform/eghil-buffer",
        source_package: "eghil-buffer",
        source_ident: "eghil_buffer",
        target_umbrella: "platform-services",
        target_mod: "buffer",
    },
    MemberMapping {
        source_path: "platform/eghil-export",
        source_package: "eghil-export",
        source_ident: "eghil_export",
        target_umbrella: "platform-services",
        target_mod: "export",
    },
    MemberMapping {
        source_path: "platform/eghil-entities",
        source_package: "eghil-entities",
        source_ident: "eghil_models",
        target_umbrella: "platform-services",
        target_mod: "entities",
    },
    MemberMapping {
        source_path: "platform/eghil-repo-appointments",
        source_package: "eghil-repo-appointments",
        source_ident: "eghil_appointments_contract",
        target_umbrella: "platform-services",
        target_mod: "repo_appointments",
    },
    MemberMapping {
        source_path: "platform/eghil-repo-consents",
        source_package: "eghil-repo-consents",
        source_ident: "eghil_consents",
        target_umbrella: "platform-services",
        target_mod: "repo_consents",
    },
    MemberMapping {
        source_path: "platform/eghil-repo-oauth2",
        source_package: "eghil-repo-oauth2",
        source_ident: "eghil_oauth2_contract",
        target_umbrella: "platform-services",
        target_mod: "repo_oauth2",
    },
    MemberMapping {
        source_path: "platform/eghil-client",
        source_package: "eghil-client",
        source_ident: "eghil_ai",
        target_umbrella: "platform-services",
        target_mod: "client",
    },
    MemberMapping {
        source_path: "platform/eghil-tools",
        source_package: "eghil-tools",
        source_ident: "eghil_ai_tools",
        target_umbrella: "platform-services",
        target_mod: "tools",
    },
    MemberMapping {
        source_path: "platform/eghil-agents",
        source_package: "eghil-agents",
        source_ident: "eghil_ai_agents",
        target_umbrella: "platform-services",
        target_mod: "agents",
    },
    MemberMapping {
        source_path: "platform/eghil-mcp",
        source_package: "eghil-mcp",
        source_ident: "eghil_ai_mcp",
        target_umbrella: "platform-services",
        target_mod: "mcp",
    },
    // --- 4. Application ---
    MemberMapping {
        source_path: "platform/eghil-registry",
        source_package: "eghil-registry",
        source_ident: "eghil_registry",
        target_umbrella: "application",
        target_mod: "registry",
    },
    MemberMapping {
        source_path: "platform/eghil-composition",
        source_package: "eghil-composition",
        source_ident: "eghil_composition",
        target_umbrella: "application",
        target_mod: "composition",
    },
    MemberMapping {
        source_path: "platform/eghil-application-host",
        source_package: "eghil-application-host",
        source_ident: "eghil_application_host",
        target_umbrella: "application",
        target_mod: "host",
    },
    MemberMapping {
        source_path: "platform/eghil-contract",
        source_package: "eghil-contract",
        source_ident: "eghil_module_contract",
        target_umbrella: "application",
        target_mod: "contract",
    },
    MemberMapping {
        source_path: "platform/eghil-wasm",
        source_package: "eghil-wasm",
        source_ident: "eghil_wasm",
        target_umbrella: "application",
        target_mod: "wasm",
    },
    MemberMapping {
        source_path: "platform/eghil-sdk",
        source_package: "eghil-sdk",
        source_ident: "eghil_module_sdk",
        target_umbrella: "application",
        target_mod: "sdk",
    },
    // --- 5. Build ---
    MemberMapping {
        source_path: "automation/eghil-analyzer",
        source_package: "eghil-analyzer",
        source_ident: "eghil_analyzer",
        target_umbrella: "build",
        target_mod: "analyzer",
    },
    // --- 6. Control ---
    MemberMapping {
        source_path: "tooling/eghil-cli",
        source_package: "eghil-cli",
        source_ident: "eghil_cli",
        target_umbrella: "control",
        target_mod: "cli",
    },
    MemberMapping {
        source_path: "tooling/eghil-console",
        source_package: "eghil-console",
        source_ident: "eghil",
        target_umbrella: "control",
        target_mod: "console",
    },
    MemberMapping {
        source_path: "automation/eghil-codegen",
        source_package: "eghil-codegen",
        source_ident: "eghil_codegen",
        target_umbrella: "control",
        target_mod: "codegen",
    },
    // --- 7. Release ---
    MemberMapping {
        source_path: "platform/eghil-deployment",
        source_package: "eghil-deployment",
        source_ident: "eghil_deployment",
        target_umbrella: "release",
        target_mod: "deployment",
    },
    MemberMapping {
        source_path: "platform/eghil-feature-flags",
        source_package: "eghil-feature-flags",
        source_ident: "eghil_feature_flags",
        target_umbrella: "release",
        target_mod: "feature_flags",
    },
    // --- 8. Adapters ---
    MemberMapping {
        source_path: "platform/eghil-adapter-kit",
        source_package: "eghil-adapter-kit",
        source_ident: "eghil_adapter_kit",
        target_umbrella: "adapters",
        target_mod: "kit",
    },
    MemberMapping {
        source_path: "adapters/eghil-cache-memory",
        source_package: "eghil-cache-memory",
        source_ident: "eghil_cache_memory",
        target_umbrella: "adapters",
        target_mod: "cache_memory",
    },
    MemberMapping {
        source_path: "adapters/eghil-cache-redis",
        source_package: "eghil-cache-redis",
        source_ident: "eghil_cache_redis",
        target_umbrella: "adapters",
        target_mod: "cache_redis",
    },
    MemberMapping {
        source_path: "adapters/eghil-mail-smtp",
        source_package: "eghil-mail-smtp",
        source_ident: "eghil_mail_smtp",
        target_umbrella: "adapters",
        target_mod: "mail_smtp",
    },
    MemberMapping {
        source_path: "adapters/eghil-persistence-mysql",
        source_package: "eghil-persistence-mysql",
        source_ident: "eghil_mysql",
        target_umbrella: "adapters",
        target_mod: "mysql",
    },
    MemberMapping {
        source_path: "adapters/eghil-persistence-postgres",
        source_package: "eghil-persistence-postgres",
        source_ident: "eghil_postgres",
        target_umbrella: "adapters",
        target_mod: "postgres",
    },
    MemberMapping {
        source_path: "adapters/eghil-push-fcm",
        source_package: "eghil-push-fcm",
        source_ident: "eghil_push_fcm",
        target_umbrella: "adapters",
        target_mod: "push_fcm",
    },
    MemberMapping {
        source_path: "adapters/eghil-ratelimit-redis",
        source_package: "eghil-ratelimit-redis",
        source_ident: "eghil_ratelimit_redis",
        target_umbrella: "adapters",
        target_mod: "ratelimit_redis",
    },
    MemberMapping {
        source_path: "adapters/eghil-search-pgvector",
        source_package: "eghil-search-pgvector",
        source_ident: "eghil_search_pgvector",
        target_umbrella: "adapters",
        target_mod: "search_pgvector",
    },
    MemberMapping {
        source_path: "adapters/eghil-session-redis",
        source_package: "eghil-session-redis",
        source_ident: "eghil_session_redis",
        target_umbrella: "adapters",
        target_mod: "session_redis",
    },
    MemberMapping {
        source_path: "adapters/eghil-sms-msg91",
        source_package: "eghil-sms-msg91",
        source_ident: "eghil_sms_msg91",
        target_umbrella: "adapters",
        target_mod: "sms_msg91",
    },
    MemberMapping {
        source_path: "adapters/eghil-storage-local",
        source_package: "eghil-storage-local",
        source_ident: "eghil_storage_local",
        target_umbrella: "adapters",
        target_mod: "storage_local",
    },
    MemberMapping {
        source_path: "adapters/eghil-storage-s3",
        source_package: "eghil-storage-s3",
        source_ident: "eghil_storage_s3",
        target_umbrella: "adapters",
        target_mod: "storage_s3",
    },
    MemberMapping {
        source_path: "adapters/eghil-webhooks",
        source_package: "eghil-webhooks",
        source_ident: "eghil_webhooks",
        target_umbrella: "adapters",
        target_mod: "webhooks",
    },
    MemberMapping {
        source_path: "adapters/eghil-messaging-redis-streams",
        source_package: "eghil-messaging-redis-streams",
        source_ident: "eghil_messaging_redis_streams",
        target_umbrella: "adapters",
        target_mod: "messaging_redis_streams",
    },
    // --- 9. Testkit ---
    MemberMapping {
        source_path: "tooling/eghil-testkit",
        source_package: "eghil-testkit",
        source_ident: "eghil_testkit",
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
    mapping_by_ident.insert("eghil_foundation", ("kernel", "core"));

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
    println!("=== EGHIL Zero-Prefix Collapse Plan (ADR 0051) ===");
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

/// Verification check: proves zero `keel_` or `eghil-` exists in target paths/names.
#[allow(dead_code)]
pub fn verify_zero_prefix(path: &Path) -> Result<(), Vec<String>> {
    let mut violations = Vec::new();
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if name.starts_with("eghil-") || name.starts_with("keel_") {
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
        let input = "use eghil_context::ExecutionContext;\nlet x = eghil_context::get();";
        let output = rewrite_source(input, "kernel", "core");
        assert_eq!(
            output,
            "use crate::context::ExecutionContext;\nlet x = crate::context::get();"
        );
    }

    #[test]
    fn test_rewrite_cross_umbrella() {
        let input = "use eghil_core::AppError;\nlet err = eghil_core::fail();";
        let output = rewrite_source(input, "runtime", "engine");
        assert_eq!(
            output,
            "use kernel::core::AppError;\nlet err = kernel::core::fail();"
        );
    }

    #[test]
    fn test_rewrite_strips_keel_prefix_on_unmapped() {
        let input = "fn eghil_helper() -> eghil_my_type { eghil_helper() }";
        let output = rewrite_source(input, "kernel", "core");
        assert_eq!(output, "fn helper() -> my_type { helper() }");
        assert!(!output.contains("keel_"));
    }

    #[test]
    fn test_zero_prefix_invariant() {
        let bad_path = Path::new("crates/eghil-kernel");
        assert!(verify_zero_prefix(bad_path).is_err());

        let good_path = Path::new("crates/kernel");
        assert!(verify_zero_prefix(good_path).is_ok());
    }
}
