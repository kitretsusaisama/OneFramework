//! The kernel enforcement point (K06): every routed operation passes
//! identity -> tenant -> capability -> policy -> admission before a handler
//! runs. Fail-closed: an absent decision is a denial.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, Response, StatusCode};
use axum::middleware::Next;
use axum::response::IntoResponse;
use keel_contracts::{AuthzRequest, AuthorizationPort, ModuleActivation};
use platform_services::authorization::{Permission, PolicyEvaluator};

use crate::guard::GuardedPrincipal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnforcementOutcome {
    Allowed,
    Denied,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnforcementError {
    Unauthenticated,
    Denied,
    TenantBudgetExhausted,
}

pub fn decide(
    evaluator: &PolicyEvaluator,
    assigned_roles: &[String],
    required: &Permission,
) -> EnforcementOutcome {
    match evaluator.check_permission(assigned_roles, required) {
        Ok(()) => EnforcementOutcome::Allowed,
        Err(_) => EnforcementOutcome::Denied,
    }
}

/// Per-tenant in-flight reservation. A reservation is released when the guard is
/// dropped, so every execution path (success, error, timeout, panic-unwind) gives
/// the slot back. `ponytail:` global mutex over the counts -- fine for admission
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
        Self { max, counts: Arc::new(Mutex::new(HashMap::new())) }
    }

    /// Reserve a slot or return `None` when the tenant is at its limit.
    pub fn try_reserve(&self, tenant: &str) -> Option<Reservation> {
        let mut counts = self.counts.lock().ok()?;
        let entry = counts.entry(tenant.to_string()).or_insert(0);
        if *entry >= self.max {
            return None;
        }
        *entry += 1;
        Some(Reservation { tenant: tenant.to_string(), counts: self.counts.clone() })
    }
}

/// Layer state: the authorization port, the capability this surface requires,
/// and the per-tenant in-flight limit.
#[derive(Clone)]
pub struct Enforcer {
    port: Arc<dyn AuthorizationPort>,
    required: String,
    budget: TenantBudget,
    /// The module this route belongs to, when it is module-scoped. `None` means
    /// the route is not gated by per-tenant activation (platform-level surface).
    module: Option<String>,
    /// Whether per-tenant activation is enforced for `module`.
    ///
    /// `None` = this enforcer was not given an activation source, so the gate
    /// is inactive (the pre-activation contract: `module_enabled: Some(true)`).
    /// `Some(port)` = consult it per request and fail closed: an activation
    /// lookup error denies, never allows.
    activation: Option<Arc<dyn ModuleActivation>>,
}

impl Enforcer {
    pub fn new(port: Arc<dyn AuthorizationPort>, required: &str, per_tenant_max: usize) -> Self {
        Self {
            port,
            required: required.to_string(),
            budget: TenantBudget::new(per_tenant_max),
            module: None,
            activation: None,
        }
    }

    /// Gate this surface on per-tenant activation of `module`.
    ///
    /// Without this the enforcer behaves exactly as before (`module_enabled:
    /// Some(true)`); with it, a tenant that has not been granted
    /// `module.<module>` is refused before authorization, and an activation
    /// lookup that errors is a denial. `keel_contracts::ModuleActivation`
    /// reads the same `capability_grants` rows `PolicyAuthz` does.
    pub fn requiring_module(
        mut self,
        module: impl Into<String>,
        activation: Arc<dyn ModuleActivation>,
    ) -> Self {
        self.module = Some(module.into());
        self.activation = Some(activation);
        self
    }

    /// Whether `module` is enabled for `tenant`, fail-closed. `None` module
    /// (not activation-scoped) is always enabled, matching the old contract.
    fn module_enabled_for(&self, tenant: keel_foundation::TenantId) -> bool {
        match (&self.module, &self.activation) {
            (Some(module), Some(port)) => match port.enabled_modules(tenant) {
                Ok(enabled) => enabled.contains(module),
                // Fail closed: a store error must not grant access.
                Err(_) => false,
            },
            _ => true,
        }
    }
}

/// Middleware: run the pipeline, fail closed, reserve before the handler, and
/// leave the resolved identity in extensions for the handler to read.
pub async fn enforce_fn(State(e): State<Enforcer>, mut req: Request<Body>, next: Next) -> Response<Body> {
    // 1. identity
    let Some(principal) = req.extensions().get::<GuardedPrincipal>().cloned() else {
        return (StatusCode::UNAUTHORIZED, "unauthenticated").into_response();
    };
    // 2. tenant
    let Some(tenant) = principal.tenant_id else {
        return (StatusCode::FORBIDDEN, "tenant scope required").into_response();
    };
    // 3. build context from the verified principal (Read profile: authorization
    //    keys on tenant+principal+capability, not profile; Read avoids the
    //    tenant-plane mutation scope requirement).
    let mut b = keel_context::ExecutionContext::builder(
            keel_foundation::ExecutionProfileKind::Read,
            time::OffsetDateTime::now_utc(),
        )
        .principal(keel_context::PrincipalContext { id: principal.principal_id, display: None })
        .tenant(keel_context::TenantContext { id: tenant, slug: String::new(), plan: String::new() });
    if let Some(abilities) = principal.abilities.clone() {
        b = b.with_credential_abilities(abilities);
    }
    let ctx = match b.build() {
        Ok(ctx) => ctx,
        Err(_) => return (StatusCode::INTERNAL_SERVER_ERROR, "context build failed").into_response(),
    };
    // 4. authorize via the security port (fail-closed).
    let decision = e.port.authorize(&ctx, &AuthzRequest {
        capability: Some(&e.required),
        resource_owner_path: None,
        resource_state: None,
        module_enabled: Some(e.module_enabled_for(keel_foundation::TenantId::from_uuid(*tenant.as_uuid()))),
        // The enforcer already resolved enablement above via its own
        // `ModuleActivation` source (for an enforcer whose authz port is not
        // `PolicyAuthz`, which would otherwise re-resolve from a snapshot).
        module: None,
        attributes: None,
    });
    if !decision.allowed {
        return (StatusCode::FORBIDDEN, "forbidden").into_response();
    }
    // 5. admission
    let _reservation = match e.budget.try_reserve(&tenant.to_string()) {
        Some(r) => r,
        None => return (StatusCode::TOO_MANY_REQUESTS, "tenant budget exhausted").into_response(),
    };
    // 6. dispatch
    req.extensions_mut().insert(principal);
    next.run(req).await
}

impl Enforcer {
    /// Wrap a router so every route runs the enforcement pipeline. Mirrors
    /// `csrf::apply`; attach it before serving.
    pub fn require(self, router: axum::Router) -> axum::Router {
        router.layer(axum::middleware::from_fn_with_state(self, enforce_fn))
    }
}
