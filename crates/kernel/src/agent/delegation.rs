//! Enterprise Delegated Authority, Attenuating Grants, and Agent Identity (P13.3).

use crate::identity::{PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error, PartialEq, Eq, Clone)]
pub enum DelegationError {
    #[error("DELEGATION_ESCALATION: Child requested authority '{requested}' which exceeds parent grant '{granted:?}'")]
    AuthorityEscalationAttempt {
        requested: String,
        granted: Vec<String>,
    },

    #[error("DELEGATION_DEPTH_EXCEEDED: Maximum delegation depth of {max} exceeded at depth {attempted}")]
    DepthExceeded { max: u32, attempted: u32 },

    #[error("DELEGATION_REVOKED: Delegation grant '{0}' has been revoked fail-closed")]
    GrantRevoked(String),

    #[error("DELEGATION_EXPIRED: Delegation grant '{0}' expired at {1}")]
    GrantExpired(String, String),

    #[error("DELEGATION_TENANT_MISMATCH: Child grant cannot cross tenant boundary from {parent} to {child}")]
    TenantMismatch { parent: TenantId, child: TenantId },

    #[error("DELEGATION_INVALID_EXPIRY: Grant '{0}' has an invalid RFC3339 expiry")]
    InvalidExpiry(String),

    #[error(
        "DELEGATION_CHILD_EXPIRY_EXCEEDS_PARENT: Child grant expiry exceeds parent grant '{0}'"
    )]
    ChildExpiryExceedsParent(String),

    #[error("DELEGATION_PARENT_MISSING: Required parent grant '{0}' is missing")]
    ParentGrantMissing(String),

    #[error("DELEGATION_AUTHORITY_STORE_UNAVAILABLE: Delegation authority store failed: {0}")]
    AuthorityStoreUnavailable(String),
}

/// Strongly typed identifier for an autonomous AI agent instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AgentIdentity(pub Uuid);

impl AgentIdentity {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
}

impl Default for AgentIdentity {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for AgentIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// An immutable, attenuating capability grant delegating bounded authority to an agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegationGrant {
    pub grant_id: String,
    pub parent_grant_id: Option<String>,
    pub issuer_principal: PrincipalId,
    /// Agent that exercised the parent grant to create this child. Root grants have no delegator.
    /// Persisted as part of the immutable grant so the parent chain can be independently verified.
    #[serde(default)]
    pub delegated_by_agent: Option<AgentIdentity>,
    pub target_agent: AgentIdentity,
    pub tenant_id: TenantId,
    pub allowed_capabilities: Vec<String>,
    pub allowed_tools: Vec<String>,
    pub max_delegation_depth: u32,
    pub current_depth: u32,
    pub expires_at_utc: String,
    pub is_revoked: bool,
}

fn parse_expiry(value: &str) -> Option<time::OffsetDateTime> {
    time::OffsetDateTime::parse(value, &time::format_description::well_known::Rfc3339).ok()
}

impl DelegationGrant {
    /// Creates a root delegation grant issued directly by a human principal.
    ///
    /// Eight parameters is the shape of a root grant: an id, an issuer, a
    /// target, an expiry window, and four authority dimensions. Folding them
    /// into a builder would add a type whose only job is to be a parameter
    /// list, and this is a constructor called once per grant, not a hot path.
    #[allow(clippy::too_many_arguments)]
    pub fn root(
        grant_id: impl Into<String>,
        issuer_principal: PrincipalId,
        target_agent: AgentIdentity,
        tenant_id: TenantId,
        allowed_capabilities: Vec<String>,
        allowed_tools: Vec<String>,
        max_delegation_depth: u32,
        expires_at_utc: impl Into<String>,
    ) -> Self {
        Self {
            grant_id: grant_id.into(),
            parent_grant_id: None,
            issuer_principal,
            delegated_by_agent: None,
            target_agent,
            tenant_id,
            allowed_capabilities,
            allowed_tools,
            max_delegation_depth,
            current_depth: 0,
            expires_at_utc: expires_at_utc.into(),
            is_revoked: false,
        }
    }

    /// Derives an attenuating child grant.
    /// Invariant: Child authority MUST be a strict or equal subset of the parent authority.
    pub fn create_child_grant(
        &self,
        child_grant_id: impl Into<String>,
        child_agent: AgentIdentity,
        requested_capabilities: Vec<String>,
        requested_tools: Vec<String>,
        expires_at_utc: impl Into<String>,
    ) -> Result<Self, DelegationError> {
        self.create_child_grant_at(
            child_grant_id,
            child_agent,
            requested_capabilities,
            requested_tools,
            expires_at_utc,
            time::OffsetDateTime::now_utc(),
        )
    }

    /// Deterministic-time variant used by services that already evaluated the parent
    /// against a trusted database clock or injected clock.
    pub fn create_child_grant_at(
        &self,
        child_grant_id: impl Into<String>,
        child_agent: AgentIdentity,
        requested_capabilities: Vec<String>,
        requested_tools: Vec<String>,
        expires_at_utc: impl Into<String>,
        now: time::OffsetDateTime,
    ) -> Result<Self, DelegationError> {
        let child_grant_id = child_grant_id.into();
        // Parent and child validity are evaluated against one trusted timestamp.
        self.validate_at(now)?;

        // 2. Check maximum delegation depth without integer overflow.
        let next_depth =
            self.current_depth
                .checked_add(1)
                .ok_or(DelegationError::DepthExceeded {
                    max: self.max_delegation_depth,
                    attempted: u32::MAX,
                })?;
        if next_depth > self.max_delegation_depth {
            return Err(DelegationError::DepthExceeded {
                max: self.max_delegation_depth,
                attempted: next_depth,
            });
        }

        // 3. Attenuation check on capabilities: C_child ⊆ C_parent
        for cap in &requested_capabilities {
            if !self.allowed_capabilities.contains(cap) {
                return Err(DelegationError::AuthorityEscalationAttempt {
                    requested: cap.clone(),
                    granted: self.allowed_capabilities.clone(),
                });
            }
        }

        // 4. Child expiry cannot outlive its parent, and malformed timestamps
        // are rejected before a new authority artifact is created.
        let child_expiry_text = expires_at_utc.into();
        let parent_expiry = self.parsed_expiry()?;
        let child_expiry = parse_expiry(&child_expiry_text)
            .ok_or_else(|| DelegationError::InvalidExpiry(child_grant_id.clone()))?;
        if child_expiry <= now {
            return Err(DelegationError::GrantExpired(
                child_grant_id.clone(),
                child_expiry_text.clone(),
            ));
        }
        if child_expiry > parent_expiry {
            return Err(DelegationError::ChildExpiryExceedsParent(
                self.grant_id.clone(),
            ));
        }

        // 5. Attenuation check on tools: T_child ⊆ T_parent
        for tool in &requested_tools {
            if !self.allowed_tools.contains(tool) {
                return Err(DelegationError::AuthorityEscalationAttempt {
                    requested: tool.clone(),
                    granted: self.allowed_tools.clone(),
                });
            }
        }

        Ok(Self {
            grant_id: child_grant_id,
            parent_grant_id: Some(self.grant_id.clone()),
            issuer_principal: self.issuer_principal,
            delegated_by_agent: Some(self.target_agent),
            target_agent: child_agent,
            tenant_id: self.tenant_id,
            allowed_capabilities: requested_capabilities,
            allowed_tools: requested_tools,
            max_delegation_depth: self.max_delegation_depth,
            current_depth: next_depth,
            expires_at_utc: child_expiry_text,
            is_revoked: false,
        })
    }

    /// Parse and validate the grant lifetime and revocation state.
    pub fn validate_at(&self, now: time::OffsetDateTime) -> Result<(), DelegationError> {
        if self.is_revoked {
            return Err(DelegationError::GrantRevoked(self.grant_id.clone()));
        }
        let expires_at = self.parsed_expiry()?;
        if expires_at <= now {
            return Err(DelegationError::GrantExpired(
                self.grant_id.clone(),
                self.expires_at_utc.clone(),
            ));
        }
        Ok(())
    }

    fn parsed_expiry(&self) -> Result<time::OffsetDateTime, DelegationError> {
        parse_expiry(&self.expires_at_utc)
            .ok_or_else(|| DelegationError::InvalidExpiry(self.grant_id.clone()))
    }

    /// Checks whether this grant authorizes a specific capability.
    pub fn authorizes_capability(&self, capability: &str) -> Result<(), DelegationError> {
        self.validate_at(time::OffsetDateTime::now_utc())?;
        if !self.allowed_capabilities.iter().any(|c| c == capability) {
            return Err(DelegationError::AuthorityEscalationAttempt {
                requested: capability.to_string(),
                granted: self.allowed_capabilities.clone(),
            });
        }
        Ok(())
    }

    /// Checks whether this grant authorizes a specific tool.
    pub fn authorizes_tool(&self, tool: &str) -> Result<(), DelegationError> {
        self.validate_at(time::OffsetDateTime::now_utc())?;
        if !self.allowed_tools.iter().any(|t| t == tool) {
            return Err(DelegationError::AuthorityEscalationAttempt {
                requested: tool.to_string(),
                granted: self.allowed_tools.clone(),
            });
        }
        Ok(())
    }

    /// Revokes this grant fail-closed.
    pub fn revoke(&mut self) {
        self.is_revoked = true;
    }
}

/// Runtime-facing resolver for the authoritative, durable grant state.
/// Implementations must validate the complete parent chain and fail closed on
/// storage errors. It is called again before every protected side effect.
pub trait DelegationGrantResolver: Send + Sync {
    fn resolve_live_grant(
        &self,
        tenant_id: TenantId,
        grant_id: &str,
    ) -> Result<Option<DelegationGrant>, DelegationError>;
}
