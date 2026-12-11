//! keel: the framework umbrella crate — the published, consumable surface.
//!
//! This is the one dependency an application takes. What it exports *is* the
//! contract (ADR 0031):
//!
//! - **Ports, contracts and app-facing types only.** Persistence engines
//!   (`keel-postgres`, `keel-mysql`) and operator internals (`keel-integrity`,
//!   `keel-telemetry`) are deliberately absent: an application selects an
//!   engine through an adapter, never through the facade.
//! - **One boot path.** [`ApplicationHost`] is `keel-application-host`'s
//!   builder over the lifecycle host. The lifecycle primitive itself stays
//!   reachable under [`eghil_lifecycle`], not at this root.
//! - **Tiers live in the registry.** Every public item is tiered in
//!   `platform/eghil-contracts/api-registry.toml`; `cargo xtask surface`
//!   refuses an item the registry does not carry (SDK-001, ADR 0031 §3).
//! - **No legacy alias window.** The ADR 0022 §3 `kelson_*` rename-window
//!   aliases are gone; ADR 0052 §5 records the decision that closed it, and
//!   `cargo xtask surface` requires this citation to stay.
//!
//! This crate is re-exports only — it contains no logic and introduces no
//! external dependencies of its own, so the D-62 external budget is untouched.
//!
//! # Features
//!
//! `default = []`: the facade enables no optional surface. `realtime`
//! forwards to `keel-views/live-transport`, the one optional transport.

// ------------------------------------------------------------- the ports
pub use eghil_application_host;
pub use eghil_caching;
pub use eghil_config;
pub use eghil_consents;
pub use eghil_context;
pub use eghil_deployment;
pub use eghil_elevation;
pub use eghil_event;
pub use eghil_execution;
pub use eghil_feature_flags;
pub use eghil_foundation;
pub use eghil_http;
pub use eghil_http_client;
pub use eghil_identity;
pub use eghil_jobs;
pub use eghil_lifecycle;
pub use eghil_models;
pub use eghil_notifications;
pub use eghil_ownership;
pub use eghil_policy;
pub use eghil_realtime;
pub use eghil_registry;
pub use eghil_scheduling;
pub use eghil_scope;
pub use eghil_search;
pub use eghil_session;
pub use eghil_storage;
pub use eghil_tenancy;
pub use eghil_tokens;
pub use eghil_views;
pub use eghil_wasm;

#[cfg(feature = "experimental-ai")]
pub use eghil_ai;
#[cfg(feature = "experimental-ai")]
pub use eghil_ai_agents;
#[cfg(feature = "experimental-ai")]
pub use eghil_ai_mcp;
#[cfg(feature = "experimental-ai")]
pub use eghil_ai_tools;

// The crates a one-dependency project names through the facade (serde_json for
// handler payloads, time/uuid for ids and clocks, tokio for async mains and
// tests, axum/tower for the app-facing web layer). Re-exporting keeps
// generated manifests to a single line and pins the project to the exact
// versions the framework was built and tested against. Third-party
// pass-throughs carry no tier: they are not Kelson surface (ADR 0031 §2).
pub use axum;
pub use serde;
pub use serde_json;
pub use time;
pub use tokio;
pub use tower;
pub use uuid;

// Re-export the app-facing types (only what actually exists). The boot path
// starts at the application host; the lifecycle primitive stays reachable
// under `eghil_lifecycle` (ADR 0031 §2).
pub use eghil_application_host::{ApplicationHost, Host, HostError, PLAN_ABSENT_CODE};
pub use eghil_caching::CachePort;
pub use eghil_config::{FrozenConfig, PlatformConfig};
pub use eghil_context::ExecutionContext;
pub use eghil_event::{ListenerRegistry, OutboxPump, OutboxStore};
pub use eghil_foundation::{
    AuthorizationRevision, CorrelationId, ExecutionId, ExecutionProfile, ExecutionProfileKind,
    FeatureRevision, PrincipalId,
};
pub use eghil_http::{CsrfGuard, SecurityHeaders};
pub use eghil_identity::PasswordParams;
pub use eghil_jobs::{
    queue_restart_requested, DurableJob, InMemoryJobStore, JobRegistry, JobStatus, JobStore,
    JobStoreAdmin,
};
pub use eghil_lifecycle::{BootError, Phase, Provider, ServiceRegistry};
pub use eghil_policy::PolicyEngine;
pub use eghil_realtime::BroadcastHub;
pub use eghil_registry::{
    ApplicationPlan, MiddlewareCatalog, ModuleManifest, PlatformGraph, RouteSpec,
};
pub use eghil_scheduling::{ScheduleRegistry, SchedulerRunner};
pub use eghil_search::SearchEngine;
pub use eghil_session::{SessionManager, SessionPolicy, SessionStore};
pub use eghil_storage::StoragePort;
pub use eghil_tenancy::TenantScope;
pub use eghil_wasm::{WasmHandler, WasmPlugin};
pub use kernel::error::AppError;
pub use kernel::identity::TenantId;

// ------------------------------------------------ public application builder
pub mod builder;
pub use builder::{Keel, Kelson, PreparedKeelApplication};

/// The standard framework prelude for application code.
pub mod prelude {
    pub use crate::builder::{Keel, Kelson, PreparedKeelApplication};
    pub use crate::AppError;
    pub use crate::ApplicationHost;
    pub use crate::ExecutionContext;
    pub use crate::FrozenConfig;
    pub use crate::Host;
    pub use crate::PlatformConfig;
    pub use crate::PrincipalId;
    pub use crate::TenantId;
    pub use kernel::domain::{
        AggregateRoot, DomainEvent, Entity, EventBuffer, Identifiable, ValueObject,
    };
}

// -------------------------------------------------------------- the tests
//
// The facade is re-exports only, so its test is one thing: the published
// surface is reachable through it. The view layer is the one a server-side
// application needs and could not reach before (ADR 0021, F-11).
#[cfg(test)]
mod tests {
    use crate::Kelson;
    /// The view layer is part of the published framework surface: an
    /// application takes this one dependency and reaches the view model,
    /// the view registry and the field schema through it.
    #[test]
    fn the_framework_facade_exports_the_view_layer() {
        let mut registry = crate::eghil_views::ViewRegistry::new();
        assert!(registry.is_empty());
        registry.register(crate::eghil_views::ViewBinding {
            view: "example.view".to_string(),
            model: "ExampleVm".to_string(),
            schema: &[],
            live: false,
        });
        assert_eq!(registry.names(), vec!["example.view".to_string()]);
        assert!(
            registry.binding("example.view").is_some(),
            "the view is bound"
        );

        // the declared data requirements
        let field =
            crate::eghil_views::FieldSchema::required("title", crate::eghil_views::FieldKind::String);
        assert_eq!(field.path, "title");
        assert_eq!(field.kind, crate::eghil_views::FieldKind::String);
        assert!(field.required);

        // the view model's contract is reachable too: an application
        // implements it without depending on the internals.
        fn _view_model_is_reachable<M: crate::eghil_views::ViewModel>() {}

        // the binder is reachable through the same door: the namespace a
        // bound model is read from, and the rule that decides which
        // declaration governs a path.
        assert_eq!(crate::eghil_views::VM_NAMESPACE, "vm");
        let schema = crate::eghil_views::view_schema![crate::eghil_views::FieldSchema::required(
            "title",
            crate::eghil_views::FieldKind::String
        )];
        assert!(
            crate::eghil_views::governing_field(schema, "title").is_some(),
            "a declared path is governed by its declaration"
        );
        assert!(
            crate::eghil_views::governing_field(schema, "ghost").is_none(),
            "an undeclared path is governed by nothing"
        );
    }

    /// W18 (ADR 0031 §2): the facade's boot path is the application host, and
    /// the plan an application hands it is reachable at this root.
    #[test]
    fn the_facade_exports_the_boot_path() {
        let graph = crate::PlatformGraph::compile(Vec::new()).expect("the empty graph compiles");
        let plan = crate::ApplicationPlan::from_graph(&graph, &crate::MiddlewareCatalog::builtin())
            .expect("the plan derives from the graph");
        assert!(!plan.hash().is_empty(), "the plan carries its hash");

        // `ApplicationHost` at this root is the application host: `builder`
        // is the published entry point, and the booted `Host` derefs to the
        // lifecycle host the primitive provides.
        let _builder = crate::ApplicationHost::builder();
        fn _booted_hosts_deref_to_the_lifecycle_host(_: Option<crate::Host>) {}
    }

    #[test]
    fn the_fluent_keel_builder_configures_application_identity() {
        use crate::prelude::*;
        let app = Keel::application("clinic-mgmt")
            .configuration("config")
            .discover_modules(".");
        assert_eq!(app.name(), "clinic-mgmt");
    }

    fn fresh_application_root(tag: &str) -> std::path::PathBuf {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "kelson-facade-{tag}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&root).expect("create application root");
        root
    }

    fn write_module(root: &std::path::Path, area: &str, name: &str, version: &str) {
        let dir = root.join(area).join(name);
        std::fs::create_dir_all(&dir).expect("create module directory");
        std::fs::write(
            dir.join("module.toml"),
            format!(
                "[module]\nname = \"{name}\"\napi = 1\nversion = \"{version}\"\nmaturity = \"L0\"\nplane = \"tenant\"\n\n[capabilities]\nlist = {{ profile = \"READ\" }}\n"
            ),
        )
        .expect("write module manifest");
    }

    #[tokio::test]
    async fn facade_builder_discovers_modules_and_pins_them_in_the_application_plan() {
        let root = fresh_application_root("discovery");
        write_module(&root, "modules", "patients", "1.2.0");

        let prepared = Kelson::app("clinic")
            .discover_modules(&root)
            .prepare()
            .await
            .expect("valid module graph prepares");
        let plan = prepared
            .host()
            .plan()
            .expect("application plan is attached before boot");
        assert_eq!(plan.modules.len(), 1);
        assert_eq!(plan.modules[0].name, "patients");
        assert_eq!(plan.modules[0].version, "1.2.0");

        std::fs::remove_dir_all(root).ok();
    }

    #[tokio::test]
    async fn facade_builder_rejects_a_missing_application_root() {
        let root = fresh_application_root("missing-root").join("does-not-exist");
        let error = match Kelson::app("clinic")
            .discover_modules(&root)
            .prepare()
            .await
        {
            Ok(_) => panic!("a missing application root must refuse preparation"),
            Err(error) => error,
        };
        assert!(error
            .to_string()
            .contains("application root does not exist"));
        if let Some(parent) = root.parent() {
            std::fs::remove_dir_all(parent).ok();
        }
    }

    #[tokio::test]
    async fn facade_builder_fails_closed_on_a_malformed_module_manifest() {
        let root = fresh_application_root("malformed");
        let dir = root.join("modules").join("patients");
        std::fs::create_dir_all(&dir).expect("create module directory");
        std::fs::write(dir.join("module.toml"), "[module\nname = \"patients\"")
            .expect("write malformed manifest");

        let error = match Kelson::app("clinic")
            .discover_modules(&root)
            .prepare()
            .await
        {
            Ok(_) => panic!("malformed manifest must refuse application preparation"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("module discovery failed"));

        std::fs::remove_dir_all(root).ok();
    }

    #[tokio::test]
    async fn facade_builder_rejects_conflicting_duplicate_module_declarations() {
        let root = fresh_application_root("duplicate");
        write_module(&root, "modules", "patients", "1.0.0");
        write_module(&root, "applications", "patients", "2.0.0");

        let error = match Kelson::app("clinic")
            .discover_modules(&root)
            .prepare()
            .await
        {
            Ok(_) => panic!("conflicting declarations must not be silently selected"),
            Err(error) => error,
        };
        assert!(error
            .to_string()
            .contains("application module graph rejected"));

        std::fs::remove_dir_all(root).ok();
    }

    #[tokio::test]
    async fn eghil_facade_builder_prepares_application_with_routes() {
        use crate::prelude::*;
        use axum::routing::get;

        let app = Kelson::app("saas-demo")
            .with_routes(|r| r.route("/api/v1/custom", get(|| async { "custom response" })));

        assert_eq!(app.name(), "saas-demo");
        let prepared = app.prepare().await.expect("application prepares");
        assert_eq!(prepared.name(), "saas-demo");
        assert!(!prepared.config().app().env.as_str().is_empty());
        let router = prepared.into_router();
        // Router is constructed combining host endpoints and app routes
        drop(router);
    }
}
