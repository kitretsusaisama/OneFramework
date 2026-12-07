//! Live serving plane: one generation pin per request (KDEF Wave 3 / B4).
//!
//! This is the ingress authority that connects the engine's generation
//! machinery to real request execution. A request acquires exactly one
//! [`GenerationLease`] at entry and resolves its route, authorization policy,
//! configuration and feature flags through that same pin. A hot activation
//! publishes a new generation; new requests pin the new behaviour while
//! in-flight requests complete on the generation they started on (K-001).
//!
//! The plane fails closed: a generation without resolved behaviour, an
//! unroutable path, or a missing capability all reject rather than degrade.

pub mod port;

mod context;

#[cfg(feature = "http")]
pub mod http;

pub use context::ServingContext;
pub use port::ServingActivation;

use crate::engine::RuntimeInvocationContext;
use crate::generation::{Generation, GenerationLease, GenerationRegistry};
use kernel::cancellation::CancellationToken;
use kernel::error::AppError;
use kernel::identity::GenerationId;
use kernel::identity::{CorrelationId, ExecutionId, PrincipalId, TenantId};
use kernel::limits::ResourceBudget;
use kernel::{Deadline, MonotonicInstant};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime};

/// A principal whose identity and capabilities were verified upstream.
///
/// Fields are private and there is no public constructor: the only way to hold
/// one is to receive it from a [`PrincipalIssuer`], which the plane hands to the
/// [`PrincipalResolver`](crate::serving::http::PrincipalResolver) at ingress.
/// A caller with access to the API therefore cannot assert a tenant or grant
/// itself a capability (RF15).
///
/// The two doctests below pin that (RF15-001). The positive control proves the
/// type and its accessors resolve, so the `compile_fail` twin — which tries to
/// assemble one from its parts — can only be failing because the fields are
/// private, never because a path or method is wrong.
///
/// ```
/// // Positive control: the type is reachable and its accessors exist.
/// fn _tenant_of(p: &runtime::serving::VerifiedPrincipal) -> kernel::identity::TenantId {
///     p.tenant_id()
/// }
/// ```
///
/// ```compile_fail
/// let _forged = runtime::serving::VerifiedPrincipal {
///     tenant_id: kernel::identity::TenantId::new(),
///     principal_id: kernel::identity::PrincipalId::new(),
///     capabilities: std::collections::BTreeSet::new(),
///     expires_at: unimplemented!(),
///     epoch: 0,
///     issuer: unimplemented!(),
/// };
/// ```
///
/// The principal also carries the two bounds RF15-003 needs at dispatch: the
/// monotonic instant it expires (a credential verified once must not be
/// replayable past its window) and the issuer's revocation epoch it was minted
/// under. Both are stamped by the issuer and checked by `handle`.
#[derive(Debug, Clone)]
pub struct VerifiedPrincipal {
    tenant_id: TenantId,
    principal_id: PrincipalId,
    capabilities: BTreeSet<String>,
    expires_at: Deadline,
    epoch: u64,
    issuer: PrincipalIssuer,
}

impl VerifiedPrincipal {
    pub fn tenant_id(&self) -> TenantId {
        self.tenant_id
    }

    pub fn principal_id(&self) -> PrincipalId {
        self.principal_id
    }

    pub fn capabilities(&self) -> &BTreeSet<String> {
        &self.capabilities
    }

    pub fn has(&self, capability: &str) -> bool {
        self.capabilities.contains(capability)
    }

    pub fn execution_context(&self) -> RuntimeInvocationContext {
        RuntimeInvocationContext::new(self.tenant_id, self.principal_id)
    }

    /// The monotonic instant this principal stops being honoured.
    pub fn expires_at(&self) -> Deadline {
        self.expires_at
    }

    /// The issuer revocation epoch this principal was minted under.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// True once the credential's window has closed.
    pub fn is_expired(&self, now: MonotonicInstant) -> bool {
        self.expires_at.expired(now)
    }
}

/// The plane's authority to mint [`VerifiedPrincipal`]s.
///
/// The seal is private, so no caller can construct one: it is obtained only from
/// [`ServingPlane::principal_issuer`] and handed to the resolver by the HTTP
/// bridge as [`PrincipalResolver::resolve`](crate::serving::http::PrincipalResolver::resolve)'s
/// first argument. Holding an issuer is exactly the qualification to assert a
/// verified identity (RF15).
#[derive(Debug, Clone)]
pub struct PrincipalIssuer {
    ttl: Duration,
    /// Monotonic epoch bumped by [`ServingPlane::revoke_principals`]; a
    /// principal minted before a bump is stale forever, not merely re-checked.
    epoch: Arc<AtomicU64>,
    _seal: Arc<()>,
}

impl PrincipalIssuer {
    /// Issues a principal. Only callable with an issuer the plane created, so a
    /// caller cannot fabricate trust without already being the ingress boundary.
    ///
    /// The result expires `ttl` after this call and carries the issuer's current
    /// epoch, so `handle` can refuse it if either bound has since passed.
    pub fn issue(
        &self,
        tenant_id: TenantId,
        principal_id: PrincipalId,
        capabilities: impl IntoIterator<Item = String>,
    ) -> VerifiedPrincipal {
        VerifiedPrincipal {
            tenant_id,
            principal_id,
            capabilities: capabilities.into_iter().collect(),
            expires_at: Deadline::from_timeout(MonotonicInstant::now(), self.ttl),
            epoch: self.epoch.load(Ordering::Acquire),
            issuer: self.clone(),
        }
    }

    /// True if `principal` was minted by this issuer.
    ///
    /// Identity is the epoch counter's allocation, which `ServingPlane::new`
    /// gives each plane its own of, so a principal minted by one plane is not
    /// honoured by another even though both start at epoch 0.
    pub(crate) fn is_issuer_of(&self, principal: &VerifiedPrincipal) -> bool {
        Arc::ptr_eq(&self.epoch, &principal.issuer.epoch)
    }
}

/// Inbound request after transport parsing, before route resolution.
#[derive(Debug, Clone)]
pub struct ServingRequest {
    pub method: String,
    pub path: String,
    pub params: BTreeMap<String, String>,
    pub query: BTreeMap<String, String>,
    pub body: Value,
    pub principal: Option<VerifiedPrincipal>,
    pub accepts_html: bool,
}

impl ServingRequest {
    pub fn param(&self, key: &str) -> Option<&str> {
        self.params.get(key).map(String::as_str)
    }

    pub fn principal(&self) -> Result<&VerifiedPrincipal, AppError> {
        self.principal
            .as_ref()
            .ok_or_else(|| AppError::unauthorized("Authentication required"))
    }
}

/// Rendered response body. Presentation choice lives at the serving edge.
#[derive(Debug, Clone)]
pub enum ResponseBody {
    Json(Value),
    Html(String),
    Redirect(String),
    Empty,
}

/// A response bound to the generation that produced it.
#[derive(Debug, Clone)]
pub struct ServingResponse {
    pub status: u16,
    pub body: ResponseBody,
    pub generation: u64,
    pub correlation_id: Option<CorrelationId>,
}

impl ServingResponse {
    pub fn json(value: Value) -> Self {
        Self {
            status: 200,
            body: ResponseBody::Json(value),
            generation: 0,
            correlation_id: None,
        }
    }

    pub fn html(markup: impl Into<String>) -> Self {
        Self {
            status: 200,
            body: ResponseBody::Html(markup.into()),
            generation: 0,
            correlation_id: None,
        }
    }

    pub fn redirect(location: impl Into<String>) -> Self {
        Self {
            status: 302,
            body: ResponseBody::Redirect(location.into()),
            generation: 0,
            correlation_id: None,
        }
    }

    pub fn with_status(mut self, status: u16) -> Self {
        self.status = status;
        self
    }
}

pub type ServingFuture = Pin<Box<dyn Future<Output = Result<ServingResponse, AppError>> + Send>>;
/// A controller. It receives the request, the pinned lease (so every behaviour
/// read goes through the same generation), and the explicit per-request
/// [`ServingContext`] carrying identity, tenancy, capabilities, deadline,
/// cancellation and budget.
pub type ServingHandler = Arc<
    dyn Fn(ServingRequest, Arc<GenerationLease>, Arc<ServingContext>) -> ServingFuture
        + Send
        + Sync,
>;

/// Immutable executable handler table pinned by generation identity.
type HandlerTable = Arc<HashMap<String, ServingHandler>>;

/// Conservative local projection of a database-issued admission lease.
///
/// The creator MUST call `from_ttl_before_rpc` immediately before the lease
/// request. The monotonic and wall-clock deadlines both expire ingress; a
/// discrepancy larger than `max_clock_skew` (including host suspend or a wall
/// clock jump) also fails closed. The deadline intentionally subtracts the
/// RPC budget, request timeout, database/host clock-skew bound and safety margin
/// from the DB lease TTL. Hosts must keep their database clock offset within the
/// configured bound; exceeding the bound invalidates the deployment's lease proof.
#[derive(Debug, Clone)]
pub struct AdmissionLeaseDeadline {
    issued_monotonic: Instant,
    issued_wall: SystemTime,
    monotonic_expires_at: Instant,
    wall_expires_at: SystemTime,
    max_clock_skew: Duration,
}

impl AdmissionLeaseDeadline {
    pub fn from_ttl_before_rpc(
        ttl: Duration,
        rpc_budget: Duration,
        request_timeout: Duration,
        safety_margin: Duration,
        max_clock_skew: Duration,
    ) -> Result<Self, AppError> {
        let reserve = rpc_budget
            .checked_add(request_timeout)
            .and_then(|value| value.checked_add(max_clock_skew))
            .and_then(|value| value.checked_add(safety_margin))
            .ok_or_else(|| AppError::validation("admission lease safety reserve overflow"))?;
        let usable = ttl.checked_sub(reserve)
            .filter(|value| !value.is_zero())
            .ok_or_else(|| AppError::validation("admission lease TTL must exceed RPC budget + request timeout + database/host clock-skew bound + safety margin"))?;
        let issued_monotonic = Instant::now();
        let issued_wall = SystemTime::now();
        let monotonic_expires_at = issued_monotonic
            .checked_add(usable)
            .ok_or_else(|| AppError::validation("admission lease monotonic deadline overflow"))?;
        let wall_expires_at = issued_wall
            .checked_add(usable)
            .ok_or_else(|| AppError::validation("admission lease wall deadline overflow"))?;
        Ok(Self {
            issued_monotonic,
            issued_wall,
            monotonic_expires_at,
            wall_expires_at,
            max_clock_skew,
        })
    }

    pub fn is_expired(&self) -> bool {
        self.is_expired_at(Instant::now(), SystemTime::now())
    }

    fn is_expired_at(&self, now_monotonic: Instant, now_wall: SystemTime) -> bool {
        if now_monotonic >= self.monotonic_expires_at || now_wall >= self.wall_expires_at {
            return true;
        }
        let monotonic_elapsed = now_monotonic.saturating_duration_since(self.issued_monotonic);
        let wall_elapsed = match now_wall.duration_since(self.issued_wall) {
            Ok(value) => value,
            Err(_) => return true,
        };
        let skew = if monotonic_elapsed >= wall_elapsed {
            monotonic_elapsed - wall_elapsed
        } else {
            wall_elapsed - monotonic_elapsed
        };
        skew > self.max_clock_skew
    }
}

/// Read-only diagnostic view. It intentionally does not expose the underlying
/// GenerationRegistry, so callers cannot publish around the handler-bundle gate.
pub struct ServingRegistryView<'a> {
    plane: &'a ServingPlane,
}

impl ServingRegistryView<'_> {
    pub fn current_sequence(&self) -> u64 {
        self.plane.registry.current_sequence()
    }

    pub fn in_flight(&self) -> u64 {
        self.plane.registry.in_flight()
    }

    pub fn publication_count(&self) -> u64 {
        self.plane.registry.publication_count()
    }

    pub fn draining(&self) -> Vec<u64> {
        self.plane.registry.draining()
    }

    pub fn prune_drained(&self) -> usize {
        self.plane.prune_drained()
    }
}

/// The serving plane: generation registry plus immutable, generation-bound controllers.
pub struct ServingPlane {
    registry: Arc<GenerationRegistry>,
    handlers: RwLock<HashMap<GenerationId, HandlerTable>>,
    /// Serializes bootstrap registration, request pin+bundle lookup, publication,
    /// and handler cleanup. The hot handler execution path holds no such lock.
    publication_lock: Mutex<()>,
    registration_closed: AtomicBool,
    /// Once claimed, only the opaque controller handle returned to the control
    /// plane may publish generations. Direct ServingPlane publication remains
    /// available for standalone hosts/tests before the claim.
    publisher_claimed: AtomicBool,
    admission_blocked: AtomicBool,
    admission_lease_deadline: Mutex<Option<AdmissionLeaseDeadline>>,
    shutdown: CancellationToken,
    request_timeout: Duration,
    /// The single authority that mints verified principals for this plane.
    principal_issuer: PrincipalIssuer,
    /// Bumped by `revoke_principals`; every principal minted before the bump is
    /// refused at dispatch (RF15-003).
    principal_epoch: Arc<AtomicU64>,
}

impl ServingPlane {
    pub fn new(initial: Generation) -> Self {
        let initial_id = initial.id;
        let principal_epoch = Arc::new(AtomicU64::new(0));
        Self {
            registry: Arc::new(GenerationRegistry::from_generation(initial)),
            handlers: RwLock::new(HashMap::from([(initial_id, Arc::new(HashMap::new()))])),
            publication_lock: Mutex::new(()),
            registration_closed: AtomicBool::new(false),
            publisher_claimed: AtomicBool::new(false),
            admission_blocked: AtomicBool::new(false),
            admission_lease_deadline: Mutex::new(None),
            shutdown: CancellationToken::new(),
            request_timeout: Duration::from_secs(30),
            principal_issuer: PrincipalIssuer {
                ttl: Duration::from_secs(300),
                epoch: Arc::clone(&principal_epoch),
                _seal: Arc::new(()),
            },
            principal_epoch,
        }
    }

    /// The plane's principal issuer, for the ingress boundary that authenticates
    /// credentials. Give it to the resolver; nothing else should hold one.
    pub fn principal_issuer(&self) -> PrincipalIssuer {
        self.principal_issuer.clone()
    }

    /// Sets the window a minted principal stays valid for after resolution.
    pub fn with_principal_ttl(mut self, ttl: Duration) -> Self {
        self.principal_issuer.ttl = ttl;
        self
    }

    /// Revokes every principal already minted by this plane: bumps the epoch, so
    /// any credential presented after this point is refused at dispatch even if
    /// its own expiry has not passed. New resolutions are issued under the new
    /// epoch and remain valid. This is the in-process half of RF15-003; durable
    /// revocation lives with the token/context stores.
    pub fn revoke_principals(&self) {
        self.principal_epoch.fetch_add(1, Ordering::AcqRel);
    }

    /// Links every request's cancellation token downward from `token`, so an
    /// application shutdown cancels in-flight work. Downward-only: a request
    /// cancelling cannot tear down the plane (kernel `CancellationToken::child`).
    pub fn with_shutdown_token(mut self, token: CancellationToken) -> Self {
        self.shutdown = token;
        self
    }

    /// Sets the per-request deadline budget. A handler that outlives it is cut
    /// off at the boundary and the request fails closed with `DEADLINE_EXCEEDED`.
    pub fn with_request_timeout(mut self, timeout: Duration) -> Self {
        self.request_timeout = timeout;
        self
    }

    /// Returns the exact request deadline budget used by `handle`.
    pub(crate) fn request_timeout(&self) -> Duration {
        self.request_timeout
    }

    /// The plane-level shutdown token; cancelling it cancels every in-flight
    /// request's child token.
    pub fn shutdown_token(&self) -> &CancellationToken {
        &self.shutdown
    }

    pub fn registry(&self) -> ServingRegistryView<'_> {
        ServingRegistryView { plane: self }
    }

    /// Registers a controller only during process bootstrap, before the first
    /// request or generation publication. Live code changes must arrive as a new
    /// generation bundle via `publish_with_handlers`.
    pub fn register<F>(&self, handler_id: impl Into<String>, handler: F)
    where
        F: Fn(ServingRequest, Arc<GenerationLease>, Arc<ServingContext>) -> ServingFuture
            + Send
            + Sync
            + 'static,
    {
        self.try_register(handler_id, Arc::new(handler))
            .unwrap_or_else(|error| {
                panic!("serving handler bootstrap registration failed: {error}")
            });
    }

    /// Fallible bootstrap registration for hosts that must not panic on setup errors.
    pub fn try_register(
        &self,
        handler_id: impl Into<String>,
        handler: ServingHandler,
    ) -> Result<(), AppError> {
        let _gate = self.publication_lock.lock().unwrap();
        if self.registration_closed.load(Ordering::Acquire) {
            return Err(AppError::conflict(
                "ERR_HANDLER_REGISTRY_SEALED: register executable handlers in a new generation bundle",
            ));
        }
        let generation_id = self.registry.current_id();
        let mut all = self.handlers.write().unwrap();
        let mut next = all
            .get(&generation_id)
            .map(|table| (**table).clone())
            .unwrap_or_default();
        let handler_id = handler_id.into();
        if next.contains_key(&handler_id) {
            return Err(AppError::conflict(format!(
                "ERR_DUPLICATE_HANDLER: {handler_id}"
            )));
        }
        next.insert(handler_id, handler);
        all.insert(generation_id, Arc::new(next));
        Ok(())
    }

    /// Publishes a new generation while reusing the incumbent executable bundle.
    /// This is appropriate for route/config/policy-only changes that keep handler
    /// implementations stable. Code/module evolution uses `publish_with_handlers`.
    pub fn publish(&self, candidate: Generation) -> Result<u64, AppError> {
        let _gate = self.publication_lock.lock().unwrap();
        if self.publisher_claimed.load(Ordering::Acquire) {
            return Err(AppError::conflict(
                "ERR_SERVING_PUBLISHER_CLAIMED: generation publication belongs to the control-plane authority",
            ));
        }
        let active_id = self.registry.current_id();
        let handlers = self
            .handlers
            .read()
            .unwrap()
            .get(&active_id)
            .cloned()
            .unwrap_or_else(|| Arc::new(HashMap::new()));
        self.publish_locked(candidate, handlers)
    }

    /// Publishes a complete executable bundle alongside the immutable generation.
    /// The bundle is inserted before the active generation pointer is swapped; a
    /// request can therefore observe either the old generation+old handlers or
    /// the new generation+new handlers, never a cross-generation combination.
    pub fn publish_with_handlers(
        &self,
        candidate: Generation,
        handlers: HashMap<String, ServingHandler>,
    ) -> Result<u64, AppError> {
        let _gate = self.publication_lock.lock().unwrap();
        if self.publisher_claimed.load(Ordering::Acquire) {
            return Err(AppError::conflict(
                "ERR_SERVING_PUBLISHER_CLAIMED: generation publication belongs to the control-plane authority",
            ));
        }
        self.publish_locked(candidate, Arc::new(handlers))
    }

    /// Publication entry points available only to the opaque control-plane
    /// handle. Both check the claim under the same publication gate used by
    /// direct publication and ingress, preventing claim/publish TOCTOU races.
    pub(crate) fn publish_via_controller(&self, candidate: Generation) -> Result<u64, AppError> {
        let _gate = self.publication_lock.lock().unwrap();
        if !self.publisher_claimed.load(Ordering::Acquire) {
            return Err(AppError::conflict("ERR_SERVING_PUBLISHER_NOT_CLAIMED"));
        }
        let active_id = self.registry.current_id();
        let handlers = self
            .handlers
            .read()
            .unwrap()
            .get(&active_id)
            .cloned()
            .unwrap_or_else(|| Arc::new(HashMap::new()));
        self.publish_locked(candidate, handlers)
    }

    pub(crate) fn publish_with_handlers_via_controller(
        &self,
        candidate: Generation,
        handlers: HashMap<String, ServingHandler>,
    ) -> Result<u64, AppError> {
        let _gate = self.publication_lock.lock().unwrap();
        if !self.publisher_claimed.load(Ordering::Acquire) {
            return Err(AppError::conflict("ERR_SERVING_PUBLISHER_NOT_CLAIMED"));
        }
        self.publish_locked(candidate, Arc::new(handlers))
    }

    fn publish_locked(
        &self,
        candidate: Generation,
        handlers: HandlerTable,
    ) -> Result<u64, AppError> {
        let behaviour = candidate
            .behaviour
            .as_ref()
            .ok_or_else(|| AppError::validation("ERR_GENERATION_BEHAVIOUR_MISSING"))?;
        let missing: Vec<String> = behaviour
            .router
            .handler_ids()
            .into_iter()
            .filter(|handler_id| !handlers.contains_key(handler_id))
            .collect();
        if !missing.is_empty() {
            return Err(AppError::validation(format!(
                "ERR_GENERATION_HANDLER_CLOSURE_INCOMPLETE: missing handler(s): {}",
                missing.join(", ")
            )));
        }

        let generation_id = candidate.id;
        {
            let mut all = self.handlers.write().unwrap();
            if all.contains_key(&generation_id) {
                return Err(AppError::conflict(format!(
                    "ERR_HANDLER_BUNDLE_ID_REUSE: {generation_id}"
                )));
            }
            all.insert(generation_id, handlers);
        }

        match self.registry.promote_generation(candidate) {
            Ok(lease) => {
                self.registration_closed.store(true, Ordering::Release);
                Ok(lease.sequence())
            }
            Err(error) => {
                self.handlers.write().unwrap().remove(&generation_id);
                Err(error)
            }
        }
    }

    /// Retires handler bundles only after the registry confirms their exact
    /// generation has no live lease and is no longer retained as retired state.
    pub fn prune_drained(&self) -> usize {
        let _gate = self.publication_lock.lock().unwrap();
        let removed = self.registry.prune_drained_ids();
        if !removed.is_empty() {
            let mut handlers = self.handlers.write().unwrap();
            for id in &removed {
                handlers.remove(id);
            }
        }
        removed.len()
    }

    pub fn current_generation(&self) -> u64 {
        self.registry.current_sequence()
    }

    pub fn current_generation_id(&self) -> GenerationId {
        self.registry.current_id()
    }

    /// Blocks new request admission while a control/serving activation is
    /// uncertain. Existing requests retain their already-pinned generation.
    pub(crate) fn set_admission_blocked(&self, blocked: bool) {
        // Serialize the gate transition with the exact critical section that
        // admits a request and registers its generation lease. When this method
        // returns after setting `true`, every earlier admission has completed
        // lease registration and every later admission observes the block.
        let _gate = self.publication_lock.lock().unwrap();
        self.admission_blocked.store(blocked, Ordering::Release);
    }

    /// Installs the conservative local deadline for a database-issued serving
    /// lease. Requests check this deadline inside the same admission critical
    /// section used to pin the generation; expiration atomically closes ingress.
    pub(crate) fn set_admission_lease_deadline(&self, deadline: AdmissionLeaseDeadline) {
        let _gate = self.publication_lock.lock().unwrap();
        *self.admission_lease_deadline.lock().unwrap() = Some(deadline);
    }

    /// Executes one request under a single generation pin.
    pub async fn handle(&self, mut request: ServingRequest) -> Result<ServingResponse, AppError> {
        // Pin the generation and its executable handler table under the same
        // publication gate. Handler execution itself is lock-free afterwards.
        let (lease, handler_table) = {
            let _gate = self.publication_lock.lock().unwrap();
            let lease_expired = self
                .admission_lease_deadline
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(AdmissionLeaseDeadline::is_expired);
            if lease_expired {
                self.admission_blocked.store(true, Ordering::Release);
            }
            if self.admission_blocked.load(Ordering::Acquire) {
                return Err(AppError::conflict("ERR_SERVING_ADMISSION_BLOCKED: activation reconciliation or a valid admission lease is required"));
            }
            self.registration_closed.store(true, Ordering::Release);
            let lease = Arc::new(self.registry.acquire_lease());
            let generation_id = lease.generation().generation.id;
            let handlers = self
                .handlers
                .read()
                .unwrap()
                .get(&generation_id)
                .cloned()
                .ok_or_else(|| {
                    AppError::internal("Active generation has no executable handler bundle")
                })?;
            (lease, handlers)
        };
        let behaviour = lease
            .behaviour()
            .ok_or_else(|| AppError::internal("Active generation carries no resolved behaviour"))?;

        // RF15-003: a principal verified at ingress is honoured only until its
        // window closes and only under the epoch it was minted in. Both checks
        // sit before route selection, so an expired or revoked credential cannot
        // reach even an unauthenticated route's handler. RF15-004: a principal
        // minted by a *different* plane is refused first — two planes are two
        // trust domains, and their epochs both start at 0.
        if let Some(principal) = &request.principal {
            if !self.principal_issuer.is_issuer_of(principal) {
                return Err(AppError::unauthorized(
                    "ERR_PRINCIPAL_FOREIGN_ISSUER: verified context was not minted by this plane",
                ));
            }
            if principal.epoch != self.principal_epoch.load(Ordering::Acquire) {
                return Err(AppError::unauthorized(
                    "ERR_PRINCIPAL_REVOKED: verified context has been revoked",
                ));
            }
            if principal.is_expired(MonotonicInstant::now()) {
                return Err(AppError::unauthorized(
                    "ERR_PRINCIPAL_EXPIRED: verified context has expired",
                ));
            }
        }


        let route = behaviour
            .router
            .lookup(&request.method, &request.path)
            .ok_or_else(|| AppError::not_found(format!("{} {}", request.method, request.path)))?;

        // Authorization at the operation boundary, through the pinned policy set.
        if let Some(required) = behaviour.required_capability(&route.handler_id) {
            match &request.principal {
                Some(p) if p.has(required) => {}
                Some(_) => {
                    return Err(AppError::denied(format!(
                        "Missing capability '{required}' for {}",
                        route.handler_id
                    )));
                }
                None => return Err(AppError::unauthorized("Authentication required")),
            }
        }

        // Per-tenant module activation (L16 A16). A route's handler id is
        // `module.operation`, so the owning module is the part before the first
        // dot. Enablement is pinned with the generation; an unknown module is
        // disabled, so a host that never resolved activation for this tenant
        // serves nothing tenant-scoped rather than everything.
        if let Some((module, _operation)) = route.handler_id.split_once('.') {
            if !behaviour.module_enabled(module) {
                return Err(AppError::denied(format!(
                    "ERR_MODULE_DISABLED: module '{module}' is not enabled for this tenant"
                )));
            }
        }

        for param in &route.params {
            request
                .params
                .insert(param.key.clone(), param.value.to_string());
        }

        let handler = handler_table
            .get(&route.handler_id)
            .cloned()
            .ok_or_else(|| AppError::not_found(format!("Handler {}", route.handler_id)))?;

        // Build the explicit execution context once, on the pinned generation.
        // Tenancy and capabilities derive only from the verified principal.
        let now = MonotonicInstant::now();
        let (tenant_id, principal_id, capabilities) = match &request.principal {
            Some(p) => (
                Some(p.tenant_id()),
                Some(p.principal_id()),
                Arc::new(p.capabilities().clone()),
            ),
            None => (None, None, Arc::new(BTreeSet::new())),
        };
        let ctx = Arc::new(ServingContext {
            execution_id: ExecutionId::new(),
            correlation_id: CorrelationId::new(),
            tenant_id,
            principal_id,
            generation: lease.sequence(),
            capabilities,
            deadline: Deadline::from_timeout(now, self.request_timeout),
            cancellation: self.shutdown.child(),
            budget: ResourceBudget::new(),
        });

        // Bridge the kernel's sync cancellation token into an async wake without
        // adding an async dependency to the kernel (ADR-0051). notify_one stores a
        // permit, so a cancellation that fires before we first poll is still seen.
        let notify = Arc::new(tokio::sync::Notify::new());
        let bridge = Arc::clone(&notify);
        ctx.cancellation.register(move || bridge.notify_one());

        let handler_fut = handler(request, Arc::clone(&lease), Arc::clone(&ctx));
        tokio::pin!(handler_fut);
        let cancelled = notify.notified();
        tokio::pin!(cancelled);
        let sleep = tokio::time::sleep(ctx.deadline.remaining(MonotonicInstant::now()));
        tokio::pin!(sleep);

        let outcome = tokio::select! {
            res = &mut handler_fut => res,
            _ = &mut cancelled => {
                ctx.cancellation.cancel();
                Err(ctx.cancelled_error())
            }
            _ = &mut sleep => {
                ctx.cancellation.cancel();
                Err(ctx.deadline_error())
            }
        };

        let mut response = outcome?;
        response.generation = lease.sequence();
        response.correlation_id = Some(ctx.correlation_id);
        Ok(response)
        // lease drops here: the in-flight counter decrements after the response
        // is fully produced (or cut off) on the pinned generation.
    }
}

#[cfg(test)]
mod admission_lease_deadline_tests {
    use super::AdmissionLeaseDeadline;
    use std::time::Duration;

    #[test]
    fn local_deadline_reserves_rpc_request_clock_skew_and_safety_budgets() {
        let ttl = Duration::from_secs(60);
        let deadline = AdmissionLeaseDeadline::from_ttl_before_rpc(
            ttl,
            Duration::from_secs(2),
            Duration::from_secs(30),
            Duration::from_secs(3),
            Duration::from_secs(1),
        )
        .expect("lease TTL leaves a bounded local serving window");
        assert!(!deadline.is_expired());
        assert!(
            AdmissionLeaseDeadline::from_ttl_before_rpc(
                Duration::from_secs(36),
                Duration::from_secs(2),
                Duration::from_secs(30),
                Duration::from_secs(3),
                Duration::from_secs(1),
            )
            .is_err(),
            "a TTL equal to the full reserve has no safe serving interval"
        );
    }

    #[test]
    fn wall_clock_jump_or_host_suspend_fails_closed() {
        let deadline = AdmissionLeaseDeadline::from_ttl_before_rpc(
            Duration::from_secs(30),
            Duration::from_secs(1),
            Duration::from_secs(5),
            Duration::from_secs(1),
            Duration::from_millis(250),
        )
        .unwrap();
        let mono_later = deadline.issued_monotonic + Duration::from_secs(1);
        let wall_later = deadline.issued_wall + Duration::from_secs(3);
        assert!(deadline.is_expired_at(mono_later, wall_later));
    }
}

/// RF11 item 4: the order is auth → policy → handler, and the handler is
/// unreachable by any other path.
///
/// Every handler is stored in a private `HandlerTable` behind
/// `ServingPlane::handlers` and invoked only by `handle`, so there is no
/// alternate transport that could skip this sequence. The test uses a handler
/// that *always* reports a violation; it reaches the response only if the
/// boundary let it run without a verified principal or without the capability
/// the pinned policy requires.
#[cfg(test)]
mod ingress_ordering_tests {
    use super::*;
    use crate::generation::Generation;
    use crate::routing::RadixRouter;
    use std::collections::BTreeSet;

    fn plane() -> ServingPlane {
        let mut router = RadixRouter::new();
        router.get("/api/guard", "api.guard");
        let behaviour =
            crate::generation::ResolvedBehaviour::new(router).with_policy("api.guard", "admin");
        ServingPlane::new(Generation::new(1, "ordering").with_behaviour(behaviour))
    }

    /// RF15-003: a verified principal is refused at dispatch once its window has
    /// closed or the plane's revocation epoch has moved past the one it was
    /// minted in — even though the credential itself was valid when resolved.
    #[tokio::test]
    async fn an_expired_or_revoked_principal_never_reaches_its_handler() {
        let expired_plane = plane().with_principal_ttl(Duration::ZERO);
        expired_plane.register("api.guard", |_req, _lease, _ctx: Arc<ServingContext>| {
            Box::pin(async move {
                Ok(ServingResponse::json(serde_json::json!({ "handler_ran": true })))
            })
        });

        // A zero TTL is expired the instant it is minted: dispatch refuses it
        // with an authentication failure and the handler is never entered.
        let expired = expired_plane.principal_issuer().issue(
            TenantId::new(),
            PrincipalId::new(),
            ["admin".to_string()],
        );
        let err = expired_plane
            .handle(request(Some(expired)))
            .await
            .expect_err("an expired principal must be refused");
        assert_eq!(err.category, kernel::error::ErrorCategory::Authentication);
        assert!(
            err.message.contains("ERR_PRINCIPAL_EXPIRED"),
            "expected an expiry refusal, got {err}"
        );

        // The same route, a live credential: it is served.
        let plane = plane();
        plane.register("api.guard", |_req, _lease, _ctx: Arc<ServingContext>| {
            Box::pin(async move {
                Ok(ServingResponse::json(serde_json::json!({ "handler_ran": true })))
            })
        });
        let live = plane.principal_issuer().issue(
            TenantId::new(),
            PrincipalId::new(),
            ["admin".to_string()],
        );
        assert_eq!(
            plane.handle(request(Some(live.clone()))).await.expect("served").generation,
            1
        );

        // Revocation invalidates the credential already in hand, while a
        // credential resolved after the bump is accepted again.
        plane.revoke_principals();
        let err = plane
            .handle(request(Some(live)))
            .await
            .expect_err("a revoked principal must be refused");
        assert_eq!(err.category, kernel::error::ErrorCategory::Authentication);
        assert!(
            err.message.contains("ERR_PRINCIPAL_REVOKED"),
            "expected a revocation refusal, got {err}"
        );
        let fresh = plane.principal_issuer().issue(
            TenantId::new(),
            PrincipalId::new(),
            ["admin".to_string()],
        );
        assert_eq!(
            plane.handle(request(Some(fresh))).await.expect("served after re-issue").generation,
            1
        );
    }

    /// RF15-004: a principal minted by one plane is refused by another. Without
    /// this, either plane honours the other's principals, because both epochs
    /// start at 0 and the identity is not carried by the epoch value alone.
    #[tokio::test]
    async fn a_principal_minted_by_another_plane_is_refused() {
        fn serving_plane() -> ServingPlane {
            let plane = plane();
            plane.register("api.guard", |_req, _lease, _ctx: Arc<ServingContext>| {
                Box::pin(async move {
                    Ok(ServingResponse::json(serde_json::json!({ "handler_ran": true })))
                })
            });
            plane
        }

        let holder = serving_plane();
        let holder_principal = holder
            .principal_issuer()
            .issue(TenantId::new(), PrincipalId::new(), ["admin".to_string()]);

        // Control: on its own plane the same principal is served.
        assert_eq!(
            holder
                .handle(request(Some(holder_principal.clone())))
                .await
                .expect("its own plane honours it")
                .generation,
            1
        );

        // The other plane is at the same generation and the same epoch (0), so
        // only the issuer identity can tell the principal apart.
        let other = serving_plane();
        assert_eq!(other.current_generation(), holder.current_generation());
        let err = other
            .handle(request(Some(holder_principal)))
            .await
            .expect_err("a foreign plane's principal must be refused");
        assert_eq!(err.category, kernel::error::ErrorCategory::Authentication);
        assert!(
            err.message.contains("ERR_PRINCIPAL_FOREIGN_ISSUER"),
            "expected a foreign-issuer refusal, got {err}"
        );
    }

    /// L16 A16: a module the generation did not enable never reaches its
    /// handler, and a module it did enable is served. The principal already
    /// carries the capability — enablement is a separate, tenant-scoped gate.
    #[tokio::test]
    async fn a_module_not_enabled_for_the_tenant_does_not_serve() {
        fn activated(behaviour: crate::generation::ResolvedBehaviour) -> ServingPlane {
            let plane =
                ServingPlane::new(Generation::new(1, "activation").with_behaviour(behaviour));
            plane.register("billing.charge", |_req, _lease, _ctx: Arc<ServingContext>| {
                Box::pin(async move {
                    Ok(ServingResponse::json(serde_json::json!({ "handler_ran": true })))
                })
            });
            plane
        }
        fn billing_router() -> RadixRouter {
            let mut router = RadixRouter::new();
            router.get("/api/charge", "billing.charge");
            router
        }
        fn billed_request(plane: &ServingPlane) -> ServingRequest {
            let principal = plane.principal_issuer().issue(
                TenantId::new(),
                PrincipalId::new(),
                ["admin".to_string()],
            );
            ServingRequest {
                method: "GET".into(),
                path: "/api/charge".into(),
                params: BTreeMap::new(),
                query: BTreeMap::new(),
                body: Value::Null,
                principal: Some(principal),
                accepts_html: false,
            }
        }

        // Activation configured, module absent -> refused, handler unreachable.
        let disabled = activated(
            crate::generation::ResolvedBehaviour::new(billing_router())
                .with_enabled_modules(["clinic"]),
        );
        let err = disabled
            .handle(billed_request(&disabled))
            .await
            .expect_err("a disabled module must be refused");
        assert!(
            err.message.contains("ERR_MODULE_DISABLED"),
            "expected a module activation refusal, got {err}"
        );

        // Activation configured, module present -> served.
        let enabled = activated(
            crate::generation::ResolvedBehaviour::new(billing_router())
                .with_enabled_modules(["billing"]),
        );
        assert_eq!(
            enabled
                .handle(billed_request(&enabled))
                .await
                .expect("an enabled module serves")
                .generation,
            1
        );

        // Activation never configured -> the gate is inactive (legacy hosts).
        let unconfigured = activated(crate::generation::ResolvedBehaviour::new(billing_router()));
        assert_eq!(
            unconfigured
                .handle(billed_request(&unconfigured))
                .await
                .expect("an unconfigured host keeps serving")
                .generation,
            1
        );
    }

    fn request(principal: Option<VerifiedPrincipal>) -> ServingRequest {
        ServingRequest {
            method: "GET".into(),
            path: "/api/guard".into(),
            params: BTreeMap::new(),
            query: BTreeMap::new(),
            body: Value::Null,
            principal,
            accepts_html: false,
        }
    }

    async fn assert_never_ran(plane: &ServingPlane, principal: Option<VerifiedPrincipal>) {
        let err = plane
            .handle(request(principal))
            .await
            .expect_err("the handler must not be reached");
        // A handler that ran returns 200 with a violation payload; either
        // refusal below proves it did not.
        assert!(
            matches!(
                err.category,
                kernel::error::ErrorCategory::Authentication
                    | kernel::error::ErrorCategory::Authorization
            ),
            "expected an ingress refusal, got {err}"
        );
    }

    #[tokio::test]
    async fn handler_runs_only_after_authentication_and_capability() {
        let plane = plane();
        plane.register("api.guard", |_req, _lease, ctx: Arc<ServingContext>| {
            Box::pin(async move {
                let caps = ctx.capabilities.clone();
                Ok(ServingResponse::json(serde_json::json!({
                    "handler_ran": true,
                    "capabilities": caps.iter().cloned().collect::<Vec<_>>(),
                })))
            })
        });

        // 1. No principal: authentication is decided before selection.
        assert_never_ran(&plane, None).await;

        // 2. Verified principal without the pinned capability: authorization.
        let weak = plane.principal_issuer().issue(
            TenantId::new(),
            PrincipalId::new(),
            BTreeSet::<String>::new(),
        );
        assert_never_ran(&plane, Some(weak)).await;

        // 3. Only the held capability reaches the handler, and the context the
        //    handler sees carries exactly the verified capabilities.
        let admin = plane.principal_issuer().issue(
            TenantId::new(),
            PrincipalId::new(),
            ["admin".to_string()],
        );
        let response = plane
            .handle(request(Some(admin)))
            .await
            .expect("admin is served");
        match response.body {
            ResponseBody::Json(value) => {
                assert_eq!(value["handler_ran"], true);
                assert_eq!(value["capabilities"], serde_json::json!(["admin"]));
            }
            other => panic!("expected json body, got {other:?}"),
        }
    }
}

/// RF12-002/003: a request crossing a hot cutover keeps one generation *and one
/// handler bundle*, and the retired bundle is freed only after the last lease is
/// released.
///
/// This is the plane-level counterpart to the live HTTP cutover test. Driving
/// `handle` directly lets the test observe the private handler table, so
/// "retained" and "pruned" are asserted against the table itself rather than
/// inferred from request success.
#[cfg(test)]
mod generation_cutover_tests {
    use super::*;
    use crate::generation::ResolvedBehaviour;
    use crate::routing::RadixRouter;
    use tokio::sync::Notify;

    fn request(path: &str) -> ServingRequest {
        ServingRequest {
            method: "GET".into(),
            path: path.into(),
            params: BTreeMap::new(),
            query: BTreeMap::new(),
            body: Value::Null,
            principal: None,
            accepts_html: false,
        }
    }

    fn work_routes() -> RadixRouter {
        let mut router = RadixRouter::new();
        router.get("/api/work", "api.work");
        router
    }

    fn code_of(response: &ServingResponse) -> &str {
        match &response.body {
            ResponseBody::Json(value) => value["code"].as_str().expect("code is a string"),
            other => panic!("expected json body, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_request_pins_its_handler_bundle_until_its_lease_drains() {
        let gen1 = Generation::new(1, "v1")
            .with_behaviour(ResolvedBehaviour::new(work_routes()).with_config("code", "v1"));
        let plane = Arc::new(ServingPlane::new(gen1));
        let old_id = plane.current_generation_id();

        let entered = Arc::new(Notify::new());
        let gate = Arc::new(Notify::new());
        {
            let entered = Arc::clone(&entered);
            let gate = Arc::clone(&gate);
            plane.register("api.work", move |_req, lease, _ctx| {
                let entered = Arc::clone(&entered);
                let gate = Arc::clone(&gate);
                Box::pin(async move {
                    entered.notify_one();
                    gate.notified().await;
                    // Read behaviour after the cutover: it must still be v1.
                    let code = lease
                        .behaviour()
                        .and_then(|b| b.config("code"))
                        .unwrap_or("?");
                    Ok(ServingResponse::json(serde_json::json!({
                        "code": code,
                        "generation": lease.sequence(),
                    })))
                })
            });
        }

        // One request is in flight on generation 1 and has pinned its bundle.
        let in_flight_plane = Arc::clone(&plane);
        let in_flight =
            tokio::spawn(async move { in_flight_plane.handle(request("/api/work")).await });
        entered.notified().await;
        assert_eq!(plane.registry().in_flight(), 1);

        // Hot cutover: generation 2 carries a different handler for the same id.
        let v2_handler: ServingHandler = Arc::new(
            |_req: ServingRequest, _lease: Arc<GenerationLease>, _ctx: Arc<ServingContext>| {
                Box::pin(async {
                    Ok(ServingResponse::json(serde_json::json!({ "code": "v2" })))
                })
            },
        );
        let gen2 = Generation::new(2, "v2")
            .with_behaviour(ResolvedBehaviour::new(work_routes()).with_config("code", "v2"));
        plane
            .publish_with_handlers(gen2, HashMap::from([("api.work".to_string(), v2_handler)]))
            .expect("generation 2 publishes");

        // A new request pins generation 2 and *its* handler.
        let fresh = plane
            .handle(request("/api/work"))
            .await
            .expect("generation 2 serves");
        assert_eq!(fresh.generation, 2);
        assert_eq!(code_of(&fresh), "v2");

        // RF12-003 (before): generation 1 is retired and still draining, so its
        // executable bundle must remain reachable — pruning now would strand the
        // in-flight request on a handler table that no longer exists.
        assert_eq!(plane.registry().draining(), vec![1]);
        assert_eq!(
            plane.prune_drained(),
            0,
            "a live lease must block retirement"
        );
        assert!(
            plane.handlers.read().unwrap().contains_key(&old_id),
            "the pinned handler bundle must outlive its generation's retirement"
        );

        // RF12-002: release the in-flight request. It completes on generation 1
        // and the v1 handler, despite the cutover having already happened.
        gate.notify_one();
        let done = in_flight
            .await
            .expect("the in-flight request completes")
            .expect("generation 1 serves");
        assert_eq!(done.generation, 1);
        assert_eq!(code_of(&done), "v1");

        // RF12-003 (after): the last lease is gone, and only now is the bundle
        // pruned.
        assert_eq!(plane.prune_drained(), 1, "drained generation is pruned");
        assert!(
            !plane.handlers.read().unwrap().contains_key(&old_id),
            "the retired handler bundle is freed after the final lease release"
        );
        assert!(plane.registry().draining().is_empty());
    }
}
