//! Canonical Application Plan (ADR 0027).
//!
//! This is the automation-plane output contract: it turns a compiled
//! [`PlatformGraph`] and the resolved route table into one deterministic,
//! path-free document with an explicit schema version and a SHA-256 content
//! hash. The document carries exactly three tables — modules, resolved routes
//! and services (the operation dispatch table, route-less operations included).
//! It is a probe until evidence: `PLAN-001..003` remain `NOT RUN` until
//! evidence bundles bind this code to a commit.
//!
//! The plan deliberately carries only validated names, versions, maturity,
//! planes, resolved routes and declared operations. Timestamps, workstation
//! paths, environment values and secrets have no field to occupy. Unknown
//! fields are refused everywhere in the document: `deny_unknown_fields` covers
//! the top level and every entry type, and parsing re-serializes the plan and
//! requires the exact canonical field set, which also catches unknown nested
//! route fields.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use keel_foundation::ExecutionProfileKind;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::middleware_catalog::MiddlewareCatalog;
use crate::route_plan::{resolve_route_plans, RoutePlan};
use crate::{GraphViolation, MaturityLevel, ModulePlane, PlatformGraph, MODULE_ABI};

/// The one schema token this probe understands.
pub const APPLICATION_PLAN_SCHEMA: &str = "keel.application-plan/1";

/// Domain separator for the canonical-plan hash. Including the schema token
/// means a future plan version cannot collide with this one even if its
/// canonical bytes happen to be identical.
pub const APPLICATION_PLAN_HASH_DOMAIN: &str = "keel.application-plan/1\0sha256\0";

/// A module entry in the canonical plan. No filesystem path is present.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanModule {
    pub name: String,
    pub api: u32,
    pub version: String,
    pub maturity: MaturityLevel,
    pub plane: ModulePlane,
}

/// One service-table entry: a declared operation of a module (ADR 0027 §3).
///
/// This is the operation dispatch table, not a projection of the routes —
/// route-less operations (console/workflow entrypoints) are members too.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanService {
    /// Qualified operation id (`module.operation`).
    pub qualified: String,
    pub module: String,
    pub profile: ExecutionProfileKind,
}

/// Canonical Application Plan document.
///
/// `modules`, `routes` and `services` are sorted before rendering, so the plan
/// does not depend on discovery order. The route entries are the same resolved
/// [`RoutePlan`] values the runtime cache carries, and the service entries are
/// the same operation ids [`PlatformGraph::operations`] dispatches, which keeps
/// the plan and the runtime tables comparable rather than maintaining a second
/// projection.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationPlan {
    pub schema: String,
    pub module_abi: u32,
    pub modules: Vec<PlanModule>,
    pub routes: Vec<RoutePlan>,
    pub services: Vec<PlanService>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanError {
    UnsupportedSchema {
        expected: &'static str,
        found: String,
    },
    Invalid(String),
}

impl fmt::Display for PlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlanError::UnsupportedSchema { expected, found } => {
                write!(
                    f,
                    "unsupported Application Plan schema {found:?}: expected {expected:?}"
                )
            }
            PlanError::Invalid(message) => write!(f, "invalid Application Plan: {message}"),
        }
    }
}

impl std::error::Error for PlanError {}

impl ApplicationPlan {
    /// Build the plan from the already-validated graph and middleware catalog.
    /// Route resolution failures are returned as graph violations, never
    /// silently omitted from the plan.
    pub fn from_graph(
        graph: &PlatformGraph,
        catalog: &MiddlewareCatalog,
    ) -> Result<Self, Vec<GraphViolation>> {
        let mut routes = resolve_route_plans(graph, catalog)?;
        routes.sort_by(|a, b| {
            (
                a.module.as_str(),
                a.method.as_str(),
                a.path.as_str(),
                a.operation.as_str(),
            )
                .cmp(&(
                    b.module.as_str(),
                    b.method.as_str(),
                    b.path.as_str(),
                    b.operation.as_str(),
                ))
        });

        let mut modules: Vec<PlanModule> = graph
            .modules
            .iter()
            .map(|manifest| PlanModule {
                name: manifest.name().to_string(),
                api: manifest.module.api,
                version: manifest.module.version.clone(),
                maturity: manifest.module.maturity,
                plane: manifest.module.plane,
            })
            .collect();
        modules.sort_by(|a, b| a.name.cmp(&b.name));

        // The service table is every declared capability, including the ones
        // no route reaches — `graph.operations` proves uniqueness at compile.
        let mut services: Vec<PlanService> = graph
            .modules
            .iter()
            .flat_map(|manifest| {
                manifest
                    .capabilities
                    .iter()
                    .map(move |(operation, spec)| PlanService {
                        qualified: format!("{}.{}", manifest.name(), operation),
                        module: manifest.name().to_string(),
                        profile: spec.profile,
                    })
            })
            .collect();
        services.sort_by(|a, b| {
            (a.qualified.as_str(), a.module.as_str())
                .cmp(&(b.qualified.as_str(), b.module.as_str()))
        });

        // RF11 item 3: every route binds to exactly one service entry, and the
        // two agree on the profile. Route→operation existence is already proven
        // by GRAPH-ROUTE-OP / GRAPH-ROUTEFILE-OP at compile, so this is the
        // binding check those gates cannot make: a route resolving an operation
        // that the service table does not carry, and a route whose declared
        // profile disagrees with the operation's service entry.
        let by_operation: BTreeMap<&str, &PlanService> = services
            .iter()
            .map(|service| (service.qualified.as_str(), service))
            .collect();
        let mut violations = Vec::new();
        for route in &routes {
            match by_operation.get(route.qualified.as_str()) {
                None => violations.push(GraphViolation {
                    code: "PLAN-ROUTE-SERVICE".into(),
                    message: format!(
                        "route {} {} resolves {}, which the service table does not carry",
                        route.method, route.path, route.qualified
                    ),
                }),
                Some(service) if service.profile != route.profile => violations.push(GraphViolation {
                    code: "PLAN-ROUTE-PROFILE".into(),
                    message: format!(
                        "route {} {} binds {} with route profile {:?} but the service table declares {:?}",
                        route.method, route.path, route.qualified, route.profile, service.profile
                    ),
                }),
                Some(_) => {}
            }
        }
        if !violations.is_empty() {
            return Err(violations);
        }

        Ok(Self {
            schema: APPLICATION_PLAN_SCHEMA.to_string(),
            module_abi: MODULE_ABI,
            modules,
            routes,
            services,
        })
    }

    /// Every service entry paired with the version its own module table
    /// declares. `PlanService` carries `module` but not the version; the two
    /// tables are joined here so callers bind one pair instead of re-deriving
    /// it. `Option` only because a service naming a module the plan does not
    /// list would be a plan the construction gate already refuses.
    pub fn services_with_versions(&self) -> Vec<(&PlanService, Option<&str>)> {
        let versions: BTreeMap<&str, &str> = self
            .modules
            .iter()
            .map(|module| (module.name.as_str(), module.version.as_str()))
            .collect();
        self.services
            .iter()
            .map(|service| (service, versions.get(service.module.as_str()).copied()))
            .collect()
    }

    /// Canonical JSON bytes. All fields are owned, simple values and the two
    /// collections were sorted at construction, so no workstation path,
    /// timestamp, secret or unordered map can enter the document.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("ApplicationPlan is a serializable value")
    }

    /// SHA-256 hex over the domain separator followed by
    /// [`Self::canonical_bytes`].
    pub fn hash(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(APPLICATION_PLAN_HASH_DOMAIN.as_bytes());
        hasher.update(self.canonical_bytes());
        format!("{:x}", hasher.finalize())
    }

    /// Parse a plan, refusing an unsupported schema or any field outside the
    /// canonical schema before it can be used as an automation input.
    ///
    /// The parsed value is re-serialized and compared with the input value.
    /// That catches unknown fields at every depth, including inside route
    /// entries, rather than only at the top level and module boundary.
    pub fn parse(bytes: &[u8]) -> Result<Self, PlanError> {
        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|error| PlanError::Invalid(error.to_string()))?;
        let schema = value
            .get("schema")
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        if schema != APPLICATION_PLAN_SCHEMA {
            return Err(PlanError::UnsupportedSchema {
                expected: APPLICATION_PLAN_SCHEMA,
                found: schema.to_string(),
            });
        }

        let parsed: Self = serde_json::from_value(value.clone())
            .map_err(|error| PlanError::Invalid(error.to_string()))?;
        let canonical =
            serde_json::to_value(&parsed).map_err(|error| PlanError::Invalid(error.to_string()))?;
        if canonical != value {
            return Err(PlanError::Invalid(
                "plan contains fields outside the canonical schema".into(),
            ));
        }
        Ok(parsed)
    }

    /// True when this plan's canonical bytes equal a fresh plan derived from
    /// the live graph. This is a probe for the PLAN-003 direction; the
    /// acceptance row remains `NOT RUN`.
    pub fn runtime_matches(
        &self,
        graph: &PlatformGraph,
        catalog: &MiddlewareCatalog,
    ) -> Result<bool, Vec<GraphViolation>> {
        let current = Self::from_graph(graph, catalog)?;
        Ok(self.canonical_bytes() == current.canonical_bytes())
    }

    /// Write the canonical document to `path` (parent directories created).
    /// The file IS the canonical bytes, so a boot check can compare it byte
    /// for byte with a fresh derivation instead of trusting a stored hash.
    pub fn write_pin(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        std::fs::write(path, self.canonical_bytes()).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Read a pinned plan; `Ok(None)` when absent. A corrupt, foreign-schema
    /// or unknown-field document is an error (fail closed), never a silent
    /// fallback to live derivation.
    pub fn read_pin(path: &Path) -> Result<Option<Self>, PlanError> {
        match std::fs::read(path) {
            Ok(bytes) => Self::parse(&bytes).map(Some),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(PlanError::Invalid(format!("{}: {error}", path.display()))),
        }
    }
}

/// Canonical Application Plan pin location under a workspace root (ADR 0027).
pub fn application_plan_path(root: &Path) -> PathBuf {
    root.join("storage")
        .join("framework")
        .join("application-plan.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ModuleManifest;

    fn manifest(name: &str, path: &str) -> ModuleManifest {
        let toml = format!(
            r#"
[module]
name = "{name}"
version = "0.1.0"
api = 1

[capabilities]
index = {{ profile = "READ" }}

[[routes]]
method = "GET"
path = "{path}"
operation = "index"
"#
        );
        ModuleManifest::from_toml(&toml).expect("manifest parses")
    }

    fn graph(path: &str) -> PlatformGraph {
        PlatformGraph::compile(vec![manifest("alpha", path)]).expect("graph compiles")
    }

    fn sample() -> ApplicationPlan {
        let graph = graph("/api/v1/things");
        ApplicationPlan::from_graph(&graph, &MiddlewareCatalog::builtin()).expect("plan builds")
    }

    /// One module whose `health` capability no route reaches, so the service
    /// table can be exercised independently of the route table.
    fn plan_with_health(health_profile: &str) -> ApplicationPlan {
        let toml = format!(
            r#"
[module]
name = "alpha"
version = "0.1.0"
api = 1

[capabilities]
index = {{ profile = "READ" }}
health = {{ profile = "{health_profile}" }}

[[routes]]
method = "GET"
path = "/api/v1/things"
operation = "index"
"#
        );
        let graph = PlatformGraph::compile(vec![
            ModuleManifest::from_toml(&toml).expect("manifest parses")
        ])
        .expect("graph compiles");
        ApplicationPlan::from_graph(&graph, &MiddlewareCatalog::builtin()).expect("plan builds")
    }

    /// RF11 item 3: a root route-file route lives on a synthetic module with
    /// no capabilities and names another module's qualified operation. The
    /// resolved route must carry the *declaring* module's profile — `READ`
    /// here, deliberately not the `Command` fallback — and the service table
    /// must agree, so the two halves cannot drift apart silently.
    #[test]
    fn route_file_route_binds_the_declaring_modules_profile() {
        let owner = ModuleManifest::from_toml(
            r#"
[module]
name = "alpha"
version = "0.1.0"
api = 1

[capabilities]
list = { profile = "READ" }
"#,
        )
        .expect("owner manifest parses");
        let file = crate::RouteFileManifest::from_toml(
            r#"
[[route]]
method = "GET"
path = "/web/things"
operation = "alpha.list"
"#,
            "routes/web.toml",
            Some("web"),
        )
        .expect("route file parses");
        let graph = PlatformGraph::compile(vec![owner, file.into_module("routes_web")])
            .expect("graph compiles");

        let plans =
            resolve_route_plans(&graph, &MiddlewareCatalog::builtin()).expect("plans resolve");
        let route = plans
            .iter()
            .find(|p| p.qualified == "alpha.list")
            .expect("the route-file route resolves to the owner's operation");
        assert_eq!(
            route.profile,
            ExecutionProfileKind::Read,
            "the route carries the declaring module's profile, not the synthetic module's"
        );

        // The plan's own binding pass must accept it, which only holds when
        // both tables resolved the same profile.
        let plan = ApplicationPlan::from_graph(&graph, &MiddlewareCatalog::builtin())
            .expect("route and service tables agree");
        let service = plan
            .services
            .iter()
            .find(|s| s.qualified == "alpha.list")
            .expect("the operation is in the service table");
        assert_eq!(service.profile, route.profile);
    }

    #[test]
    fn canonical_bytes_are_stable_and_path_free() {
        let plan = sample();
        let first = plan.canonical_bytes();
        let second = sample().canonical_bytes();
        assert_eq!(first, second, "the same graph renders the same bytes");
        assert_eq!(plan.hash(), sample().hash(), "the hash is deterministic");

        let text = String::from_utf8(first).expect("canonical JSON is UTF-8");
        assert!(text.contains(APPLICATION_PLAN_SCHEMA));
        assert!(!text.contains("timestamp"));
        assert!(!text.contains("C:\\"), "no workstation path is present");
        assert!(!text.contains("CARGO_MANIFEST_DIR"));

        let parsed = ApplicationPlan::parse(text.as_bytes()).expect("canonical bytes parse");
        assert_eq!(parsed.hash(), plan.hash(), "round-trip preserves the hash");

        let mut raw = Sha256::new();
        raw.update(text.as_bytes());
        let raw = format!("{:x}", raw.finalize());
        assert_ne!(
            plan.hash(),
            raw,
            "the plan hash is domain-separated from raw canonical bytes"
        );
        assert!(APPLICATION_PLAN_HASH_DOMAIN.contains(APPLICATION_PLAN_SCHEMA));
    }

    #[test]
    fn canonical_bytes_match_the_golden_snapshot() {
        let expected = r#"{"schema":"keel.application-plan/1","module_abi":1,"modules":[{"name":"alpha","api":1,"version":"0.1.0","maturity":"L0","plane":"tenant"}],"routes":[{"module":"alpha","method":"GET","path":"/api/v1/things","operation":"index","qualified":"alpha.index","profile":"READ","plane":"tenant","route_plane":"api","group":null,"public":false,"deprecated":false,"response":"json","chain":[{"kind":"throttle","group":"api"},{"kind":"auth"},{"kind":"verified"}],"bindings":[],"validation":[],"name":null,"inject_page":true,"constraints":[],"fallback":false,"view":null,"view_model":null,"domain":null,"subdomain":null}],"services":[{"qualified":"alpha.index","module":"alpha","profile":"READ"}]}"#;
        let plan = sample();
        assert_eq!(
            String::from_utf8(plan.canonical_bytes()).expect("canonical JSON is UTF-8"),
            expected,
            "canonical bytes changed; review the snapshot as a contract change"
        );
        assert_eq!(
            plan.hash(),
            "d97de7d1f1c41100da68795c315fda96ee55751f6994b8ad0a7b8c91811bb9d2",
            "the domain-separated hash changed; review it with the snapshot"
        );
    }

    #[test]
    fn an_unsupported_schema_or_unknown_field_fails_closed() {
        let plan = sample();
        let mut value: serde_json::Value =
            serde_json::from_slice(&plan.canonical_bytes()).expect("plan is JSON");

        value["schema"] = serde_json::json!("keel.application-plan/999");
        let bytes = serde_json::to_vec(&value).expect("fixture serializes");
        assert!(matches!(
            ApplicationPlan::parse(&bytes),
            Err(PlanError::UnsupportedSchema { .. })
        ));

        let mut value: serde_json::Value =
            serde_json::from_slice(&plan.canonical_bytes()).expect("plan is JSON");
        value["future_critical_field"] = serde_json::json!(true);
        let bytes = serde_json::to_vec(&value).expect("fixture serializes");
        assert!(matches!(
            ApplicationPlan::parse(&bytes),
            Err(PlanError::Invalid(message)) if message.contains("unknown field")
        ));

        let mut value: serde_json::Value =
            serde_json::from_slice(&plan.canonical_bytes()).expect("plan is JSON");
        value["modules"][0]["future_critical_field"] = serde_json::json!(true);
        let bytes = serde_json::to_vec(&value).expect("fixture serializes");
        assert!(matches!(
            ApplicationPlan::parse(&bytes),
            Err(PlanError::Invalid(message)) if message.contains("unknown field")
        ));

        let mut value: serde_json::Value =
            serde_json::from_slice(&plan.canonical_bytes()).expect("plan is JSON");
        value["routes"][0]["future_critical_field"] = serde_json::json!(true);
        let bytes = serde_json::to_vec(&value).expect("fixture serializes");
        assert!(matches!(
            ApplicationPlan::parse(&bytes),
            Err(PlanError::Invalid(message)) if message.contains("canonical schema")
        ));

        let mut value: serde_json::Value =
            serde_json::from_slice(&plan.canonical_bytes()).expect("plan is JSON");
        value["services"][0]["future_critical_field"] = serde_json::json!(true);
        let bytes = serde_json::to_vec(&value).expect("fixture serializes");
        assert!(matches!(
            ApplicationPlan::parse(&bytes),
            Err(PlanError::Invalid(message)) if message.contains("unknown field")
        ));
    }

    #[test]
    fn a_route_change_moves_the_hash() {
        let base = sample().hash();
        let changed =
            ApplicationPlan::from_graph(&graph("/api/v1/other"), &MiddlewareCatalog::builtin())
                .expect("plan builds")
                .hash();
        assert_ne!(base, changed);
    }

    #[test]
    fn every_declared_operation_is_a_service_even_without_a_route() {
        let plan = plan_with_health("SYSTEM");
        assert_eq!(plan.routes.len(), 1, "only `index` has a route");
        assert_eq!(
            plan.services
                .iter()
                .map(|service| (
                    service.qualified.as_str(),
                    service.module.as_str(),
                    service.profile
                ))
                .collect::<Vec<_>>(),
            vec![
                ("alpha.health", "alpha", ExecutionProfileKind::System),
                ("alpha.index", "alpha", ExecutionProfileKind::Read),
            ],
            "the route-less operation is a service and the table is sorted"
        );
    }

    #[test]
    fn a_service_profile_change_moves_the_hash() {
        let base = plan_with_health("READ");
        let changed = plan_with_health("COMMAND");
        assert_eq!(
            serde_json::to_value(&base.routes).expect("routes are JSON"),
            serde_json::to_value(&changed.routes).expect("routes are JSON"),
            "the route table is identical"
        );
        assert_ne!(
            base.hash(),
            changed.hash(),
            "the service table is part of the canonical hash"
        );
    }

    #[test]
    fn discovery_order_does_not_change_the_plan() {
        let alpha = manifest("alpha", "/api/v1/alpha");
        let beta = manifest("beta", "/api/v1/beta");
        let first = PlatformGraph::compile(vec![alpha.clone(), beta.clone()]).expect("graph");
        let second = PlatformGraph::compile(vec![beta, alpha]).expect("graph");
        let first = ApplicationPlan::from_graph(&first, &MiddlewareCatalog::builtin()).unwrap();
        let second = ApplicationPlan::from_graph(&second, &MiddlewareCatalog::builtin()).unwrap();
        assert_eq!(first.canonical_bytes(), second.canonical_bytes());
        assert_eq!(first.hash(), second.hash());
        assert_eq!(
            first
                .modules
                .iter()
                .map(|module| module.name.as_str())
                .collect::<Vec<_>>(),
            vec!["alpha", "beta"]
        );
    }

    #[test]
    fn the_runtime_route_table_must_match_the_plan() {
        let graph = graph("/api/v1/things");
        let plan = ApplicationPlan::from_graph(&graph, &MiddlewareCatalog::builtin()).unwrap();
        assert!(plan
            .runtime_matches(&graph, &MiddlewareCatalog::builtin())
            .unwrap());

        let mut tampered = plan.clone();
        tampered.routes[0].path = "/api/v1/tampered".into();
        assert!(!tampered
            .runtime_matches(&graph, &MiddlewareCatalog::builtin())
            .unwrap());
    }

    #[test]
    fn the_plan_pin_round_trips_and_refuses_drift_and_corruption() {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "kelson-plan-pin-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let path = application_plan_path(&root);
        assert!(
            ApplicationPlan::read_pin(&path)
                .expect("an absent pin is not an error")
                .is_none(),
            "absent pin = live derivation"
        );

        let plan = sample();
        plan.write_pin(&path).expect("pin writes");
        let read = ApplicationPlan::read_pin(&path)
            .expect("pin parses")
            .expect("pin present");
        assert_eq!(read.canonical_bytes(), plan.canonical_bytes());
        assert_eq!(read.hash(), plan.hash());

        // Drift: a tampered document parses as a plan but no longer matches
        // the graph a boot would derive.
        let mut drifted: serde_json::Value =
            serde_json::from_slice(&plan.canonical_bytes()).expect("plan is JSON");
        drifted["routes"][0]["path"] = serde_json::json!("/api/v1/tampered");
        std::fs::write(
            &path,
            serde_json::to_vec(&drifted).expect("drift serializes"),
        )
        .unwrap();
        let read = ApplicationPlan::read_pin(&path)
            .expect("a drifted pin still parses")
            .expect("pin present");
        assert_ne!(read.hash(), plan.hash());
        assert!(!read
            .runtime_matches(&graph("/api/v1/things"), &MiddlewareCatalog::builtin())
            .unwrap());

        // Corruption and a foreign schema fail closed.
        std::fs::write(&path, b"{not json").unwrap();
        assert!(ApplicationPlan::read_pin(&path).is_err());
        let mut foreign: serde_json::Value =
            serde_json::from_slice(&plan.canonical_bytes()).expect("plan is JSON");
        foreign["schema"] = serde_json::json!("keel.application-plan/999");
        std::fs::write(
            &path,
            serde_json::to_vec(&foreign).expect("foreign serializes"),
        )
        .unwrap();
        assert!(matches!(
            ApplicationPlan::read_pin(&path),
            Err(PlanError::UnsupportedSchema { .. })
        ));

        std::fs::remove_dir_all(&root).ok();
    }

    /// A plan that fills every field the document can carry, so the schema
    /// check below exercises every branch instead of only the defaults.
    fn maximal_plan() -> ApplicationPlan {
        let route = r#"{
            "module": "alpha",
            "method": "GET",
            "path": "/api/v1/things/{id}",
            "operation": "index",
            "qualified": "alpha.index",
            "profile": "READ",
            "plane": "tenant",
            "route_plane": "web",
            "group": "public",
            "public": false,
            "deprecated": false,
            "response": "html",
            "chain": [{"kind": "throttle", "group": "api"}, {"kind": "auth"}],
            "bindings": [{"param": "id", "model": "thing", "with_trashed": true}],
            "validation": [{
                "operation": "index",
                "field": "title",
                "rules": ["required", "max:120"],
                "custom": "slug",
                "attribute": "Title",
                "messages": {"required": "The title is required."}
            }],
            "name": "things.index",
            "inject_page": true,
            "constraints": [{"param": "id", "kind": "uuid"}],
            "fallback": false,
            "view": "things/index",
            "view_model": "things.index",
            "domain": "example.test",
            "subdomain": "www"
        }"#;
        let route: RoutePlan = serde_json::from_str(route).expect("the maximal route parses");
        ApplicationPlan {
            schema: APPLICATION_PLAN_SCHEMA.to_string(),
            module_abi: MODULE_ABI,
            modules: vec![PlanModule {
                name: "alpha".into(),
                api: 1,
                version: "0.1.0".into(),
                maturity: MaturityLevel::L0,
                plane: ModulePlane::Tenant,
            }],
            routes: vec![route],
            services: vec![PlanService {
                qualified: "alpha.index".into(),
                module: "alpha".into(),
                profile: ExecutionProfileKind::Read,
            }],
        }
    }

    /// The schema pair is the W13 contract file; it must describe exactly the
    /// shape the Rust types render, or the file is worse than none. Both
    /// encodings are parsed and compared to each other, then a maximal plan is
    /// validated against them: a field the code gains or loses changes the
    /// instance tree and fails here until both files are updated (PLAN-002
    /// stays `NOT RUN` until commit-bound evidence exists).
    #[test]
    fn the_schema_files_describe_the_canonical_shape() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../conformance/schemas");
        let json: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join("application-plan.schema.json"))
                .expect("the JSON schema ships with the tree"),
        )
        .expect("the JSON schema parses");
        let toml: toml::Value = std::fs::read_to_string(dir.join("application-plan.schema.toml"))
            .expect("the TOML schema ships with the tree")
            .parse()
            .expect("the TOML schema parses");
        let toml = serde_json::to_value(toml).expect("the TOML schema renders as JSON");
        assert_eq!(json, toml, "the two schema files are one schema");

        let plan = maximal_plan();
        let bytes = plan.canonical_bytes();
        let instance: serde_json::Value = serde_json::from_slice(&bytes).expect("the plan is JSON");
        assert!(
            ApplicationPlan::parse(&bytes).is_ok(),
            "the maximal plan is canonical: every field it sets is declared"
        );
        assert_schema_matches(&json, &json, &instance, "$");
    }

    /// Resolve a local `$ref` (`#/$defs/name`).
    fn resolve_reference<'a>(
        root: &'a serde_json::Value,
        reference: &str,
    ) -> &'a serde_json::Value {
        let pointer = reference
            .strip_prefix('#')
            .unwrap_or_else(|| panic!("only local references are used: {reference}"));
        root.pointer(pointer)
            .unwrap_or_else(|| panic!("unresolved reference {reference}"))
    }

    fn type_matches(types: &serde_json::Value, instance: &serde_json::Value) -> bool {
        let single = [types.clone()];
        let list = types.as_array().map(Vec::as_slice).unwrap_or(&single);
        list.iter().any(
            |name| match name.as_str().expect("type names are strings") {
                "object" => instance.is_object(),
                "array" => instance.is_array(),
                "string" => instance.is_string(),
                "integer" => instance.is_i64() || instance.is_u64(),
                "number" => instance.is_number(),
                "boolean" => instance.is_boolean(),
                "null" => instance.is_null(),
                other => panic!("the plan schema uses no other type: {other}"),
            },
        )
    }

    /// Validate one instance against the subset of JSON Schema the plan schema
    /// uses: `$ref`, `const`, `enum`, `type`, `required`, `properties`,
    /// `additionalProperties` and `items`.
    fn assert_schema_matches(
        root: &serde_json::Value,
        schema: &serde_json::Value,
        instance: &serde_json::Value,
        at: &str,
    ) {
        if let Some(reference) = schema.get("$ref").and_then(|value| value.as_str()) {
            assert_schema_matches(root, resolve_reference(root, reference), instance, at);
            return;
        }
        if let Some(expected) = schema.get("const") {
            assert_eq!(
                instance, expected,
                "{at}: the value must be the declared constant"
            );
        }
        if let Some(allowed) = schema.get("enum").and_then(|value| value.as_array()) {
            assert!(
                allowed.contains(instance),
                "{at}: {instance} is outside the closed set {allowed:?} — \
                 update the schema files and the Rust token sets together"
            );
        }
        if let Some(types) = schema.get("type") {
            assert!(
                type_matches(types, instance),
                "{at}: {instance} does not have type {types}"
            );
        }
        if let Some(properties) = schema.get("properties").and_then(|value| value.as_object()) {
            let object = instance
                .as_object()
                .unwrap_or_else(|| panic!("{at}: a schema with properties describes an object"));
            let required: Vec<&str> = schema
                .get("required")
                .and_then(|value| value.as_array())
                .map(|names| names.iter().filter_map(|name| name.as_str()).collect())
                .unwrap_or_default();
            for key in object.keys() {
                assert!(
                    properties.contains_key(key)
                        || schema.get("additionalProperties")
                            != Some(&serde_json::Value::Bool(false)),
                    "{at}: {key} is not declared — the Rust type gained a field"
                );
            }
            for key in &required {
                assert!(
                    object.contains_key(*key),
                    "{at}: required key {key} is missing — the Rust type lost a field"
                );
            }
            for (key, subschema) in properties {
                match object.get(key) {
                    Some(value) => {
                        assert_schema_matches(root, subschema, value, &format!("{at}.{key}"))
                    }
                    None => assert!(
                        !required.contains(&key.as_str()),
                        "{at}: {key} is required but absent"
                    ),
                }
            }
            if let Some(extra) = schema.get("additionalProperties") {
                if extra.is_object() {
                    for (key, value) in object {
                        if !properties.contains_key(key) {
                            assert_schema_matches(root, extra, value, &format!("{at}.{key}"));
                        }
                    }
                }
            }
        }
        if let Some(items) = schema.get("items") {
            if let Some(array) = instance.as_array() {
                for (index, value) in array.iter().enumerate() {
                    assert_schema_matches(root, items, value, &format!("{at}[{index}]"));
                }
            }
        }
    }
}
