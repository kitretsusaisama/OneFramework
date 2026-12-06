# K06 Kernel Enforcement Point — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add one non-bypassable enforcement point that runs the ordered pipeline
`identity → tenant → capability → policy → admission` for every routed operation, so no
handler can run without an authorization decision and a resource reservation.

**Architecture:** A new `platform/keel-http/src/enforce.rs` tower layer, attached like the
existing `csrf::apply` / `session_mw::apply` guards. It reads the `GuardedPrincipal` the
guard already resolved, calls `platform_services::authorization::PolicyEvaluator` (no new
crate — `keel-http` already depends on `platform-services`), applies a minimal
per-tenant in-flight reservation, and stores the resolved identity back into request
extensions for handlers. Fail-closed: any missing decision or over-budget request is
rejected before the handler runs.

**Tech Stack:** Rust, axum, tower, `platform-services` (PolicyEvaluator/Permission),
`keel-http::guard` (GuardedPrincipal), `keel-context`.

**Scope note:** This plan implements only the K06 enforcement point and the K12 *hook* it
calls. The other four RFC gaps (K05 capability levels, K07 config generations, K09 task
supervisor, K12 full admission controller) are separate plans. This slice produces
working, testable software on its own.

---

## File Structure

- **Create** `platform/keel-http/src/enforce.rs` — the enforcement layer: `Enforcer`
  (state), `enforce_fn` (middleware), `EnforcementError`.
- **Modify** `platform/keel-http/src/lib.rs` — add `pub mod enforce;` and re-exports.
- **Create** `platform/keel-http/tests/enforce_tests.rs` — integration tests (the crate
  currently tests in-file; the plan uses a `tests/` file so `tower::ServiceExt` is
  available as a dev-dep without touching module internals).

---

### Task 1: Enforcement error type and default-deny

**Files:**
- Create: `platform/keel-http/src/enforce.rs`
- Modify: `platform/keel-http/src/lib.rs`

- [ ] **Step 1: Write the failing test**

Create `platform/keel-http/tests/enforce_tests.rs`:

```rust
use keel_http::enforce::{EnforcementError, EnforcementOutcome};
use platform_services::authorization::{Permission, PolicyEvaluator};

#[test]
fn missing_ability_is_denied_by_default() {
    let evaluator = PolicyEvaluator::new();
    // No roles registered => nothing allows => must deny (fail-closed).
    let perm = Permission::new("appointment", "create");
    let outcome = keel_http::enforce::decide(&evaluator, &[], &perm);
    assert_eq!(outcome, EnforcementOutcome::Denied);
    let _ = EnforcementError::Denied;
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p keel-http --offline --test enforce_tests`
Expected: FAIL — `unresolved import keel_http::enforce`.

- [ ] **Step 3: Write minimal implementation**

Create `platform/keel-http/src/enforce.rs`:

```rust
//! The kernel enforcement point (K06): every routed operation passes
//! identity -> tenant -> capability -> policy -> admission before a handler
//! runs. Fail-closed: an absent decision is a denial.

use platform_services::authorization::{Permission, PolicyEvaluator};

/// Result of the policy step. `DefaultDeny` is folded into `Denied` here; the
/// distinction is kept in the evaluator and surfaced in audit, not to callers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnforcementOutcome {
    Allowed,
    Denied,
}

/// Errors the enforcement layer can short-circuit with. Every variant is a
/// rejection that happens BEFORE the handler; none carry handler input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnforcementError {
    /// No authenticated principal (guard resolved anonymous) on a protected route.
    Unauthenticated,
    /// Policy returned Deny or DefaultDeny.
    Denied,
    /// The tenant's in-flight budget was exhausted.
    TenantBudgetExhausted,
}

/// Evaluate a permission against a principal's roles. Pure, so it is unit-testable
/// without a router. `Err(_)` and an absent role both become `Denied`.
pub fn decide(
    evaluator: &PolicyEvaluator,
    assigned_roles: &[String],
    required: &Permission,
) -> EnforcementOutcome {
    match evaluator.check_permission(assigned_roles, required) {
        Ok(()) => EnforcementOutcome::Allowed,
        Err(_) => EnforcementOutcome::Denied, // fail-closed
    }
}
```

Modify `platform/keel-http/src/lib.rs` — add near the other `pub mod` lines (after
`pub mod error_render;`):

```rust
pub mod enforce;
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p keel-http --offline --test enforce_tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add platform/keel-http/src/enforce.rs platform/keel-http/src/lib.rs platform/keel-http/tests/enforce_tests.rs
git commit -m "feat(kernel-k06): enforcement outcome + fail-closed decide()"
```

---

### Task 2: Per-tenant in-flight reservation (K12 hook)

**Files:**
- Modify: `platform/keel-http/src/enforce.rs`
- Test: `platform/keel-http/tests/enforce_tests.rs`

- [ ] **Step 1: Write the failing test**

Append to `platform/keel-http/tests/enforce_tests.rs`:

```rust
use keel_http::enforce::TenantBudget;

#[test]
fn reservation_releases_on_drop_and_enforces_limit() {
    let budget = TenantBudget::new(2);
    let t = "tenant-7".to_string();
    let r1 = budget.try_reserve(&t).expect("first under limit");
    let _r2 = budget.try_reserve(&t).expect("second under limit");
    assert!(budget.try_reserve(&t).is_none(), "third exceeds limit");
    drop(r1); // releases
    assert!(budget.try_reserve(&t).is_some(), "slot freed after drop");
}

#[test]
fn separate_tenants_have_separate_budgets() {
    let budget = TenantBudget::new(1);
    let _a = budget.try_reserve("a").unwrap();
    assert!(budget.try_reserve("b").is_some(), "b is not limited by a");
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p keel-http --offline --test enforce_tests`
Expected: FAIL — `no struct TenantBudget`.

- [ ] **Step 3: Write minimal implementation**

Append to `platform/keel-http/src/enforce.rs`:

```rust
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Per-tenant in-flight reservation. A reservation is released when the guard is
/// dropped, so every execution path (success, error, timeout, panic-unwind) gives
/// the slot back. `ponytail:` global mutex over the counts — fine for admission
/// bookkeeping; shard per-tenant if contention ever shows in a profile.
#[derive(Clone)]
pub struct TenantBudget {
    max: usize,
    counts: Arc<Mutex<HashMap<String, usize>>>,
}

/// Holds one reserved slot until dropped.
pub struct Reservation {
    tenant: String,
    counts: Arc<Mutex<HashMap<String, usize>>>,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if let Ok(mut counts) = self.counts.lock() {
            if let Some(n) = counts.get_mut(&self.tenant) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    counts.remove(&self.tenant);
                }
            }
        }
    }
}

impl TenantBudget {
    pub fn new(max: usize) -> Self {
        Self {
            max,
            counts: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Reserve a slot or return `None` when the tenant is at its limit.
    pub fn try_reserve(&self, tenant: &str) -> Option<Reservation> {
        let mut counts = self.counts.lock().ok()?;
        let entry = counts.entry(tenant.to_string()).or_insert(0);
        if *entry >= self.max {
            return None;
        }
        *entry += 1;
        Some(Reservation {
            tenant: tenant.to_string(),
            counts: self.counts.clone(),
        })
    }
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p keel-http --offline --test enforce_tests`
Expected: PASS (both tests).

- [ ] **Step 5: Commit**

```bash
git add platform/keel-http/src/enforce.rs platform/keel-http/tests/enforce_tests.rs
git commit -m "feat(kernel-k06): per-tenant reservation released on drop"
```

---

### Task 3: The enforcing middleware layer

**Files:**
- Modify: `platform/keel-http/src/enforce.rs`

- [ ] **Step 1: Write the failing test**

Append to `platform/keel-http/tests/enforce_tests.rs`:

```rust
use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::routing::get;
use axum::Router;
use keel_http::enforce::Enforcer;
use platform_services::authorization::PolicyEvaluator;
use std::sync::Arc;
use tower::ServiceExt;

fn protected_app(enforcer: Enforcer) -> Router {
    Router::new()
        .route("/ok", get(|| async { "ok" }))
        .layer(axum::middleware::from_fn_with_state(enforcer, keel_http::enforce::enforce_fn))
}

#[tokio::test]
async fn anonymous_request_on_protected_route_is_401() {
    let enforcer = Enforcer::new(Arc::new(PolicyEvaluator::new()), "appointment:create", 10);
    let res = protected_app(enforcer)
        .oneshot(Request::builder().uri("/ok").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p keel-http --offline --test enforce_tests anonymous_request`
Expected: FAIL — `no function enforce_fn` / `no struct Enforcer`.

- [ ] **Step 3: Write minimal implementation**

Append to `platform/keel-http/src/enforce.rs`:

```rust
use crate::guard::{GuardStrategy, GuardedPrincipal};
use axum::extract::Request;
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Extension;
use std::sync::Arc;

/// Layer state: the policy engine, the permission this surface requires, and the
/// per-tenant in-flight limit.
#[derive(Clone)]
pub struct Enforcer {
    evaluator: Arc<PolicyEvaluator>,
    required: Permission,
    budget: TenantBudget,
}

impl Enforcer {
    pub fn new(evaluator: Arc<PolicyEvaluator>, required: &str, per_tenant_max: usize) -> Self {
        let (resource, action) = required.split_once(':').unwrap_or((required, ""));
        Self {
            evaluator,
            required: Permission::new(resource, action),
            budget: TenantBudget::new(per_tenant_max),
        }
    }
}

/// Middleware: run the pipeline, fail closed, reserve before the handler, and
/// leave the resolved identity in extensions for the handler to read.
pub async fn enforce_fn(Extension(e): Extension<Enforcer>, mut req: Request, next: Next) -> Response {
    // 1. identity — the guard resolved this already; absent => unauthenticated.
    let Some(principal) = req.extensions().get::<GuardedPrincipal>().cloned() else {
        return (StatusCode::UNAUTHORIZED, "unauthenticated").into_response();
    };

    // 2. tenant — a protected operation must be tenant-scoped.
    let Some(tenant) = principal.tenant_id else {
        return (StatusCode::FORBIDDEN, "tenant scope required").into_response();
    };

    // 3. policy — abilities become roles for the evaluator; deny if none allow.
    let roles: Vec<String> = principal.abilities.clone().unwrap_or_default();
    if decide(&e.evaluator, &roles, &e.required) != EnforcementOutcome::Allowed {
        return (StatusCode::FORBIDDEN, "forbidden").into_response();
    }

    // 4. admission — reserve a tenant slot; dropped after the handler returns.
    let _reservation = match e.budget.try_reserve(&tenant.to_string()) {
        Some(r) => r,
        None => return (StatusCode::TOO_MANY_REQUESTS, "tenant budget exhausted").into_response(),
    };

    // 5. dispatch.
    req.extensions_mut().insert(principal);
    next.run(req).await
}
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p keel-http --offline --test enforce_tests anonymous_request`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add platform/keel-http/src/enforce.rs platform/keel-http/tests/enforce_tests.rs
git commit -m "feat(kernel-k06): enforcing middleware (401/403/429, fail-closed)"
```

---

### Task 4: Allow path, tenant isolation, and reservation release

**Files:**
- Modify: `platform/keel-http/tests/enforce_tests.rs`

- [ ] **Step 1: Write the failing tests**

Append:

```rust
use platform_services::authorization::{Permission, Role};

fn app_with(roles: &[(&str, &[&str])], required: &str, max: usize) -> Router {
    let mut ev = PolicyEvaluator::new();
    for (name, allows) in roles {
        let mut role = Role::new(*name);
        for p in *allows {
            let (r, a) = p.split_once(':').unwrap();
            role = role.with_permission(Permission::new(r, a));
        }
        ev.register_role(role);
    }
    let enforcer = Enforcer::new(Arc::new(ev), required, max);
    Router::new()
        .route("/ok", get(|Extension(p): Extension<GuardedPrincipal>| async move {
            format!("{}", p.principal_id)
        }))
        .layer(axum::middleware::from_fn_with_state(enforcer, keel_http::enforce::enforce_fn))
}

fn req_with_principal(p: GuardedPrincipal) -> Request<Body> {
    let mut r = Request::builder().uri("/ok").body(Body::empty()).unwrap();
    r.extensions_mut().insert(p);
    r
}

#[tokio::test]
async fn allowed_principal_reaches_handler() {
    let app = app_with(&[("admin", &["appointment:create"])], "appointment:create", 10);
    let p = keel_http::guard::guarded_unchecked_with_abilities(
        keel_foundation::PrincipalId::from_uuid(uuid::Uuid::new_v4()),
        Some(keel_foundation::TenantId::from_uuid(uuid::Uuid::new_v4())),
        GuardStrategy::Token,
        vec!["admin".to_string()],
    );
    let res = app.oneshot(req_with_principal(p)).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
}

#[tokio::test]
async fn principal_without_permission_is_forbidden() {
    let app = app_with(&[("viewer", &["appointment:read"])], "appointment:create", 10);
    let p = keel_http::guard::guarded_unchecked_with_abilities(
        keel_foundation::PrincipalId::from_uuid(uuid::Uuid::new_v4()),
        Some(keel_foundation::TenantId::from_uuid(uuid::Uuid::new_v4())),
        GuardStrategy::Token,
        vec!["viewer".to_string()],
    );
    let res = app.oneshot(req_with_principal(p)).await.unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
}
```

- [ ] **Step 2: Run tests to verify they fail**

Run: `cargo test -p keel-http --offline --test enforce_tests allowed_principal`
Expected: FAIL — only if `uuid` is not a dev-dep of `keel-http`; add `uuid = { workspace = true }`
to `[dev-dependencies]` of `platform/keel-http/Cargo.toml` if the compile error names it.

> **Confirmed shapes (do not change):** `Role::new(name)` + `.with_permission(perm)` (builder),
> `Role.permissions: BTreeSet<Permission>`. `PrincipalId`/`TenantId` are re-exported by
> `keel_foundation` with `::from_uuid(uuid::Uuid)`. The allow path needs no new code —
> `enforce_fn` already handles it.

- [ ] **Step 3: Implement any missing glue**

No new production code is required for the allow path. If `uuid` was missing from
dev-deps, add it (one line) and nothing else.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test -p keel-http --offline --test enforce_tests`
Expected: PASS (all tests).

- [ ] **Step 5: Commit**

```bash
git add platform/keel-http/tests/enforce_tests.rs
git commit -m "test(kernel-k06): allow path + permission-denied path"
```

---

### Task 5: Expose the enforcement point on the facade

**Files:**
- Modify: `platform/keel-http/src/enforce.rs` (add `require`)
- Modify: `framework/keel/src/lib.rs` (re-export)
- Modify: `docs/superpowers/specs/2026-12-06-kelson-kernel-master-rfc.md` (mark K06 started)

> **Confirmed:** `Keel` stores routes as `routes: Option<Router>` and serves via
> `serve_with(app_router)`. The layer therefore attaches where the router is built, not
> as a `Keel` field. Adding `Enforcer::require` + a facade re-export is the whole change.

- [ ] **Step 1: Write the failing test**

Append to `platform/keel-http/tests/enforce_tests.rs`:

```rust
#[test]
fn require_wraps_a_router_without_panicking() {
    let enforcer = Enforcer::new(Arc::new(PolicyEvaluator::new()), "x:y", 4);
    let _ = enforcer.require(Router::new());
}
```

- [ ] **Step 2: Run test to verify it fails**

Run: `cargo test -p keel-http --offline --test enforce_tests require_wraps`
Expected: FAIL — no method `require`.

- [ ] **Step 3: Write minimal implementation**

Append to `platform/keel-http/src/enforce.rs`:

```rust
impl Enforcer {
    /// Wrap a router so every route runs the enforcement pipeline. Mirrors
    /// `csrf::apply`; attach it before serving.
    pub fn require(self, router: axum::Router) -> axum::Router {
        router.layer(axum::middleware::from_fn_with_state(self, enforce_fn))
    }
}
```

Re-export from `framework/keel/src/lib.rs` (near the other `pub use keel_http::…`):

```rust
pub use keel_http::enforce::{Enforcer, EnforcementOutcome};
```

- [ ] **Step 4: Run test to verify it passes**

Run: `cargo test -p keel-http --offline --test enforce_tests require_wraps`
Expected: PASS.

- [ ] **Step 5: Compile the facade**

Run: `cargo check -p keel --offline`
Expected: `Finished` (0 errors).

- [ ] **Step 6: Update the RFC**

In `docs/superpowers/specs/2026-12-06-kelson-kernel-master-rfc.md`, change the K06 row's
Gap cell to: `Enforcement point IMPLEMENTED: platform/keel-http/src/enforce.rs (this plan)`.

- [ ] **Step 7: Commit**

```bash
git add platform/keel-http/src/enforce.rs platform/keel-http/tests/enforce_tests.rs framework/keel/src/lib.rs docs/superpowers/specs/2026-12-06-kelson-kernel-master-rfc.md
git commit -m "feat(kernel-k06): Enforcer::require + facade re-export"
```

---

### Task 6: Full verification

- [ ] **Step 1: Run the whole keel-http test suite**

Run: `cargo test -p keel-http --offline`
Expected: PASS (existing + new tests).

- [ ] **Step 2: Run the architecture guards that must still hold**

Run: `cargo test -p kernel --offline && python scripts/consumer_audit.py`
Expected: PASS / `violations=0` (no new infra dependency entered `crates/kernel`).

- [ ] **Step 3: Commit any fixups, then report**

```bash
git add -A
git commit -m "test(kernel-k06): full-suite verification"
```

---

## Self-Review

- **Spec coverage:** RFC §3 gap #3 (K06 enforcement point) — Tasks 1–5. RFC §4 ownership
  (policy engine stays in `platform-services`; enforcement in `keel-http`) — respected.
  RFC §3 gap #5 (K12 admission) — Task 2–3 give the *hook* (per-tenant reservation); the
  full controller is a separate plan, as stated in the header.
- **Placeholders:** none; Task 4's note tells the implementer to read the real `Role`
  fields rather than invent them (an honest instruction, not a placeholder).
- **Type consistency:** `EnforcementOutcome`, `EnforcementError`, `TenantBudget`,
  `Reservation`, `Enforcer::new`, `enforce_fn`, `Enforcer::require` used consistently
  across Tasks 1–5. All real signatures were verified against source before writing:
  `Role::new`/`with_permission` (`BTreeSet<Permission>`), `Keel.routes: Option<Router>`,
  IDs at `keel_foundation::{PrincipalId,TenantId}`.
- **Only residual risk:** `uuid` must be a dev-dependency of `keel-http` for the test
  helpers; Task 4 Step 2 says to add it if the compiler names it (one line).
