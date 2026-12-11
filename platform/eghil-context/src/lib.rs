//! # kelson-context
//! `ExecutionContext` — the resolved carrier of authority for one execution
//! (spec §2). It has no ambient state and is not a Serde transport type.
//!
//! The private construction seal prevents downstream struct-literal creation.
//! Public fields remain readable through an immutable `Deref` projection, but
//! authority data is held behind a private `Arc` and no `DerefMut` is exposed.
//! The public builder remains an unverified local construction API. Native host
//! execution verifies signed `SnapshotV2` envelopes against a bootstrap-pinned
//! verifier; host envelopes retain the exact pinned runtime generation. Raw
//! engine execution is fail-closed and concrete backends require an engine-issued
//! opaque permit. WASM `SnapshotV1` values remain reduced and are explicitly
//! downgraded to guest origin. Production ingress and key lifecycle wiring remain
//! deployment acceptance requirements.
//!
//! Identity separation (D lineage): **Principal** (who holds authority) ≠ **Actor**
//! (who physically acts) ≠ **Membership** (the edge that connects them).

use std::collections::BTreeSet;
use std::ops::Deref;
use std::sync::{Arc, Mutex};

use eghil_foundation::{
    ActorId, AppError, AuthorizationRevision, CorrelationId, Deadline, ExecutionId,
    ExecutionProfile, ExecutionProfileKind, FeatureRevision, LeaseId, Locale, PrincipalId,
    RequestId, ScopeNodeId, SecurityPlane, TenantId, TimeZone, TraceId,
};
use eghil_runtime_data_plane::{Generation, RuntimeSnapshot};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrincipalContext {
    pub id: PrincipalId,
    pub display: Option<String>,
}

/// How the actor relates to the authority being exercised.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActorMode {
    Own,
    Delegation {
        delegator: PrincipalId,
    },
    /// Platform support-mode via an elevation lease (P4/P5).
    Support {
        lease_id: LeaseId,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActorContext {
    pub id: ActorId,
    pub mode: ActorMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TenantContext {
    pub id: TenantId,
    pub slug: String,
    pub plan: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeNodeRef {
    pub id: ScopeNodeId,
    /// LE / BU / REGION / LOCATION / BRANCH / DEPARTMENT / COST_CENTER / WAREHOUSE / custom.
    pub kind: String,
    /// Materialized path, e.g. `LE1|LOC5`.
    pub path: String,
}

/// Frozen effective scope: computed once (memberships → scope graph), revision-pinned.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeSnapshot {
    /// Tenant binding of the resolved scope. Non-empty tenant scope snapshots
    /// must carry this value; it is never inferred from node paths.
    #[serde(default)]
    pub tenant_id: Option<TenantId>,
    pub nodes: Vec<ScopeNodeRef>,
    pub revision: AuthorizationRevision,
    #[serde(with = "time::serde::iso8601")]
    pub computed_at: OffsetDateTime,
}

/// Ownership fact: which scope owns a resource (separate from "where may I operate").
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnershipRef {
    pub resource_type: String,
    pub resource_id: Uuid,
    pub owner_scope_path: String,
    pub tenant_id: TenantId,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnershipSnapshot {
    pub entries: Vec<OwnershipRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorizationSnapshot {
    pub revision: AuthorizationRevision,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureSnapshot {
    pub revision: FeatureRevision,
    pub flags: BTreeSet<String>,
}

/// Active process-local context. Handlers receive `Arc<ExecutionContext>`.
/// A context reconstructed from the guest wire format is explicitly marked as
/// `GuestSnapshot` and must not cross host execution or persistence boundaries.
#[derive(Debug, Clone)]
pub struct ExecutionContext {
    // Authority-bearing state is held behind a private Arc. Deref is immutable
    // and there is deliberately no DerefMut implementation. Consequently,
    // downstream callers cannot mutate identity/scope/plane/credential claims
    // through Arc::get_mut, even though the read-only field access syntax stays
    // source-compatible (`ctx.tenant`, `ctx.principal`, ...).
    _construction_seal: ContextConstructionSeal,
    origin: ExecutionContextOrigin,
    view: Arc<ExecutionContextView>,
}

/// Immutable public projection of one active execution context.
///
/// Fields remain public for read compatibility. The owning `ExecutionContext`
/// exposes this type only through `Deref<Target = ExecutionContextView>` and
/// never exposes a mutable reference to it.
#[derive(Debug, Clone)]
pub struct ExecutionContextView {
    pub execution_id: ExecutionId,
    pub request_id: Option<RequestId>,
    pub correlation_id: CorrelationId,
    pub causation_id: Option<CorrelationId>,
    /// Observability join id for this execution's log/span trail (S1).
    pub trace_id: TraceId,

    pub plane: SecurityPlane,
    pub principal: PrincipalContext,
    pub actor: ActorContext,
    /// None only for platform-plane executions (provisioning, registry ops).
    pub tenant: Option<TenantContext>,
    pub scope: Option<ScopeSnapshot>,
    pub ownership: OwnershipSnapshot,
    pub authorization: Option<AuthorizationSnapshot>,
    pub feature: Option<FeatureSnapshot>,

    pub profile: ExecutionProfile,
    pub deadline: Deadline,
    pub locale: Locale,
    /// IANA timezone for display/business-day semantics; instants stay UTC (S1).
    pub timezone: TimeZone,
    /// The credential's capability narrowing, intersected by authorization.
    pub credential_abilities: Option<Vec<String>>,
    /// The one process-local runtime generation pinned for this execution.
    pub runtime: Arc<RuntimeSnapshot>,
}

impl Deref for ExecutionContext {
    type Target = ExecutionContextView;

    fn deref(&self) -> &Self::Target {
        &self.view
    }
}

#[derive(Debug, Clone)]
struct ContextConstructionSeal;

/// Private provenance marker. `BuilderIssued` is deliberately NOT a claim of
/// cryptographic authentication: it only distinguishes a locally constructed
/// context from data downgraded through the guest ABI.
#[derive(Debug, Clone)]
enum ExecutionContextOrigin {
    BuilderIssued,
    GuestSnapshot,
    VerifiedHost { expires_at_unix_ms: Arc<Mutex<i64>> },
}

fn default_runtime_snapshot() -> Arc<RuntimeSnapshot> {
    Arc::new(RuntimeSnapshot::boot())
}

/// Versioned, data-only representation of an execution context.
///
/// This DTO is suitable for persistence, diagnostics and the guest transport,
/// but it is **not authority**. Its only context conversion is an explicit
/// downgrade to a context marked `GuestSnapshot`; host execution and database
/// boundaries reject that origin. Deserializing this DTO never authenticates
/// its issuer or claims.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutionContextSnapshotV1 {
    pub schema_version: u16,
    pub execution_id: ExecutionId,
    pub request_id: Option<RequestId>,
    pub correlation_id: CorrelationId,
    pub causation_id: Option<CorrelationId>,
    pub trace_id: TraceId,
    pub plane: SecurityPlane,
    pub principal: PrincipalContext,
    pub actor: ActorContext,
    pub tenant: Option<TenantContext>,
    pub scope: Option<ScopeSnapshot>,
    pub ownership: OwnershipSnapshot,
    pub authorization: Option<AuthorizationSnapshot>,
    pub feature: Option<FeatureSnapshot>,
    pub profile: ExecutionProfile,
    pub deadline: Deadline,
    pub locale: Locale,
    pub timezone: TimeZone,
    pub credential_abilities: Option<Vec<String>>,
}

impl ExecutionContextSnapshotV1 {
    pub const VERSION: u16 = 1;

    /// Rejects an unsupported schema version before a caller inspects fields.
    pub fn validate_schema(&self) -> Result<(), AppError> {
        if self.schema_version != Self::VERSION {
            return Err(AppError::validation(
                "unsupported execution-context snapshot version",
            ));
        }
        Ok(())
    }

    /// Rebuilds a deliberately untrusted guest-local context. The private
    /// provenance marker ensures this value cannot be mistaken for a host
    /// ingress context by the engine or direct database backends.
    pub fn into_guest_context(self) -> Result<ExecutionContext, AppError> {
        self.validate_schema()?;
        Ok(ExecutionContext {
            _construction_seal: ContextConstructionSeal,
            origin: ExecutionContextOrigin::GuestSnapshot,
            view: Arc::new(ExecutionContextView {
                execution_id: self.execution_id,
                request_id: self.request_id,
                correlation_id: self.correlation_id,
                causation_id: self.causation_id,
                trace_id: self.trace_id,
                plane: self.plane,
                principal: self.principal,
                actor: self.actor,
                tenant: self.tenant,
                scope: self.scope,
                ownership: self.ownership,
                authorization: self.authorization,
                feature: self.feature,
                profile: self.profile,
                deadline: self.deadline,
                locale: self.locale,
                timezone: self.timezone,
                credential_abilities: self.credential_abilities,
                runtime: default_runtime_snapshot(),
            }),
        })
    }
}

impl ExecutionContext {
    pub fn builder(kind: ExecutionProfileKind, now: OffsetDateTime) -> ContextBuilder {
        ContextBuilder {
            execution_id: ExecutionId::new(),
            request_id: None,
            correlation_id: CorrelationId::new(),
            causation_id: None,
            trace_id: TraceId::new(),
            plane: SecurityPlane::Tenant,
            principal: None,
            actor: None,
            tenant: None,
            scope: None,
            ownership: OwnershipSnapshot::default(),
            authorization: None,
            feature: None,
            profile: ExecutionProfile::resolve(kind),
            deadline: Deadline::from_timeout(now, ExecutionProfile::resolve(kind).timeout_secs),
            locale: Locale::default(),
            timezone: None,
            credential_abilities: None,
            runtime: None,
        }
    }

    pub fn tenant_id(&self) -> Option<TenantId> {
        self.tenant.as_ref().map(|t| t.id)
    }

    /// Return tenant authority only after the host attestation has been
    /// verified and while its admission lease is live. A tenant id copied from
    /// a DTO, header or builder-issued context is not sufficient.
    pub fn ensure_verified_tenant(&self) -> Result<TenantId, AppError> {
        self.ensure_verified_host()?;
        if self.plane != SecurityPlane::Tenant {
            return Err(AppError::denied(
                "platform-plane execution cannot be used as tenant authority",
            ));
        }
        let tenant = self
            .tenant
            .as_ref()
            .ok_or_else(|| AppError::denied("verified tenant execution has no tenant scope"))?;
        if tenant.id.is_system() {
            return Err(AppError::denied(
                "reserved system tenant cannot be used as an application tenant",
            ));
        }
        Ok(tenant.id)
    }

    /// Check that this verified context is bound to one expected tenant. This
    /// is intended for tenant-specific DB/cache/worker pool routing.
    pub fn ensure_verified_tenant_is(&self, expected: TenantId) -> Result<(), AppError> {
        let actual = self.ensure_verified_tenant()?;
        if actual != expected {
            return Err(AppError::denied(
                "verified execution tenant does not match the selected tenant resource",
            ));
        }
        Ok(())
    }

    /// True only for a context reconstructed from the untrusted guest ABI.
    /// This is a provenance guard, not an authentication assertion.
    pub fn is_guest_snapshot(&self) -> bool {
        matches!(&self.origin, ExecutionContextOrigin::GuestSnapshot)
    }

    /// True only when the context was reconstructed after verifying a signed
    /// host attestation against a configured trust root and replay store.
    pub fn is_verified_host(&self) -> bool {
        matches!(&self.origin, ExecutionContextOrigin::VerifiedHost { .. })
    }

    /// True only for a context constructed locally by the builder. The signing
    /// boundary may accept this state only after the host has authenticated and
    /// resolved the caller; it must never re-sign an already-attested context.
    pub(crate) fn is_builder_issued(&self) -> bool {
        matches!(&self.origin, ExecutionContextOrigin::BuilderIssued)
    }

    /// Fail closed unless this context crossed the signed host verifier and its
    /// admission lease is still live. The lease is copied into the immutable
    /// context so passing `shared_context()` cannot discard attestation expiry.
    pub fn ensure_verified_host(&self) -> Result<(), AppError> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            return self.ensure_verified_host_at(crate::attestation::system_unix_ms()?);
        }
        #[cfg(target_arch = "wasm32")]
        {
            Err(AppError::denied(
                "a guest runtime cannot assert host execution-context provenance",
            ))
        }
    }

    /// Deterministic lease check for security tests. Production callers must use
    /// `ensure_verified_host`, which obtains time from the host system clock.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn ensure_verified_host_at(&self, now_unix_ms: i64) -> Result<(), AppError> {
        let ExecutionContextOrigin::VerifiedHost { expires_at_unix_ms } = &self.origin else {
            return Err(AppError::denied(
                "execution context has no verified host attestation",
            ));
        };
        let expiry = *expires_at_unix_ms
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if now_unix_ms >= expiry {
            return Err(AppError::denied(
                "host execution-context attestation has expired",
            ));
        }
        Ok(())
    }

    /// Refreshes only the expiry of a previously verified host context.
    /// The caller must present a second independently verified envelope with
    /// the same immutable snapshot and application binding checked by
    /// `VerifiedExecutionContext::refresh_from`. No authority fields or
    /// runtime pins are mutated here.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn extend_verified_host_expiry(
        &self,
        expires_at_unix_ms: i64,
    ) -> Result<(), AppError> {
        let ExecutionContextOrigin::VerifiedHost {
            expires_at_unix_ms: current,
        } = &self.origin
        else {
            return Err(AppError::denied(
                "only a verified host context can be refreshed",
            ));
        };
        let mut current = current.lock().unwrap_or_else(|poison| poison.into_inner());
        *current = (*current).max(expires_at_unix_ms);
        Ok(())
    }

    /// Rejects the specific trust downgrade introduced by the guest ABI.
    /// This does not authenticate BuilderIssued contexts and must not be used
    /// as a replacement for host attestation or membership resolution.
    pub fn ensure_not_guest_snapshot(&self) -> Result<(), AppError> {
        if self.is_guest_snapshot() {
            return Err(AppError::denied(
                "guest snapshot context cannot cross a host execution boundary",
            ));
        }
        Ok(())
    }

    /// Produces a versioned data snapshot. This is deliberately one-way:
    /// snapshots are untrusted data and cannot be promoted back into authority.
    pub fn snapshot_v1(&self) -> ExecutionContextSnapshotV1 {
        ExecutionContextSnapshotV1 {
            schema_version: ExecutionContextSnapshotV1::VERSION,
            execution_id: self.execution_id,
            request_id: self.request_id,
            correlation_id: self.correlation_id,
            causation_id: self.causation_id,
            trace_id: self.trace_id,
            plane: self.plane,
            principal: self.principal.clone(),
            actor: self.actor.clone(),
            tenant: self.tenant.clone(),
            scope: self.scope.clone(),
            ownership: self.ownership.clone(),
            authorization: self.authorization.clone(),
            feature: self.feature.clone(),
            profile: self.profile.clone(),
            deadline: self.deadline.clone(),
            locale: self.locale.clone(),
            timezone: self.timezone.clone(),
            credential_abilities: self.credential_abilities.clone(),
        }
    }

    /// Which generation this execution serves. Telemetry and
    /// `change:plan` report this; they do not recompute it.
    pub fn generation(&self) -> Generation {
        self.runtime.generation
    }
}

/// Local context builder. Its validation is structural, not authentication;
/// builder-issued contexts must still originate behind trusted host ingress.
#[derive(Debug, Clone)]
pub struct ContextBuilder {
    execution_id: ExecutionId,
    request_id: Option<RequestId>,
    correlation_id: CorrelationId,
    causation_id: Option<CorrelationId>,
    trace_id: TraceId,
    plane: SecurityPlane,
    principal: Option<PrincipalContext>,
    actor: Option<ActorContext>,
    tenant: Option<TenantContext>,
    scope: Option<ScopeSnapshot>,
    ownership: OwnershipSnapshot,
    authorization: Option<AuthorizationSnapshot>,
    feature: Option<FeatureSnapshot>,
    profile: ExecutionProfile,
    deadline: Deadline,
    locale: Locale,
    timezone: Option<TimeZone>,
    credential_abilities: Option<Vec<String>>,
    runtime: Option<Arc<RuntimeSnapshot>>,
}

macro_rules! setter {
    ($name:ident, $field:ident, $ty:ty) => {
        pub fn $name(mut self, value: $ty) -> Self {
            self.$field = value;
            self
        }
    };
}

macro_rules! setter_opt {
    ($name:ident, $field:ident, $ty:ty) => {
        pub fn $name(mut self, value: $ty) -> Self {
            self.$field = Some(value);
            self
        }
    };
}

impl ContextBuilder {
    setter!(execution_id, execution_id, ExecutionId);
    setter_opt!(request_id, request_id, RequestId);
    setter!(correlation_id, correlation_id, CorrelationId);
    setter!(causation_id, causation_id, Option<CorrelationId>);
    setter!(trace_id, trace_id, TraceId);
    setter!(plane, plane, SecurityPlane);
    setter_opt!(principal, principal, PrincipalContext);
    setter_opt!(actor, actor, ActorContext);
    setter_opt!(tenant, tenant, TenantContext);
    setter_opt!(scope, scope, ScopeSnapshot);
    setter!(ownership, ownership, OwnershipSnapshot);
    setter_opt!(authorization, authorization, AuthorizationSnapshot);
    setter_opt!(feature, feature, FeatureSnapshot);
    setter!(deadline, deadline, Deadline);
    setter!(locale, locale, Locale);
    setter_opt!(timezone, timezone, TimeZone);
    /// Pin this execution to one published generation (ADR 0028 §4). Take it
    /// once, at entry, from `SnapshotCell::pin()` - a context built without a
    /// pin is a consumer that pins per unit of work, not per request.
    pub fn runtime(mut self, snapshot: Arc<RuntimeSnapshot>) -> Self {
        self.runtime = Some(snapshot);
        self
    }
    /// Confine this execution to the credential's **abilities** (Sanctum's
    /// narrowing ✓). The authorization boundary intersects the granted
    /// capabilities with the list ✓ — a narrowly-scoped token can then only
    /// exercise what it was granted ✓.
    pub fn with_credential_abilities(mut self, abilities: impl Into<Vec<String>>) -> Self {
        self.credential_abilities = Some(abilities.into());
        self
    }

    pub fn build(self) -> Result<std::sync::Arc<ExecutionContext>, AppError> {
        let principal = self
            .principal
            .ok_or_else(|| AppError::validation("execution context requires a principal"))?;
        let actor = self.actor.unwrap_or_else(|| ActorContext {
            id: ActorId::from_uuid(*principal.id.as_uuid()),
            mode: ActorMode::Own,
        });
        if self.plane == SecurityPlane::Tenant && self.tenant.is_none() {
            return Err(AppError::validation(
                "tenant-plane execution requires a tenant context",
            ));
        }
        if self.plane == SecurityPlane::Tenant {
            let tenant_id = self.tenant.as_ref().expect("checked above").id;
            if tenant_id.is_system() {
                return Err(AppError::validation(
                    "reserved system tenant cannot host tenant-plane execution",
                ));
            }
            if self.ownership.entries.iter().any(|entry| {
                entry.tenant_id != tenant_id
                    || !valid_context_scope_path(&entry.owner_scope_path)
                    || entry.resource_type.trim().is_empty()
                    || entry.resource_type.len() > 128
            }) {
                return Err(AppError::validation(
                    "ownership snapshot contains a cross-tenant or malformed resource reference",
                ));
            }
            if let Some(scope) = self.scope.as_ref() {
                let mut node_ids = BTreeSet::new();
                let mut node_paths = BTreeSet::new();
                let malformed_nodes = scope.nodes.len() > 4096
                    || scope.nodes.iter().any(|node| {
                        !valid_context_scope_path(&node.path)
                            || !node_ids.insert(node.id.to_string())
                            || !node_paths.insert(node.path.clone())
                    });
                if scope
                    .tenant_id
                    .is_some_and(|scope_tenant| scope_tenant != tenant_id)
                    || (scope.tenant_id.is_none() && !scope.nodes.is_empty())
                    || malformed_nodes
                {
                    return Err(AppError::validation(
                        "tenant scope snapshot is unbound, cross-tenant or contains malformed/duplicate nodes",
                    ));
                }
            }
        }
        if self.scope.is_none()
            && self.plane == SecurityPlane::Tenant
            && !self.profile.is_readonly()
        {
            return Err(AppError::validation(
                "tenant-plane mutation requires a resolved scope snapshot",
            ));
        }
        // Timezone: explicit override wins; otherwise derived from locale (S1).
        let timezone = self.timezone.unwrap_or_else(|| {
            TimeZone::parse(self.locale.timezone.clone()).unwrap_or_else(|_| TimeZone::utc())
        });
        Ok(std::sync::Arc::new(ExecutionContext {
            _construction_seal: ContextConstructionSeal,
            origin: ExecutionContextOrigin::BuilderIssued,
            view: Arc::new(ExecutionContextView {
                execution_id: self.execution_id,
                request_id: self.request_id,
                correlation_id: self.correlation_id,
                causation_id: self.causation_id,
                trace_id: self.trace_id,
                plane: self.plane,
                principal,
                actor,
                tenant: self.tenant,
                scope: self.scope,
                ownership: self.ownership,
                authorization: self.authorization,
                feature: self.feature,
                profile: self.profile,
                deadline: self.deadline,
                locale: self.locale,
                timezone,
                credential_abilities: self.credential_abilities,
                runtime: self.runtime.unwrap_or_else(default_runtime_snapshot),
            }),
        }))
    }
}

fn valid_context_scope_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && path.split('|').all(|segment| {
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && segment.len() <= 64
                && segment
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
}

#[cfg(not(target_arch = "wasm32"))]
pub mod attestation;

#[cfg(not(target_arch = "wasm32"))]
pub use attestation::{
    ContextAttestationClaimsV2, ContextAttestationV2, ContextIssuer, ContextReplayConsistency,
    ContextReplayFuture, ContextReplayGuard, ContextTrustKey, ContextTrustRoot, ContextVerifier,
    HostExecutionContextSnapshotV2, InMemoryContextReplayGuard, SignedExecutionContextV2,
    VerifiedExecutionContext,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn principal() -> PrincipalContext {
        PrincipalContext {
            id: PrincipalId::new(),
            display: None,
        }
    }

    fn tenant() -> TenantContext {
        TenantContext {
            id: TenantId::new(),
            slug: "acme".into(),
            plan: "standard".into(),
        }
    }

    fn scope() -> ScopeSnapshot {
        ScopeSnapshot {
            nodes: vec![],
            tenant_id: None,
            revision: AuthorizationRevision(1),
            computed_at: OffsetDateTime::now_utc(),
        }
    }

    #[test]
    fn tenant_plane_requires_tenant() {
        let ctx =
            ExecutionContext::builder(ExecutionProfileKind::Command, OffsetDateTime::now_utc())
                .principal(principal())
                .build();
        assert!(ctx.is_err());
    }

    #[test]
    fn tenant_scope_snapshot_rejects_cross_tenant_binding() {
        let tenant_a = TenantContext {
            id: TenantId::new(),
            slug: "a".into(),
            plan: "standard".into(),
        };
        let tenant_b = TenantId::new();
        let result =
            ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
                .principal(principal())
                .tenant(tenant_a)
                .scope(ScopeSnapshot {
                    tenant_id: Some(tenant_b),
                    nodes: vec![],
                    revision: AuthorizationRevision(1),
                    computed_at: OffsetDateTime::now_utc(),
                })
                .build();
        assert!(result.is_err());
    }

    #[test]
    fn non_empty_scope_snapshot_requires_explicit_tenant_binding() {
        let tenant = TenantContext {
            id: TenantId::new(),
            slug: "a".into(),
            plan: "standard".into(),
        };
        let result =
            ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
                .principal(principal())
                .tenant(tenant)
                .scope(ScopeSnapshot {
                    tenant_id: None,
                    nodes: vec![ScopeNodeRef {
                        id: ScopeNodeId::new(),
                        kind: "BRANCH".into(),
                        path: "BR1".into(),
                    }],
                    revision: AuthorizationRevision(1),
                    computed_at: OffsetDateTime::now_utc(),
                })
                .build();
        assert!(result.is_err());
    }

    #[test]
    fn mutation_requires_scope() {
        let ctx =
            ExecutionContext::builder(ExecutionProfileKind::Command, OffsetDateTime::now_utc())
                .principal(principal())
                .tenant(tenant())
                .build();
        assert!(ctx.is_err());
    }

    #[test]
    fn full_context_builds() {
        let ctx =
            ExecutionContext::builder(ExecutionProfileKind::Command, OffsetDateTime::now_utc())
                .principal(principal())
                .tenant(tenant())
                .scope(scope())
                .build()
                .expect("should build");
        assert_eq!(ctx.plane, SecurityPlane::Tenant);
        assert!(ctx.tenant_id().is_some());
    }

    #[test]
    fn tenant_context_rejects_cross_tenant_ownership_references() {
        let tenant = tenant();
        let other_tenant = TenantId::new();
        let snapshot = OwnershipSnapshot {
            entries: vec![OwnershipRef {
                resource_type: "invoice".into(),
                resource_id: Uuid::now_v7(),
                owner_scope_path: "LE1|BR1".into(),
                tenant_id: other_tenant,
            }],
        };
        let result =
            ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
                .principal(principal())
                .tenant(tenant)
                .ownership(snapshot)
                .build();
        assert!(
            result.is_err(),
            "an ownership snapshot cannot smuggle a resource from another tenant"
        );
    }

    #[test]
    fn tenant_context_rejects_noncanonical_ownership_paths() {
        let tenant = tenant();
        let snapshot = OwnershipSnapshot {
            entries: vec![OwnershipRef {
                resource_type: "invoice".into(),
                resource_id: Uuid::now_v7(),
                owner_scope_path: "LE1|..|ADMIN".into(),
                tenant_id: tenant.id,
            }],
        };
        let result =
            ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
                .principal(principal())
                .tenant(tenant)
                .ownership(snapshot)
                .build();
        assert!(
            result.is_err(),
            "scope traversal tokens must be rejected at context construction"
        );
    }

    #[test]
    fn platform_plane_allows_no_tenant() {
        let ctx =
            ExecutionContext::builder(ExecutionProfileKind::System, OffsetDateTime::now_utc())
                .plane(SecurityPlane::Platform)
                .principal(principal())
                .build();
        assert!(ctx.is_ok());
    }

    #[test]
    fn trace_id_autogenerated_and_overridable() {
        let a = ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
            .plane(SecurityPlane::Platform)
            .principal(principal())
            .build()
            .unwrap();
        let explicit = TraceId::new();
        let b = ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
            .plane(SecurityPlane::Platform)
            .principal(principal())
            .trace_id(explicit)
            .build()
            .unwrap();
        assert_ne!(a.trace_id, b.trace_id);
        assert_eq!(b.trace_id, explicit);
    }

    #[test]
    fn timezone_defaults_from_locale_and_overrides() {
        let ctx = ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
            .plane(SecurityPlane::Platform)
            .principal(principal())
            .build()
            .unwrap();
        // Locale::default carries Asia/Kolkata; timezone derives from it.
        assert_eq!(ctx.timezone.as_str(), "Asia/Kolkata");

        let ctx = ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
            .plane(SecurityPlane::Platform)
            .principal(principal())
            .timezone(TimeZone::utc())
            .build()
            .unwrap();
        assert_eq!(ctx.timezone, TimeZone::utc());
    }

    fn pinned(generation: u64) -> Arc<RuntimeSnapshot> {
        use eghil_runtime_data_plane::{ConfigRevision, ModulePins, RouteRevision};
        Arc::new(RuntimeSnapshot::new(
            Generation::new(generation),
            RouteRevision {
                manifests_hash: "e".repeat(64),
                artifact_digest: "f".repeat(64),
            },
            ConfigRevision {
                version: generation,
                hash: "0".repeat(64),
            },
            FeatureRevision(generation),
            AuthorizationRevision(generation),
            ModulePins::default(),
        ))
    }

    #[test]
    fn a_pinned_execution_names_its_generation() {
        let ctx = ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
            .plane(SecurityPlane::Platform)
            .principal(principal())
            .runtime(pinned(9))
            .build()
            .expect("should build");
        assert_eq!(ctx.generation(), Generation::new(9));
        // The pinned view is reachable only through the one carrier.
        assert_eq!(ctx.runtime.flags, FeatureRevision(9));
        assert_eq!(ctx.runtime.policies, AuthorizationRevision(9));
    }

    #[test]
    fn an_unpinned_execution_receives_boot_generation() {
        let ctx =
            ExecutionContext::builder(ExecutionProfileKind::Command, OffsetDateTime::now_utc())
                .principal(principal())
                .tenant(tenant())
                .scope(scope())
                .build()
                .expect("should build");
        assert_eq!(ctx.generation(), Generation::FIRST);
    }

    #[test]
    fn the_pin_never_crosses_the_wire() {
        let ctx = ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
            .plane(SecurityPlane::Platform)
            .principal(principal())
            .runtime(pinned(11))
            .build()
            .expect("should build");
        let snapshot = ctx.snapshot_v1();
        let bytes = serde_json::to_vec(&snapshot).expect("snapshot serializable");
        let value: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(value["schema_version"], ExecutionContextSnapshotV1::VERSION);
        assert!(
            value.get("runtime").is_none(),
            "a generation is process-local serving state, not authority state"
        );

        // Snapshot data can be revived only through the explicit guest-origin
        // downgrade; it cannot become a host-origin context through this API.
        let revived: ExecutionContextSnapshotV1 =
            serde_json::from_slice(&bytes).expect("snapshot round trip");
        revived
            .validate_schema()
            .expect("supported snapshot schema");
        assert_eq!(revived.principal.id, ctx.principal.id);
        assert_eq!(revived.execution_id, ctx.execution_id);
        let guest = revived.into_guest_context().expect("guest downgrade");
        assert!(guest.is_guest_snapshot());
        assert!(!ctx.is_guest_snapshot());
        assert!(guest.ensure_not_guest_snapshot().is_err());
        assert!(ctx.ensure_not_guest_snapshot().is_ok());
    }

    #[test]
    fn context_snapshot_rejects_unknown_fields() {
        let ctx = ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
            .plane(SecurityPlane::Platform)
            .principal(principal())
            .build()
            .expect("should build");
        let mut value = serde_json::to_value(ctx.snapshot_v1()).expect("snapshot");
        value["unreviewed_authority_claim"] = serde_json::json!(true);
        assert!(serde_json::from_value::<ExecutionContextSnapshotV1>(value).is_err());
    }

    #[test]
    fn unsupported_context_snapshot_version_is_rejected() {
        let ctx = ExecutionContext::builder(ExecutionProfileKind::Read, OffsetDateTime::now_utc())
            .plane(SecurityPlane::Platform)
            .principal(principal())
            .build()
            .expect("should build");
        let mut snapshot = ctx.snapshot_v1();
        snapshot.schema_version = 99;
        assert!(snapshot.validate_schema().is_err());
        assert!(snapshot.into_guest_context().is_err());
    }
}
