# K06b: Authorize via AuthorizationPort + ExecutionContext

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans. Steps use checkbox (`- [ ]`).

**Goal:** Replace the K06 middleware's role-list authorization (which has no live role source and cannot authorize real traffic) with the ratified context-based `AuthorizationPort` contract, so the enforcement point actually works and matches the RFC's stated model ("the execution kernel consumes the security decision").

**Architecture:** `enforce_fn` builds an `ExecutionContext` from the resolved `GuardedPrincipal`, then calls `AuthorizationPort::authorize(&ctx, &AuthzRequest{ capability: Some(required), .. })`. `AuthzDecision.allowed` gates dispatch (fail-closed). `keel-http` gains a dependency on `keel-contracts` (which depends only on `keel-context`/`keel-foundation` — no cycle; `keel-http` already uses `keel-context`).

**Tech Stack:** Rust, axum, `platform/keel-contracts` (`AuthorizationPort`, `AuthzRequest`, `AuthzDecision`), `platform/keel-context` (`ExecutionContext::builder`, `PrincipalContext`, `TenantContext`, `ExecutionProfileKind`).

**Why this replaces the old path:** `PolicyEvaluator::check_permission` takes `assigned_roles: &[String]` and **no role resolver exists anywhere in the repo**; `GuardablePrincipal.abilities` are permission strings. The role path is dead. `AuthorizationPort` is exactly the boundary the contracts define for the kernel to consume.

---

## File Structure
- **Modify** `platform/keel-http/Cargo.toml` — add `keel-contracts = { workspace = true }`.
- **Modify** `platform/keel-http/src/enforce.rs` — `Enforcer` carries `Arc<dyn AuthorizationPort>`; `enforce_fn` builds context + authorizes.
- **Modify** `platform/keel-http/tests/enforce_tests.rs` — replace role-based tests with port-based ones (a `TestPort`).
- **Modify** `docs/superpowers/specs/2026-12-06-kelson-kernel-master-rfc.md` — K06 is now real.

---

### Task 1: Add the contracts dependency and a test port

**Files:**
- Modify: `platform/keel-http/Cargo.toml`
- Modify: `platform/keel-http/tests/enforce_tests.rs`

- [ ] **Step 1: Add the dependency**

In `platform/keel-http/Cargo.toml` `[dependencies]`, add (alphabetically near `keel-context`):
```toml
keel-contracts = { workspace = true }
```

- [ ] **Step 2: Write the failing test** — append to `platform/keel-http/tests/enforce_tests.rs`:

```rust
use keel_contracts::{AuthzDecision, AuthzRequest, AuthorizationPort};
use keel_context::ExecutionContext;

/// Test port: allows iff the requested capability is in `allow`.
struct TestPort { allow: Vec<&'static str> }
impl AuthorizationPort for TestPort {
    fn authorize(&self, _ctx: &ExecutionContext, req: &AuthzRequest<'_>) -> AuthzDecision {
        match req.capability {
            Some(c) if self.allow.contains(&c) => AuthzDecision::allow("test"),
            _ => AuthzDecision::deny("test", "not granted"),
        }
    }
}

#[test]
fn port_denies_when_capability_absent() {
    let port = TestPort { allow: vec![] };
    // `.build()` REQUIRES a principal, and a tenant-plane context requires a
    // tenant. (Confirmed: "execution context requires a principal".)
    let ctx = keel_context::ExecutionContext::builder(
        keel_context::ExecutionProfileKind::Command,
        time::OffsetDateTime::now_utc(),
    )
    .principal(keel_context::PrincipalContext {
        id: keel_foundation::PrincipalId::from_uuid(uuid::Uuid::new_v4()),
        display: None,
    })
    .tenant(keel_context::TenantContext {
        id: keel_foundation::TenantId::from_uuid(uuid::Uuid::new_v4()),
        slug: String::new(),
        plan: String::new(),
    })
    .build()
    .unwrap();
    let d = port.authorize(&ctx, &AuthzRequest { capability: Some("appointment:create"), resource_owner_path: None, resource_state: None, module_enabled: Some(true), attributes: None });
    assert!(!d.allowed);
}
```

> **Confirmed (do not re-verify):** `ExecutionProfileKind` is re-exported from `keel_context`
> (lib.rs:25). `ContextBuilder` exposes `.principal(PrincipalContext)`, `.tenant(TenantContext)`
> (both `setter_opt!`) and `.with_credential_abilities(Vec<String>)`. `.build()` fails without a
> principal; a `SecurityPlane::Tenant` (the default) context also requires a tenant.

- [ ] **Step 3: Run — expect FAIL** (`keel_contracts` unresolved). Timeout 600000 ms:
`cargo test -p keel-http --offline --test enforce_tests`

- [ ] **Step 4: Commit**
```bash
git add platform/keel-http/Cargo.toml platform/keel-http/tests/enforce_tests.rs
git commit -m "test(kernel-k06): AuthorizationPort test harness + contracts dep"
```

---

### Task 2: enforcer carries the port; enforce_fn builds context and authorizes

**Files:**
- Modify: `platform/keel-http/src/enforce.rs`

- [ ] **Step 1: Write the failing test** — append:

```rust
#[tokio::test]
async fn port_denied_request_is_forbidden_through_middleware() {
    let port: std::sync::Arc<dyn AuthorizationPort> = std::sync::Arc::new(TestPort { allow: vec![] });
    let enforcer = Enforcer::new(port, "appointment:create", 10);
    let p = keel_http::guard::guarded_unchecked_with_abilities(
        keel_foundation::PrincipalId::from_uuid(uuid::Uuid::new_v4()),
        Some(keel_foundation::TenantId::from_uuid(uuid::Uuid::new_v4())),
        keel_http::guard::GuardStrategy::Token,
        vec![],
    );
    let res = protected_app(enforcer)
        .oneshot(req_with_principal(p))
        .await
        .unwrap();
    assert_eq!(res.status(), axum::http::StatusCode::FORBIDDEN);
}
```

- [ ] **Step 2: Run — expect FAIL** (Enforcer::new signature mismatch). Then:

- [ ] **Step 3: Rewrite the relevant parts of `enforce.rs`**

Replace the `Enforcer` struct + `new` and the policy step of `enforce_fn`. Current `Enforcer` holds `evaluator: Arc<PolicyEvaluator>`; change to:

```rust
use keel_contracts::{AuthzRequest, AuthorizationPort};

#[derive(Clone)]
pub struct Enforcer {
    port: Arc<dyn AuthorizationPort>,
    required: String,   // raw capability, e.g. "appointment:create"
    budget: TenantBudget,
}

impl Enforcer {
    pub fn new(port: Arc<dyn AuthorizationPort>, required: &str, per_tenant_max: usize) -> Self {
        Self { port, required: required.to_string(), budget: TenantBudget::new(per_tenant_max) }
    }
}
```

In `enforce_fn`, after the tenant check, replace the role/policy block with context construction + port call:

```rust
// 3. build the execution context from the verified principal.
let mut builder = keel_context::ExecutionContext::builder(
        keel_context::ExecutionProfileKind::Command,
        time::OffsetDateTime::now_utc(),
    )
    .principal(keel_context::PrincipalContext { id: principal.principal_id, display: None })
    .tenant(keel_context::TenantContext { id: tenant, slug: String::new(), plan: String::new() });
if let Some(abilities) = principal.abilities.clone() {
    builder = builder.with_credential_abilities(abilities);
}
let ctx = match builder.build() {
    Ok(ctx) => ctx,
    Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "context build failed").into_response(),
};

// 4. authorize via the security port (fail-closed).
let decision = e.port.authorize(
    &ctx,
    &AuthzRequest {
        capability: Some(&e.required),
        resource_owner_path: None,
        resource_state: None,
        module_enabled: Some(true),
        attributes: None,
    },
);
if !decision.allowed {
    return (StatusCode::FORBIDDEN, "forbidden").into_response();
}
```

Then keep admission (`budget.try_reserve`) and dispatch unchanged. Remove the now-unused `decide()` + `PolicyEvaluator`/`Permission` imports from `enforce.rs` **only if nothing else uses `decide`** — but Tasks 1–2 of the old plan exported `decide` and `EnforcementOutcome`; keep `decide`/`EnforcementOutcome`/`EnforcementError` declared (they are public API already re-exported) but the middleware no longer calls `decide`. If keeping an unused `decide` triggers dead-code warnings, mark it `#[allow(dead_code)]` with a note, OR delete it and remove its re-export from `framework/keel/src/lib.rs`. **Prefer deleting** if it has no other caller (grep first: only `enforce_tests.rs` used it).

> **Verify `.build()` on a builder context is allowed without attestation** — builder contexts have `ExecutionContextOrigin::Builder`; do NOT call `ctx.ensure_verified_host()` (that's for wire/guest contexts and would fail here). The `authorize` port doesn't require it.

- [ ] **Step 4: Run tests; iterating until green**
`cargo test -p keel-http --offline --test enforce_tests`
Every prior test that used `PolicyEvaluator`/role names must be updated to the port model (the anonymous=401, tenant-reserve, drop tests still hold; delete the two role-based allow/deny tests and rely on the new port-based ones).

- [ ] **Step 5: Commit**
```bash
git add platform/keel-http/src/enforce.rs platform/keel-http/tests/enforce_tests.rs
git commit -m "feat(kernel-k06): authorize via AuthorizationPort + ExecutionContext"
```

---

### Task 3: Facade, docs, full verification

- [ ] **Step 1:** Update `framework/keel/src/lib.rs` re-export if `decide`/`EnforcementOutcome` were deleted; keep `Enforcer` exported.
- [ ] **Step 2:** `cargo check -p keel --offline` → Finished, 0 errors.
- [ ] **Step 3:** Update the K06 row in the RFC: remove the "known limitation" note and write `AuthorizationPort + ExecutionContext (K03 plumbing via builder context); port-based, fail-closed`.
- [ ] **Step 4:** Full check: `cargo test -p keel-http --offline --test enforce_tests` (all pass), `python scripts/consumer_audit.py` (violations=0), and confirm `keel-contracts` was NOT added to `crates/kernel` (`python -I -c "import tomllib;d=tomllib.load(open('crates/kernel/Cargo.toml','rb'));print(d['dependencies'].keys())"` — must still be serde/serde_json/sha2/thiserror/time/uuid).
- [ ] **Step 5:** Commit.

---

## Self-Review
- **Spec coverage:** fixes the real defect (dead role path → ratified port). K06 becomes genuinely functional.
- **Placeholders:** none; all code shown. The two former risk flags (profile re-export path; `.build()` requiring principal/tenant) are now resolved inline with verified API.
- **Deliberate scope:** this does NOT plumb `ExecutionContext` into the whole request pipeline (no `Extension<Arc<ExecutionContext>>` insertion). It builds the context locally inside the enforcement point from the already-verified `GuardablePrincipal`. Wiring a shared context into every handler is the separate K03-integration task.
