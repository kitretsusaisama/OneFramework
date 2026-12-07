//! # kelson-policy
//! The authorization decision boundary (TCB boundary, 11-SPEC §3).
//!
//! ALLOW = IdentityValid ∧ MembershipActive ∧ CapabilityGranted ∧ ScopeContainsResource
//!       ∧ OwnershipCompatible ∧ PolicyAllows ∧ ModuleEnabled ∧ ResourceStateAllows
//!       ∧ RevisionCurrent
//!
//! Snapshots pin revisions (D-52): a snapshot pinned to an older revision is stale
//! and forces the safe path (re-hydration), never a silent TTL expiry.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, RwLock};

use keel_context::ExecutionContext;
// The decision type `PolicyEngine::decide` returns and the port it implements
// are named here, not by exporting `keel-contracts`: the contract crate is not
// app-facing surface, and an application that reaches the engine has to be able
// to name what the engine answers with (ADR 0032 §3).
pub use keel_contracts::{AuthorizationPort, AuthzDecision, AuthzRequest};
use keel_foundation::{
    codes, AppError, AuthorizationRevision, FeatureRevision, ModuleRevision, PrincipalId,
    SecurityPlane, TenantId,
};
use keel_identity::{
    authorization::{AuthorizationGrantStore, AuthorizationRevisionReader},
    store::MembershipStore,
};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Condition on a capability grant (ABAC part). Foundation supports eq/in/lte/gte
/// over safe metadata fields.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Condition {
    pub field: String,
    pub op: CondOp,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CondOp {
    Eq,
    In,
    Lte,
    Gte,
}

/// Hydrated, revision-pinned authority view for (principal, tenant).
/// Installed by the hydration pipeline (postgres adapter in prod); decisions are
/// pure lookups against it (fast path).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessSnapshot {
    pub principal_id: PrincipalId,
    pub tenant_id: TenantId,
    /// Active membership exists (MembershipActive conjunct).
    pub membership_active: bool,
    /// Granted capability names (`resource.operation`).
    pub capabilities: BTreeSet<String>,
    /// OR-of-AND ABAC predicate sets per capability. Empty branch = unconditional grant.
    #[serde(default)]
    pub capability_condition_sets: BTreeMap<String, Vec<Vec<Condition>>>,
    /// Earliest source-grant/role-assignment expiry. A snapshot expires at this instant.
    #[serde(default, with = "time::serde::iso8601::option")]
    pub valid_until: Option<OffsetDateTime>,
    /// Granted scope paths (descendant inclusion via prefix rule).
    pub scope_paths: BTreeSet<String>,
    pub authorization_revision: AuthorizationRevision,
    pub feature_revision: FeatureRevision,
    pub module_revision: ModuleRevision,
    #[serde(with = "time::serde::iso8601")]
    pub computed_at: OffsetDateTime,
}

impl AccessSnapshot {
    pub fn has_capability(&self, capability: &str) -> bool {
        self.capabilities.contains(capability)
    }

    pub fn scope_contains(&self, resource_owner_path: &str) -> bool {
        self.scope_paths
            .iter()
            .any(|p| resource_owner_path == p || resource_owner_path.starts_with(&format!("{p}|")))
    }
}

/// Everything a single decision needs.
#[derive(Debug, Clone)]
pub struct DecisionInput<'a> {
    pub principal: PrincipalId,
    pub tenant: TenantId,
    pub capability: &'a str,
    /// Owner scope path of the target resource (if the operation targets one).
    pub resource_owner_path: Option<&'a str>,
    /// Resource lifecycle state (e.g. `locked`, `posted`) — state conjunct.
    pub resource_state: Option<&'a str>,
    /// Module enablement at decision time (ModuleEnabled conjunct).
    ///
    /// Always `true` from `PolicyAuthz`: the security layer decides enablement
    /// itself from [`DecisionInput::module`] and the snapshot, because only the
    /// security layer holds the tenant's grants. `PlatformPolicyAuthz` (no
    /// tenant grants) still honours it.
    pub module_enabled: bool,
    /// The operation's owning module, resolved against the snapshot as
    /// `module.<module>` — the tenant-scoped activation gate. `None` = not gated.
    pub module: Option<&'a str>,
    /// ABAC fields from the payload/safe metadata (never PHI).
    pub attributes: Option<&'a serde_json::Value>,
    /// Per-capability conditions attached to the grant.
    pub conditions: &'a [Condition],
    /// The **credential's** narrowing (Sanctum's `abilities`): the
    /// capabilities this credential may exercise.
    ///
    /// `None` = the credential carries no narrowing (a session acts as the
    /// whole principal ✓). `Some(list)` = the decision is confined to the
    /// list ✓ — a capability the credential does not carry is denied ✓ even
    /// when the principal holds it ✓ ✓.
    pub credential_abilities: Option<&'a [String]>,
}

pub const MAX_SNAPSHOT_AGE_SECS: i64 = 300;
pub const MAX_FUTURE_SNAPSHOT_SKEW_SECS: i64 = 30;

pub struct PolicyEngine {
    revision: RwLock<AuthorizationRevision>,
    feature_revision: RwLock<FeatureRevision>,
    module_revision: RwLock<ModuleRevision>,
    snapshots: RwLock<std::collections::HashMap<(PrincipalId, TenantId), AccessSnapshot>>,
    revision_reader: RwLock<Option<Arc<dyn AuthorizationRevisionReader>>>,
}

impl Default for PolicyEngine {
    fn default() -> Self {
        Self {
            revision: RwLock::new(AuthorizationRevision(0)),
            feature_revision: RwLock::new(FeatureRevision(1)),
            module_revision: RwLock::new(ModuleRevision(1)),
            snapshots: RwLock::new(std::collections::HashMap::new()),
            revision_reader: RwLock::new(None),
        }
    }
}

impl PolicyEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pin the current feature/module authority revisions. A snapshot built
    /// against either older revision is denied until it is rehydrated.
    pub fn set_runtime_revisions(&self, feature: FeatureRevision, module: ModuleRevision) {
        *self.feature_revision.write().unwrap() = feature;
        *self.module_revision.write().unwrap() = module;
    }

    pub fn current_feature_revision(&self) -> FeatureRevision {
        *self.feature_revision.read().unwrap()
    }

    pub fn current_module_revision(&self) -> ModuleRevision {
        *self.module_revision.read().unwrap()
    }

    pub fn set_revision_reader(&self, reader: Arc<dyn AuthorizationRevisionReader>) {
        *self.revision_reader.write().unwrap() = Some(reader);
    }

    /// Read the authoritative database revision on the request authorization path.
    /// Storage failure or revision regression denies authorization instead of
    /// allowing a stale process-local snapshot. This favors correctness over a
    /// zero-query local cache; a qualified pub/sub invalidation path may replace it.
    pub fn refresh_authorization_revision(&self) -> Result<(), AppError> {
        let reader = self.revision_reader.read().unwrap().clone();
        let Some(reader) = reader else { return Ok(()) };
        let remote = reader.current_revision()?;
        self.observe_authorization_revision(AuthorizationRevision(remote))
    }

    pub fn observe_authorization_revision(
        &self,
        remote: AuthorizationRevision,
    ) -> Result<(), AppError> {
        let mut current = self.revision.write().unwrap();
        if remote.0 < current.0 {
            return Err(AppError::persistence("authoritative authorization revision regressed; cache must be restarted/reconciled"));
        }
        if remote.0 > current.0 {
            *current = remote;
        }
        Ok(())
    }

    pub fn snapshot_is_current(&self, snapshot: &AccessSnapshot, now: OffsetDateTime) -> bool {
        if snapshot.authorization_revision.is_stale(self.revision()) {
            return false;
        }
        if snapshot.feature_revision != *self.feature_revision.read().unwrap()
            || snapshot.module_revision != *self.module_revision.read().unwrap()
        {
            return false;
        }
        if snapshot.computed_at > now + time::Duration::seconds(MAX_FUTURE_SNAPSHOT_SKEW_SECS) {
            return false;
        }
        if now - snapshot.computed_at > time::Duration::seconds(MAX_SNAPSHOT_AGE_SECS) {
            return false;
        }
        if snapshot.valid_until.is_some_and(|deadline| now >= deadline) {
            return false;
        }
        true
    }

    pub fn revision(&self) -> AuthorizationRevision {
        *self.revision.read().unwrap()
    }

    /// Any authorization-affecting mutation must bump this.
    pub fn bump_revision(&self) -> AuthorizationRevision {
        let mut r = self.revision.write().unwrap();
        *r = r.next();
        *r
    }

    pub fn install_snapshot(&self, snapshot: AccessSnapshot) {
        self.snapshots
            .write()
            .unwrap()
            .insert((snapshot.principal_id, snapshot.tenant_id), snapshot);
    }

    pub fn snapshot(&self, principal: PrincipalId, tenant: TenantId) -> Option<AccessSnapshot> {
        self.snapshots
            .read()
            .unwrap()
            .get(&(principal, tenant))
            .cloned()
    }

    /// The ALLOW conjunction. Pure and fast: lookups against the frozen snapshot.
    pub fn decide(&self, input: &DecisionInput<'_>) -> AuthzDecision {
        let snap = match self.snapshot(input.principal, input.tenant) {
            Some(s) => s,
            None => {
                return AuthzDecision::deny(
                    "policy.no-snapshot",
                    "no access snapshot (membership not hydrated)",
                )
            }
        };

        // Every authorization-affecting revision and snapshot lifetime is
        // checked on every decision. Stale or future-dated caches deny.
        if !self.snapshot_is_current(&snap, OffsetDateTime::now_utc()) {
            return AuthzDecision::deny(
                "policy.stale-snapshot",
                "authorization snapshot is stale, future-dated, or pinned to an old runtime revision",
            );
        }

        if !snap.membership_active {
            return AuthzDecision::deny("policy.membership", "membership inactive");
        }

        if !snap.has_capability(input.capability) {
            return AuthzDecision::deny(
                "policy.capability",
                format!("capability {} not granted", input.capability),
            );
        }

        if let Some(grant_paths) = snap.capability_condition_sets.get(input.capability) {
            if !grant_paths.is_empty() {
                let grant_path_satisfied = grant_paths.iter().any(|branch| {
                    branch
                        .iter()
                        .all(|condition| condition_holds(condition, input.attributes))
                });
                if !grant_path_satisfied {
                    return AuthzDecision::deny(
                        "policy.grant-condition",
                        format!("no active grant condition path allows {}", input.capability),
                    );
                }
            }
        }

        // **F-27 (the deep audit's F-7)**: the credential's narrowing. A
        // personal access token may carry only a subset of the principal's
        // capabilities (Sanctum's `abilities`), and that subset is a
        // CEILING: a capability the credential does not carry is refused even
        // when the principal holds it. Without this the narrowing is
        // decorative - the token travels with the row and nobody reads it.
        if let Some(abilities) = input.credential_abilities {
            if !abilities.iter().any(|a| a == input.capability) {
                return AuthzDecision::deny(
                    "policy.credential-ability",
                    format!(
                        "capability {} is outside the credential's abilities",
                        input.capability
                    ),
                );
            }
        }

        if let Some(owner_path) = input.resource_owner_path {
            if !snap.scope_contains(owner_path) {
                return AuthzDecision::deny(
                    "policy.scope",
                    format!("resource owner {owner_path} outside effective scope"),
                );
            }
        }

        // Per-tenant module activation: the capability that enables a module is
        // `module.<name>`, resolved from the SAME snapshot as the operation
        // capability. A named module overrides the caller flag (the engine has
        // no tenant grants and cannot decide); an unnamed operation falls back
        // to the flag, which is what platform adapters still set.
        match input.module {
            Some(module) => {
                if !snap.has_capability(&format!("module.{module}")) {
                    return AuthzDecision::deny(
                        "policy.module",
                        format!("module {module} is not enabled for this tenant"),
                    );
                }
            }
            None => {
                if !input.module_enabled {
                    return AuthzDecision::deny("policy.module", "module disabled for tenant");
                }
            }
        }

        if let Some(state) = input.resource_state {
            if !state_allows(state) {
                return AuthzDecision::deny(
                    "policy.state",
                    format!("resource state {state} refuses the operation"),
                );
            }
        }

        for cond in input.conditions {
            if !condition_holds(cond, input.attributes) {
                return AuthzDecision::deny(
                    "policy.condition",
                    format!("condition on {} ({:?}) not satisfied", cond.field, cond.op),
                );
            }
        }

        AuthzDecision::allow("policy.allow")
    }
}

fn state_allows(state: &str) -> bool {
    !matches!(state, "locked" | "archived" | "cancelled")
}

fn condition_holds(cond: &Condition, attributes: Option<&serde_json::Value>) -> bool {
    let Some(attrs) = attributes else {
        return false;
    };
    let Some(actual) = attrs.get(&cond.field) else {
        return false;
    };
    match cond.op {
        CondOp::Eq => actual == &cond.value,
        CondOp::In => cond
            .value
            .as_array()
            .is_some_and(|arr| arr.contains(actual)),
        CondOp::Lte => as_f64(actual)
            .zip(as_f64(&cond.value))
            .is_some_and(|(a, b)| a <= b),
        CondOp::Gte => as_f64(actual)
            .zip(as_f64(&cond.value))
            .is_some_and(|(a, b)| a >= b),
    }
}

fn as_f64(v: &serde_json::Value) -> Option<f64> {
    v.as_f64()
}

/// Adapter that plugs `PolicyEngine` into the execution engine.
/// Reads the capability from the plan; a plan without a capability requirement
/// passes when a snapshot exists (authenticated-only operations).
pub struct PolicyAuthz {
    pub engine: std::sync::Arc<PolicyEngine>,
}

impl AuthorizationPort for PolicyAuthz {
    fn authorize(&self, ctx: &ExecutionContext, request: &AuthzRequest<'_>) -> AuthzDecision {
        if let Err(error) = self.engine.refresh_authorization_revision() {
            return AuthzDecision::deny("policy.revision-unavailable", error.to_string());
        }
        let Some(tenant) = ctx.tenant.as_ref() else {
            return AuthzDecision::deny(
                "policy.plane",
                "tenant-plane decision requires a tenant context",
            );
        };
        let Some(capability) = request.capability else {
            return match self.engine.snapshot(ctx.principal.id, tenant.id) {
                Some(snapshot)
                    if snapshot.membership_active
                        && self
                            .engine
                            .snapshot_is_current(&snapshot, OffsetDateTime::now_utc()) =>
                {
                    AuthzDecision::allow("policy.authenticated-only")
                }
                _ => AuthzDecision::deny(
                    "policy.no-current-snapshot",
                    "no current active-membership snapshot",
                ),
            };
        };
        let input = DecisionInput {
            principal: ctx.principal.id,
            tenant: tenant.id,
            capability,
            resource_owner_path: request.resource_owner_path,
            resource_state: request.resource_state,
            module_enabled: true,
            module: request.module,
            attributes: request.attributes,
            conditions: &[],
            // The credential's narrowing rides the execution context (F-7) —
            // a personal access token may exercise only what it was granted.
            credential_abilities: ctx.credential_abilities.as_deref(),
        };
        self.engine.decide(&input)
    }
}

/// Authorization adapter for platform-plane administration.
///
/// Platform contexts intentionally carry no customer `TenantContext`. Platform
/// operator authority is therefore hydrated against the reserved system tenant
/// anchor (`TenantId::system()`), while the target customer tenant remains an
/// explicit ABAC attribute supplied by the administrative façade. This adapter
/// is deliberately separate from `PolicyAuthz`: a platform context must never be
/// converted into an ordinary tenant context merely to satisfy authorization.
pub struct PlatformPolicyAuthz {
    pub engine: Arc<PolicyEngine>,
}

impl AuthorizationPort for PlatformPolicyAuthz {
    fn authorize(&self, ctx: &ExecutionContext, request: &AuthzRequest<'_>) -> AuthzDecision {
        if ctx.plane != SecurityPlane::Platform || ctx.tenant.is_some() {
            return AuthzDecision::deny(
                "policy.platform-plane",
                "platform authorization requires a platform context without tenant authority",
            );
        }
        if ctx.principal.id.is_anonymous() || ctx.principal.id == PrincipalId::system() {
            return AuthzDecision::deny(
                "policy.platform-principal",
                "platform authorization requires an authenticated non-system principal",
            );
        }
        if let Err(error) = self.engine.refresh_authorization_revision() {
            return AuthzDecision::deny("policy.revision-unavailable", error.to_string());
        }

        let authority_tenant = TenantId::system();
        let Some(capability) = request.capability else {
            return match self.engine.snapshot(ctx.principal.id, authority_tenant) {
                Some(snapshot)
                    if snapshot.membership_active
                        && self
                            .engine
                            .snapshot_is_current(&snapshot, OffsetDateTime::now_utc()) =>
                {
                    AuthzDecision::allow("policy.platform-authenticated-only")
                }
                _ => AuthzDecision::deny(
                    "policy.platform-no-current-snapshot",
                    "no current active platform-operator membership snapshot",
                ),
            };
        };

        self.engine.decide(&DecisionInput {
            principal: ctx.principal.id,
            tenant: authority_tenant,
            capability,
            resource_owner_path: request.resource_owner_path,
            resource_state: request.resource_state,
            module_enabled: request.module_enabled.unwrap_or(true),
            module: None,
            attributes: request.attributes,
            conditions: &[],
            credential_abilities: ctx.credential_abilities.as_deref(),
        })
    }
}

/// Durable production hydration path. It binds grants to the exact active
/// membership edge, combines direct and role-derived grants, and pins the
/// snapshot to the database authorization revision and earliest grant expiry.
pub struct AuthorizationSnapshotHydrator {
    memberships: Arc<dyn MembershipStore>,
    grants: Arc<dyn AuthorizationGrantStore>,
    engine: Arc<PolicyEngine>,
}

impl AuthorizationSnapshotHydrator {
    pub fn new(
        memberships: Arc<dyn MembershipStore>,
        grants: Arc<dyn AuthorizationGrantStore>,
        engine: Arc<PolicyEngine>,
    ) -> Self {
        engine.set_revision_reader(grants.clone());
        Self {
            memberships,
            grants,
            engine,
        }
    }

    pub fn hydrate(
        &self,
        principal: PrincipalId,
        tenant: TenantId,
    ) -> Result<AccessSnapshot, AppError> {
        let membership = self
            .memberships
            .active_for(principal, tenant)?
            .ok_or_else(|| {
                AppError::denied("authorization hydration requires active tenant membership")
            })?;
        let effective = self.grants.hydrate(tenant, membership.id)?;
        let now = OffsetDateTime::now_utc();
        let mut condition_sets = BTreeMap::new();
        for (capability, branches) in effective.capabilities {
            let parsed: Result<Vec<Vec<Condition>>, _> = branches
                .into_iter()
                .map(|branch| {
                    branch
                        .into_iter()
                        .map(serde_json::from_value::<Condition>)
                        .collect()
                })
                .collect();
            condition_sets.insert(
                capability,
                parsed.map_err(|error| {
                    AppError::persistence(format!(
                        "stored authorization condition is malformed: {error}"
                    ))
                })?,
            );
        }
        let snapshot = AccessSnapshot {
            principal_id: principal,
            tenant_id: tenant,
            membership_active: true,
            capabilities: condition_sets.keys().cloned().collect(),
            capability_condition_sets: condition_sets,
            valid_until: effective.next_expiry,
            scope_paths: effective.scope_paths,
            authorization_revision: AuthorizationRevision(effective.authorization_revision),
            feature_revision: self.engine.current_feature_revision(),
            module_revision: self.engine.current_module_revision(),
            computed_at: now,
        };
        self.engine
            .observe_authorization_revision(snapshot.authorization_revision)?;
        self.engine.install_snapshot(snapshot.clone());
        Ok(snapshot)
    }
}

/// Helper for tests/dev hydration.
///
/// The live enforcement of stale-revision is the deny decision returned by
/// `PolicyEngine::decide` (code "policy.stale-revision"), which the execution
/// engine surfaces as `AppError::denied` with the deny reason. The
/// `AUTH_STALE_REVISION` error code (see `keel_foundation::codes`) is an
/// internal constant that is NOT surfaced as an AppError in production flows —
/// the deny decision carries the same information in policy-level format.
/// This helper exists solely for test hydration and should not be used in
/// production code paths.
pub fn stale_snapshot_error() -> AppError {
    AppError::new(
        codes::STALE_REVISION,
        keel_foundation::ErrorCategory::Authorization,
        keel_foundation::Severity::Medium,
        keel_foundation::Retryability::Retryable,
        "authorization snapshot stale; re-resolve on the safe path",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn engine_with(
        principal: PrincipalId,
        tenant: TenantId,
        rev: u64,
        caps: &[&str],
        paths: &[&str],
    ) -> PolicyEngine {
        let engine = PolicyEngine::new();
        let snapshot = AccessSnapshot {
            principal_id: principal,
            tenant_id: tenant,
            membership_active: true,
            capabilities: caps.iter().map(|c| c.to_string()).collect(),
            capability_condition_sets: BTreeMap::new(),
            valid_until: None,
            scope_paths: paths.iter().map(|p| p.to_string()).collect(),
            authorization_revision: AuthorizationRevision(rev),
            feature_revision: FeatureRevision(1),
            module_revision: ModuleRevision(1),
            computed_at: OffsetDateTime::now_utc(),
        };
        engine.install_snapshot(snapshot);
        engine
    }

    fn ids() -> (PrincipalId, TenantId) {
        (PrincipalId::new(), TenantId::new())
    }

    fn input<'a>(
        principal: PrincipalId,
        tenant: TenantId,
        capability: &'a str,
        owner: Option<&'a str>,
    ) -> DecisionInput<'a> {
        DecisionInput {
            principal,
            tenant,
            capability,
            resource_owner_path: owner,
            resource_state: None,
            module_enabled: true,
            module: None,
            attributes: None,
            conditions: &[],
            credential_abilities: None,
        }
    }

    #[test]
    fn allow_conjunction_and_scope_denial() {
        let (principal, tenant) = ids();
        let engine = engine_with(
            principal,
            tenant,
            0,
            &["invoice.post"],
            &["LE1", "LE1|LOC5"],
        );
        assert!(
            engine
                .decide(&input(principal, tenant, "invoice.post", Some("LE1|LOC5")))
                .allowed
        );

        // Same principal, narrower scope: owner outside effective scope.
        let engine = engine_with(principal, tenant, 0, &["invoice.post"], &["BU4"]);
        let denied = engine.decide(&input(principal, tenant, "invoice.post", Some("LE1|LOC5")));
        assert!(!denied.allowed);
        assert_eq!(denied.via, "policy.scope");
    }

    /// **F-7 (the deep audit)**: the credential's narrowing is a CEILING.
    /// A personal access token may carry only a subset of the principal's
    /// capabilities (Sanctum's `abilities`), and a capability outside that
    /// subset is refused even though the principal holds it — so a leaked,
    /// narrowly-scoped token is not as powerful as the account.
    #[test]
    fn the_credential_abilities_narrow_the_decision() {
        let (principal, tenant) = ids();
        // The principal holds BOTH capabilities.
        let engine = engine_with(
            principal,
            tenant,
            0,
            &["invoice.post", "invoice.read"],
            &["LE1"],
        );
        // Without a narrowing, both are allowed ✓.
        assert!(
            engine
                .decide(&input(principal, tenant, "invoice.post", None))
                .allowed
        );

        // The credential carries only `invoice.read` ✓.
        let abilities = vec!["invoice.read".to_string()];
        let mut narrowed = input(principal, tenant, "invoice.post", None);
        narrowed.credential_abilities = Some(abilities.as_slice());
        let denied = engine.decide(&narrowed);
        assert!(
            !denied.allowed,
            "a capability outside the credential's abilities is refused"
        );
        assert_eq!(denied.via, "policy.credential-ability");

        // The capability it DOES carry still passes ✓.
        let mut allowed = input(principal, tenant, "invoice.read", None);
        allowed.credential_abilities = Some(abilities.as_slice());
        assert!(engine.decide(&allowed).allowed);
    }

    #[test]
    fn feature_and_module_revision_changes_invalidate_snapshot() {
        let (principal, tenant) = ids();
        let engine = engine_with(principal, tenant, 0, &["invoice.post"], &["LE1"]);
        let snapshot = engine.snapshot(principal, tenant).unwrap();
        engine.set_runtime_revisions(FeatureRevision(2), ModuleRevision(1));
        assert!(!engine.snapshot_is_current(&snapshot, OffsetDateTime::now_utc()));

        engine.set_runtime_revisions(FeatureRevision(1), ModuleRevision(2));
        assert!(!engine.snapshot_is_current(&snapshot, OffsetDateTime::now_utc()));
    }

    #[test]
    fn authorization_snapshot_expires_at_the_exact_grant_deadline() {
        let (principal, tenant) = ids();
        let engine = engine_with(principal, tenant, 0, &["invoice.read"], &["LE1"]);
        let mut snapshot = engine.snapshot(principal, tenant).unwrap();
        let now = OffsetDateTime::now_utc();
        snapshot.computed_at = now;
        snapshot.valid_until = Some(now + time::Duration::seconds(1));
        assert!(engine.snapshot_is_current(&snapshot, now));
        assert!(!engine.snapshot_is_current(&snapshot, now + time::Duration::seconds(1)));
    }

    #[test]
    fn grant_condition_paths_are_or_of_and_and_fail_closed_without_attributes() {
        let (principal, tenant) = ids();
        let engine = engine_with(principal, tenant, 0, &["invoice.read"], &["LE1"]);
        let mut snapshot = engine.snapshot(principal, tenant).unwrap();
        snapshot.capability_condition_sets.insert(
            "invoice.read".into(),
            vec![
                vec![Condition {
                    field: "department".into(),
                    op: CondOp::Eq,
                    value: json!("finance"),
                }],
                vec![Condition {
                    field: "region".into(),
                    op: CondOp::In,
                    value: json!(["eu", "uk"]),
                }],
            ],
        );
        engine.install_snapshot(snapshot);
        let attrs = json!({"department":"sales", "region":"eu"});
        let mut request = input(principal, tenant, "invoice.read", None);
        request.attributes = Some(&attrs);
        assert!(
            engine.decide(&request).allowed,
            "the second independent grant path matches"
        );
        let missing = input(principal, tenant, "invoice.read", None);
        assert_eq!(engine.decide(&missing).via, "policy.grant-condition");
        let denied_attrs = json!({"department":"sales", "region":"apac"});
        let mut denied = input(principal, tenant, "invoice.read", None);
        denied.attributes = Some(&denied_attrs);
        assert_eq!(engine.decide(&denied).via, "policy.grant-condition");
    }

    #[test]
    fn durable_grant_hydrator_installs_direct_and_role_authority_and_revision_reader() {
        use keel_identity::{
            authorization::{DirectCapabilityGrant, InMemoryAuthorizationGrantStore},
            store::{InMemoryMembershipStore, MembershipStore},
            Membership, MembershipStatus,
        };
        use uuid::Uuid;
        let principal = PrincipalId::new();
        let tenant = TenantId::new();
        let membership_id = keel_foundation::MembershipId::new();
        let memberships = Arc::new(InMemoryMembershipStore::new());
        memberships
            .grant(Membership {
                id: membership_id,
                principal_id: principal,
                tenant_id: tenant,
                status: MembershipStatus::Active,
                joined_at: OffsetDateTime::now_utc(),
            })
            .unwrap();
        let grants = Arc::new(InMemoryAuthorizationGrantStore::new());
        grants.set_membership_active(tenant, membership_id, true);
        grants
            .grant_capability(DirectCapabilityGrant {
                id: Uuid::now_v7(),
                tenant_id: tenant,
                membership_id,
                capability: "invoice.read".into(),
                conditions: json!([]),
                granted_by: None,
                granted_at: OffsetDateTime::now_utc(),
                expires_at: None,
                revoked_at: None,
            })
            .unwrap();
        let engine = Arc::new(PolicyEngine::new());
        let hydrator =
            AuthorizationSnapshotHydrator::new(memberships, grants.clone(), engine.clone());
        let snapshot = hydrator.hydrate(principal, tenant).unwrap();
        assert!(snapshot.capabilities.contains("invoice.read"));
        assert_eq!(snapshot.authorization_revision.0, 1);
        let request = input(principal, tenant, "invoice.read", None);
        assert!(engine.decide(&request).allowed);
        assert_eq!(engine.refresh_authorization_revision().unwrap(), ());
    }

    #[test]
    fn old_or_future_dated_snapshot_is_rejected() {
        let (principal, tenant) = ids();
        let engine = engine_with(principal, tenant, 0, &["invoice.post"], &["LE1"]);
        let mut snapshot = engine.snapshot(principal, tenant).unwrap();
        snapshot.computed_at =
            OffsetDateTime::now_utc() - time::Duration::seconds(MAX_SNAPSHOT_AGE_SECS + 1);
        assert!(!engine.snapshot_is_current(&snapshot, OffsetDateTime::now_utc()));

        snapshot.computed_at =
            OffsetDateTime::now_utc() + time::Duration::seconds(MAX_FUTURE_SNAPSHOT_SKEW_SECS + 1);
        assert!(!engine.snapshot_is_current(&snapshot, OffsetDateTime::now_utc()));
    }

    #[test]
    fn stale_revision_forces_safe_path() {
        let (principal, tenant) = ids();
        let engine = engine_with(principal, tenant, 0, &["invoice.post"], &["LE1"]);
        engine.bump_revision();
        let d = engine.decide(&input(principal, tenant, "invoice.post", None));
        assert!(!d.allowed);
        assert_eq!(d.via, "policy.stale-revision");
    }

    #[test]
    fn abac_conditions() {
        let (principal, tenant) = ids();
        let engine = engine_with(principal, tenant, 0, &["invoice.post"], &["LE1"]);
        let conds = vec![Condition {
            field: "amount".into(),
            op: CondOp::Lte,
            value: json!(500000),
        }];
        let attrs_ok = json!({"amount": 400000});
        let mut i = input(principal, tenant, "invoice.post", Some("LE1"));
        i.attributes = Some(&attrs_ok);
        i.conditions = &conds;
        assert!(engine.decide(&i).allowed);

        let attrs_big = json!({"amount": 900000});
        let mut i = input(principal, tenant, "invoice.post", Some("LE1"));
        i.attributes = Some(&attrs_big);
        i.conditions = &conds;
        assert!(!engine.decide(&i).allowed);
    }

    #[test]
    fn missing_capability_denied() {
        let (principal, tenant) = ids();
        let engine = engine_with(principal, tenant, 0, &["stock.view"], &["LE1"]);
        let d = engine.decide(&input(principal, tenant, "invoice.post", None));
        assert!(!d.allowed && d.via == "policy.capability");
    }

    #[test]
    fn resource_state_conjunct() {
        let (principal, tenant) = ids();
        let engine = engine_with(principal, tenant, 0, &["invoice.post"], &["LE1"]);
        let mut i = input(principal, tenant, "invoice.post", Some("LE1"));
        i.resource_state = Some("locked");
        let d = engine.decide(&i);
        assert!(!d.allowed && d.via == "policy.state");
    }

    #[test]
    fn platform_authz_uses_system_tenant_snapshot_without_forging_customer_tenant() {
        use keel_context::PrincipalContext;
        let principal = PrincipalId::new();
        let engine = Arc::new(engine_with(
            principal,
            TenantId::system(),
            0,
            &["tenant.lifecycle.manage"],
            &[],
        ));
        let authz = PlatformPolicyAuthz { engine };
        let ctx = ExecutionContext::builder(
            keel_foundation::ExecutionProfileKind::System,
            OffsetDateTime::now_utc(),
        )
        .plane(SecurityPlane::Platform)
        .principal(PrincipalContext {
            id: principal,
            display: None,
        })
        .build()
        .unwrap();
        let target = TenantId::new();
        let attributes = json!({"target_tenant": target});
        let request = AuthzRequest {
            capability: Some("tenant.lifecycle.manage"),
            resource_owner_path: None,
            resource_state: None,
            module_enabled: Some(true),
            module: None,
            attributes: Some(&attributes),
        };
        assert!(authz.authorize(&ctx, &request).allowed);
        assert!(
            ctx.tenant.is_none(),
            "platform authority must not manufacture a tenant context"
        );
    }

    #[test]
    fn platform_authz_rejects_tenant_plane_and_missing_platform_snapshot() {
        use keel_context::{PrincipalContext, TenantContext};
        let principal = PrincipalId::new();
        let engine = Arc::new(PolicyEngine::new());
        let authz = PlatformPolicyAuthz { engine };
        let now = OffsetDateTime::now_utc();
        let platform_ctx =
            ExecutionContext::builder(keel_foundation::ExecutionProfileKind::System, now)
                .plane(SecurityPlane::Platform)
                .principal(PrincipalContext {
                    id: principal,
                    display: None,
                })
                .build()
                .unwrap();
        let request = AuthzRequest {
            capability: Some("tenant.lifecycle.manage"),
            resource_owner_path: None,
            resource_state: None,
            module_enabled: Some(true),
            module: None,
            attributes: None,
        };
        assert!(!authz.authorize(&platform_ctx, &request).allowed);

        let tenant_ctx =
            ExecutionContext::builder(keel_foundation::ExecutionProfileKind::System, now)
                .plane(SecurityPlane::Tenant)
                .principal(PrincipalContext {
                    id: principal,
                    display: None,
                })
                .tenant(TenantContext {
                    id: TenantId::new(),
                    slug: "customer".into(),
                    plan: "standard".into(),
                })
                .build()
                .unwrap();
        let denied = authz.authorize(&tenant_ctx, &request);
        assert!(!denied.allowed);
        assert_eq!(denied.via, "policy.platform-plane");
    }

    /// Per-tenant module activation (L16 A16): the security layer decides
    /// enablement from the tenant's snapshot, not from a caller-supplied flag.
    #[test]
    fn a_named_module_is_gated_by_the_tenant_snapshot() {
        let (principal, tenant) = ids();

        // The tenant holds the operation capability but NOT `module.billing`.
        let engine = engine_with(principal, tenant, 1, &["billing.charge"], &["/"]);
        let mut request = input(principal, tenant, "billing.charge", None);
        request.module = Some("billing");
        let denied = engine.decide(&request);
        assert!(!denied.allowed, "an ungranted module must not serve");
        assert_eq!(denied.via, "policy.module");

        // The same tenant, now granted `module.billing`: allowed.
        let engine = engine_with(
            principal,
            tenant,
            1,
            &["billing.charge", "module.billing"],
            &["/"],
        );
        let mut request = input(principal, tenant, "billing.charge", None);
        request.module = Some("billing");
        assert!(
            engine.decide(&request).allowed,
            "the granted module serves"
        );

        // The caller's flag is advisory: it cannot grant a module the tenant lacks.
        let engine = engine_with(principal, tenant, 1, &["billing.charge"], &["/"]);
        let mut request = input(principal, tenant, "billing.charge", None);
        request.module = Some("billing");
        request.module_enabled = true;
        assert!(
            !engine.decide(&request).allowed,
            "module_enabled=true must not bypass a missing module grant"
        );
    }

    /// An operation that names no module keeps the pre-activation behaviour.
    #[test]
    fn an_unnamed_operation_falls_back_to_the_flag() {
        let (principal, tenant) = ids();
        let engine = engine_with(principal, tenant, 1, &["invoice.read"], &["/"]);

        let mut request = input(principal, tenant, "invoice.read", None);
        request.module = None;
        request.module_enabled = false;
        assert_eq!(engine.decide(&request).via, "policy.module");

        request.module_enabled = true;
        assert!(engine.decide(&request).allowed);
    }
}
