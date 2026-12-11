# Authoring an application against the `eghil` facade

The `eghil` package is the one dependency an application takes. This guide walks
from an empty crate to a booting host that serves a route, does a model write
through the store port, and runs under an execution context.

Every example below is written against the **real** surface of
`framework/eghil/src/lib.rs` and `framework/eghil/src/builder.rs`. Where this guide
says an item is at the facade root, it is a `pub use` in that file. Items that
are only reachable through a module path are named that way, because the facade
deliberately does not flatten everything.

## 0. How the crate name resolves

The package is `eghil`, and its `[lib] name` is `eghil_framework`, so the examples
below use the `eghil::` root — the spelling a project gets when it names the
package `eghil` under the dependency key `eghil`:

```toml
[dependencies]
eghil = "0.1.0"
```

Three other spellings appear in this tree and all reach the same code:

| Where you are | Dependency key | Root you write |
| --- | --- | --- |
| A project naming the package directly | `eghil` | `eghil::` |
| This workspace's members and fixtures | `eghil-framework` (package `eghil`) | `eghil_framework::` |
| A one-dependency project on the fused distribution | `eghil` | `eghil::eghil_framework` or `eghil::framework` |

The fused `eghil` package re-exports the facade as
`pub use crate::eghil_framework as framework;`, so `eghil::framework::Eghil` and
`eghil::Eghil` are the same type. Pick one spelling per project and stay with it.

The facade is re-exports only — it adds no logic and no dependency of its own, so
taking it does not pull a database engine or an operator internal into your
build. Persistence engines are selected through an adapter, never through the
facade.

## 1. Minimal boot: `eghil::Eghil` / `eghil::Eghil`

`Eghil` and `Eghil` are the same type (`pub type Eghil = Eghil`), so the two
spellings are interchangeable and both appear in this tree.

```rust,doc-test
use eghil::prelude::*;

#[tokio::main]
async fn main() -> Result<(), eghil::AppError> {
    let app = Eghil::application("clinic-mgmt")
        .configuration("config")
        .discover_modules(".");

    assert_eq!(app.name(), "clinic-mgmt");

    let prepared = app.prepare().await?;
    assert_eq!(prepared.name(), "clinic-mgmt");

    // `prepared.config()` is the frozen configuration the host booted with.
    assert!(!prepared.config().app().env.as_str().is_empty());

    prepared.serve().await
}
```

What each call does, in the builder's own terms:

| Call | Effect |
| --- | --- |
| `Eghil::application(name)` / `Eghil::app(name)` | establishes application identity and the defaults: config path `config`, application root `.` |
| `.configuration(path)` | the config file or directory to load; a missing path falls back to the default configuration rather than failing |
| `.with_config(PlatformConfig)` | supply the configuration programmatically instead |
| `.discover_modules(root)` | the **application root** discovery runs against — pass the root, not its `modules/` subdirectory |
| `.with_provider(P)` / `.with_provider_boxed(Box<dyn Provider>)` | register a lifecycle provider |
| `.with_routes(\|router\| …)` / `.with_router(Router)` | attach the application's Axum router |
| `.prepare().await` | validate config, discover manifests, compile the graph, build the plan, boot the host |
| `.run().await` | `prepare()` then serve until Ctrl+C |
| `.run_until(future).await` | `prepare()` then serve until your own shutdown signal |

`prepare()` **fails closed**. A missing application root, a malformed
`module.toml`, or two conflicting declarations of one module are errors, not
warnings:

```rust,doc-test
use eghil::prelude::*;

#[tokio::main]
async fn main() {
    // A root that does not exist refuses preparation instead of booting an
    // empty, healthy-looking host.
    let error = Eghil::app("clinic")
        .discover_modules("this/root/does/not/exist")
        .prepare()
        .await
        .expect_err("a missing application root must refuse preparation");

    assert!(error.to_string().contains("application root does not exist"));
}
```

`with_http()` and `with_observability()` are deprecated no-ops kept for source
compatibility. Ingress is already enabled by the host, and observability
providers are registered explicitly with `with_provider`. Do not call them in new
code.

## 2. The booted application: `PreparedEghilApplication`

`prepare()` returns a `PreparedEghilApplication`, which owns the lifecycle host.
Which method you call decides who shuts down:

| Method | Returns | Shutdown |
| --- | --- | --- |
| `serve()` / `serve_until_shutdown(signal)` / `serve_with(router)` | `Result<(), AppError>` | done for you, after ingress drains |
| `router()` | `Router` | **you** keep the value and call `shutdown()` |
| `into_router_with_host()` | `(Router, Host)` | you keep the `Host` and call its shutdown |
| `into_router()` | `Router` | none — provider teardown cannot run |

`into_router()` cannot run asynchronous provider teardown, so prefer `router()`
followed by `shutdown()`, or `into_router_with_host()`, when you are hosting the
router inside your own server.

## 3. `eghil::ApplicationHost` — the boot path underneath the builder

`ApplicationHost` is the one public boot path, and `Eghil::prepare()` is a
convenience over it. Go direct when you already have a plan, or need to inject a
clock the providers should read instead of wall time:

```rust,doc-test
use eghil::{
    ApplicationHost, ApplicationPlan, MiddlewareCatalog, PlatformGraph, Provider,
};

#[tokio::main]
async fn main() {
    // An empty graph is a legal starting point: it compiles, and the plan it
    // derives carries a hash.
    let graph = PlatformGraph::compile(Vec::new()).expect("the empty graph compiles");
    let plan = ApplicationPlan::from_graph(&graph, &MiddlewareCatalog::builtin())
        .expect("the plan derives from the graph");
    assert!(!plan.hash().is_empty());

    let mut builder = ApplicationHost::builder();
    builder.with_plan(plan);

    // Adapters are lifecycle providers; `boot()` orders them by phase, name
    // and their declared dependency graph, then freezes the registry.
    let adapters: Vec<Box<dyn Provider>> = Vec::new();
    builder.with_adapters(adapters);

    let host = builder.boot().await.expect("the host boots");

    // The plan is reachable from the booted host, by value and by hash.
    assert!(host.plan().is_some());
    assert!(host.plan_hash().is_some());

    // `router_with` composes the reserved host routes with your application's.
    let app = eghil::axum::Router::new();
    let _router = host.router_with(app);
}
```

`boot()` consumes the builder even when it fails: a second `boot()` on the same
builder returns `HostError::BuilderConsumed`. Register everything first, boot
once.

`Host` derefs to the lifecycle host, so `host.registry()` reaches the frozen
`ServiceRegistry`, and `host.shutdown()` stops providers in reverse startup
order.

## 4. Routes: `RouteSpec`

A `RouteSpec` is the declarative description of one route, and it is what the
registry compiles into the application plan. The fields you will use most:

```rust,ignore
use eghil::RouteSpec;

// A plain API route: method + path + the operation it dispatches.
let route = RouteSpec {
    method: "GET".to_string(),
    path: "/api/v1/patients/{id}".to_string(),
    operation: "show".to_string(),
    capability: Some("patients.read".to_string()),
    version: "1".to_string(),
    name: Some("patients.show".to_string()),
    ..RouteSpec::default()
};
```

Notable fields beyond the basics:

- `capability` — the ability the caller must hold; `None` means the route
  declares none and the implicit group guards it.
- `public` — `true` makes the route reachable anonymously; the implicit auth
  group is stripped. Default `false`.
- `deprecated` + `sunset` — a deprecated route must name an RFC 8594 `Sunset`
  HTTP-date. The graph refuses a deprecation with no retirement date, because a
  header an operator can never act on is not a deprecation.
- `resource` / `singleton` — Laravel-style expansion. `resource = "notes"`
  expands at parse time into index/show/store/update(PUT+PATCH)/destroy;
  `singleton = true` expands the same verbs without `{id}`. Both are mutually
  exclusive with explicit `method`/`operation`.
- `middleware`, `excluded_middleware`, `group`, `plane`, `constraints`,
  `bindings`, `cache`, `view` / `view_model` — the resolution and edge behaviour
  the middleware catalog and the route plan consume.

`RouteSpec` is the *data* form. To attach routes as an Axum router through the
builder, use `with_routes`:

```rust,doc-test
use eghil::prelude::*;
use eghil::axum::routing::get;

#[tokio::main]
async fn main() -> Result<(), eghil::AppError> {
    let app = Eghil::app("saas-demo")
        .discover_modules(".")
        .with_routes(|router| router.route("/api/v1/custom", get(|| async { "ok" })));

    let prepared = app.prepare().await?;
    let router = prepared.router();
    drop(router);
    prepared.shutdown().await
}
```

## 5. `eghil::ExecutionContext` — the authority a handler runs under

`ExecutionContext` is reachable at the facade root. You do not construct one in a
handler; the edge installs it. You *do* construct one in tests and in non-HTTP
entry points, and the constructor is the builder:

```rust,doc-test
use eghil::eghil_context::{ExecutionContext, PrincipalContext, ScopeSnapshot, TenantContext};
use eghil::{AuthorizationRevision, ExecutionProfileKind, PrincipalId, TenantId};

fn context() -> Result<std::sync::Arc<ExecutionContext>, eghil::AppError> {
    let tenant = TenantContext {
        id: TenantId::new(),
        slug: "acme".to_string(),
        plan: "standard".to_string(),
    };
    let principal = PrincipalContext {
        id: PrincipalId::new(),
        display: None,
    };

    ExecutionContext::builder(
        ExecutionProfileKind::Command,
        eghil::time::OffsetDateTime::now_utc(),
    )
    .principal(principal)
    .tenant(tenant)
    // A tenant-plane MUTATION requires a resolved scope snapshot; the builder
    // refuses a writable tenant-plane context without one.
    .scope(ScopeSnapshot {
        tenant_id: Some(TenantId::new()),
        nodes: Vec::new(),
        revision: AuthorizationRevision(1),
        computed_at: eghil::time::OffsetDateTime::now_utc(),
    })
    .build()
}

let ctx = context().expect("a tenant-plane command context needs tenant, principal and scope");
assert_eq!(ctx.principal.id, ctx.principal.id);
```

Three rules the builder enforces, all of them fail-closed:

1. **A principal is required.** No principal, no context.
2. **Tenant plane requires a tenant.** `SecurityPlane::Tenant` with no
   `TenantContext` is a validation error.
3. **A tenant-plane mutation requires a scope snapshot.** A `Read` or `Report`
   profile may omit it; anything else may not.

Fields are read through `Deref<Target = ExecutionContextView>` — `ctx.tenant`,
`ctx.principal`, `ctx.profile`, `ctx.deadline`, `ctx.trace_id` — and there is
deliberately no `DerefMut`. Authority-bearing state cannot be mutated through the
`Arc` you were handed.

Two provenance checks matter when you cross a boundary:

- `ctx.is_verified_host()` is true only for a context reconstructed after a
  signed host attestation verified against a trust root and a replay store.
- `ctx.is_guest_snapshot()` is true only for a context downgraded from the
  untrusted guest ABI. Such a context **must not** cross host execution or
  persistence boundaries.

For persistence, authority comes from `ctx.ensure_verified_tenant()?`, which
fails closed unless the host attestation is live — a tenant id copied from a DTO
or a header is not authority.

## 6. `ModelDef` and the store port

Models are declared as data and written through the semantic `ModelStore` port.
The port is CRUD over validated records, not raw SQL, so a backend swap does not
touch domain code.

```rust,doc-test
use eghil::eghil_models::{FieldDef, FieldType, InMemoryModelStore, ModelDef};

fn appointment_model() -> ModelDef {
    ModelDef::new("Appointment", "appointments")
        .tenant_scoped()
        .field(FieldDef::new("id", FieldType::Uuid).required().unique())
        .field(FieldDef::new("starts_at", FieldType::Timestamp).required())
        .field(FieldDef::new("patient", FieldType::Text).sensitive())
        // Optimistic locking: every update compares this column and bumps it.
        .version_column("version")
}

let model = appointment_model();
assert_eq!(model.table, "appointments");
assert!(model.tenant_scoped);
assert!(model.soft_deletes, "soft delete is the default posture");
assert!(model.field_named("starts_at").is_some());
assert!(model.field_named("ghost").is_none());

// `InMemoryModelStore::new()` returns an `Arc<Self>`, not a bare store: the
// port is handed around behind a shared reference. The in-memory backend backs
// tests and degraded boot; production registers a pooled engine behind the
// same port.
let _store = InMemoryModelStore::new();
```

`ModelDef::new(name, table)` is the entry point; the rest is a builder chain:

| Method | Effect |
| --- | --- |
| `.tenant_scoped()` | every row is scoped by `tenant_id`; a query with no tenant sees nothing |
| `.hard_deletes()` | physical delete instead of the default `deleted_at` soft delete |
| `.field(FieldDef)` | declare a column |
| `.relation(RelationDef)` | declare a relationship |
| `.hide([...])` / `.show([...])` | drop fields from every projection / narrow the projection to exactly these |
| `.version_column("version")` | enable optimistic locking on an integer column |

`FieldDef::new(name, FieldType)` also chains: `.required()`, `.unique()`,
`.indexed()`, `.sensitive()` (redacted in logs and projections),
`.with_default(sql)`, and `.cast(spec)` — where the spec is `date`, `datetime`,
`decimal:<n>`, `json`, `array`, `enum:<a,b>`, `encrypted` or `hashed`. A model
carrying an `encrypted` field reports `is_phi() == true` and has its reads
audited; the check is deliberately an over-approximation.

The store port's shape, so you can write against it rather than against one
backend:

```rust,ignore
fn list(&self, model: &ModelDef, tenant: Option<TenantId>, filters: &[FieldFilter], opts: &ListOpts) -> Result<Page<Record>, AppError>;
fn find(&self, model: &ModelDef, id: Uuid, tenant: Option<TenantId>, include_deleted: bool) -> Result<Option<Record>, AppError>;
fn insert(&self, model: &ModelDef, record: &Record) -> Result<Record, AppError>;
fn update(&self, model: &ModelDef, id: Uuid, tenant: Option<TenantId>, changes: &Record) -> Result<Option<Record>, AppError>;
fn delete(&self, model: &ModelDef, id: Uuid, tenant: Option<TenantId>) -> Result<bool, AppError>;
```

Two contracts worth reading twice:

- **`update` carries no trash veil.** It is the raw write primitive: a trashed
  row is updated and stays trashed. The veil lives one layer up, in
  `update_filtered` and `delete`, and in the runtime's pre-read. `None` means
  "no such row", never "the row is trashed".
- **`query_raw` refuses by default.** A store that cannot evaluate a statement
  says so instead of pretending. Where it is implemented, the *store* applies
  tenant scope and the soft-delete veil — if the caller applied the scope, the
  escape hatch would be a way to forget it.

Records are JSON objects keyed by column: UUIDs are strings, timestamps are
RFC 3339 strings in UTC, numbers are JSON numbers, `jsonb` columns are nested
JSON. Both backends speak that shape.

## 7. Putting it together

```rust,doc-test
use eghil::eghil_models::{FieldDef, FieldType, InMemoryModelStore, ListOpts, ModelDef, ModelStore, Record};
use eghil::serde_json::json;
use eghil::TenantId;

#[tokio::main]
async fn main() -> Result<(), eghil::AppError> {
    let model = ModelDef::new("Note", "notes")
        .tenant_scoped()
        .field(FieldDef::new("id", FieldType::Uuid).required().unique())
        .field(FieldDef::new("title", FieldType::Text).required());

    let tenant = TenantId::new();
    let store = InMemoryModelStore::new();

    let record: Record = json!({
        "id": eghil::uuid::Uuid::new_v4().to_string(),
        "tenant_id": tenant.as_uuid().to_string(),
        "title": "first note",
    })
    .as_object()
    .cloned()
    .expect("a record is a JSON object");

    let stored = store.insert(&model, &record)?;
    assert_eq!(stored.get("title"), Some(&json!("first note")));

    // Read it back under the tenant scope it was written with.
    let options = ListOpts::default();
    let page = store.list(&model, Some(tenant), &[], &options)?;
    assert_eq!(page.items.len(), 1);

    // A different tenant sees nothing: tenant scope is applied by the store.
    let other = store.list(&model, Some(TenantId::new()), &[], &options)?;
    assert!(other.items.is_empty());

    // …and no tenant at all sees nothing either.
    let unscoped = store.list(&model, None, &[], &options)?;
    assert!(unscoped.items.is_empty());

    Ok(())
}
```

The last two assertions are the point of the section: a tenant-scoped model
queried without a tenant returns an empty page rather than every tenant's rows.
That is the framework's tenant boundary, enforced in the store rather than left
to the caller's discipline.

## 8. Where to go next

- The facade's own rustdoc is the authority on the exact export set:
  `cargo doc -p eghil --no-deps`.
- The API stability policy (`docs/API-STABILITY.md`) says what a minor or major
  bump may do to the items named here.
- `platform/eghil-contracts/api-registry.toml` is the machine-readable registry
  behind that policy; `cargo xtask surface` is the gate that keeps the two
  honest.

## A note on these examples

Every block marked `rust,doc-test` is extracted by `cargo xtask docs-test`,
compiled and run against the fused package. Blocks marked `rust,ignore` carry
surrounding context or spell out a signature or struct literal rather than an
executable program; they are explicitly exempt, not silently skipped. A bare
` ```rust ` fence would be a refusal — an unclassified example is the silent
exemption that gate exists to prevent.

**These examples have not been compiled on this checkout**, which has no staged
fused package. They are written against the real signatures in
`framework/eghil/src/lib.rs`, `framework/eghil/src/builder.rs`,
`platform/eghil-context/src/lib.rs`, `platform/eghil-entities/src/lib.rs` and
`platform/eghil-entities/src/store.rs`, so they are compile-plausible — but
"plausible" is not "verified", and this page does not claim the difference.
