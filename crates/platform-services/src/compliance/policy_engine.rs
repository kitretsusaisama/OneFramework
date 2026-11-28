//! Enterprise compliance policy engine, rule digest verification, and exception governance (P10.11).

use kernel::digest::ContentDigest;
use kernel::identity::{OrganizationId, PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;
use std::time::SystemTime;
use thiserror::Error;
use tokio::sync::RwLock;

/// Errors arising in enterprise policy evaluation and exception registration.
#[derive(Debug, Error)]
pub enum PolicyError {
    #[error("Policy digest mismatch: expected {expected}, actual {actual}")]
    PolicyDigestMismatch { expected: String, actual: String },

    #[error("Exception self-approval denied: owner {owner} cannot approve their own exception")]
    SelfApprovalDenied { owner: String },

    #[error("Exception justification cannot be empty")]
    EmptyJustification,

    #[error("Invalid exception expiration: expires_at must be strictly after granted_at")]
    InvalidExpiration,

    #[error("Policy exception {exception_id} expired at {expired_at}")]
    ExceptionExpired {
        exception_id: String,
        expired_at: String,
    },

    #[error("Unauthorized policy bypass attempt: rule {rule_id} has no valid exception")]
    UnauthorizedBypass { rule_id: String },

    #[error("Policy rule {rule_id} not found in policy {policy_id}")]
    RuleNotFound {
        policy_id: String,
        rule_id: String,
    },
}

/// Categorical severity for policy rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PolicySeverity {
    Low,
    Medium,
    High,
    Critical,
}

impl fmt::Display for PolicySeverity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Low => write!(f, "LOW"),
            Self::Medium => write!(f, "MEDIUM"),
            Self::High => write!(f, "HIGH"),
            Self::Critical => write!(f, "CRITICAL"),
        }
    }
}

/// An individual compliance rule within an enterprise policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyRule {
    pub rule_id: String,
    pub name: String,
    pub description: String,
    pub severity: PolicySeverity,
}

/// A versioned, cryptographically sealed enterprise compliance policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnterprisePolicy {
    pub policy_id: String,
    pub version: u32,
    pub name: String,
    pub rules: Vec<PolicyRule>,
    pub digest: String,
}

impl EnterprisePolicy {
    /// Constructs a new enterprise policy and computes its cryptographic digest.
    pub fn new(policy_id: String, version: u32, name: String, rules: Vec<PolicyRule>) -> Self {
        let mut policy = Self {
            policy_id,
            version,
            name,
            rules,
            digest: String::new(),
        };
        policy.digest = policy.compute_digest();
        policy
    }

    /// Computes the deterministic SHA-256 digest of this policy specification.
    pub fn compute_digest(&self) -> String {
        let mut sorted_rules = self.rules.clone();
        sorted_rules.sort_by(|a, b| a.rule_id.cmp(&b.rule_id));

        let mut preimage = format!("{}:{}:{}", self.policy_id, self.version, self.name);
        for rule in &sorted_rules {
            preimage.push_str(&format!(
                "|{}:{}:{}:{}",
                rule.rule_id, rule.name, rule.description, rule.severity
            ));
        }

        ContentDigest::of_bytes(preimage.as_bytes()).to_hex()
    }

    /// Validates that the policy definition matches its signed cryptographic digest.
    pub fn verify_digest(&self) -> Result<(), PolicyError> {
        let computed = self.compute_digest();
        if computed != self.digest {
            return Err(PolicyError::PolicyDigestMismatch {
                expected: self.digest.clone(),
                actual: computed,
            });
        }
        Ok(())
    }
}

/// A violation identified during policy evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyViolation {
    pub rule_id: String,
    pub severity: PolicySeverity,
    pub resource_id: String,
    pub message: String,
}

/// Result of policy evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyEvaluationResult {
    pub policy_id: String,
    pub is_compliant: bool,
    pub violations: Vec<PolicyViolation>,
    pub exemptions_applied: Vec<String>,
}

/// An authorized, time-bounded exception to a specific compliance rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyException {
    pub exception_id: String,
    pub policy_id: String,
    pub rule_id: String,
    pub organization_id: OrganizationId,
    pub tenant_id: Option<TenantId>,
    pub owner_id: PrincipalId,
    pub approved_by: PrincipalId,
    pub justification: String,
    pub granted_at: SystemTime,
    pub expires_at: SystemTime,
}

impl PolicyException {
    /// Validates whether the exception is currently active.
    pub fn is_valid(&self, now: SystemTime) -> bool {
        now >= self.granted_at && now < self.expires_at
    }
}

/// Thread-safe in-memory registry of authorized compliance exceptions.
#[derive(Default)]
pub struct ExceptionRegistry {
    exceptions: HashMap<String, PolicyException>,
}

impl ExceptionRegistry {
    pub fn new() -> Self {
        Self {
            exceptions: HashMap::new(),
        }
    }

    /// Registers a new exception enforcing dual-control, non-empty justification, and valid expiration.
    pub fn register_exception(&mut self, exception: PolicyException) -> Result<(), PolicyError> {
        if exception.owner_id == exception.approved_by {
            return Err(PolicyError::SelfApprovalDenied {
                owner: exception.owner_id.to_string(),
            });
        }

        if exception.justification.trim().is_empty() {
            return Err(PolicyError::EmptyJustification);
        }

        if exception.expires_at <= exception.granted_at {
            return Err(PolicyError::InvalidExpiration);
        }

        self.exceptions
            .insert(exception.exception_id.clone(), exception);
        Ok(())
    }

    /// Looks up an active exception. If an exception matches but has expired, returns an explicit `ExceptionExpired` error.
    pub fn lookup_active_exception(
        &self,
        policy_id: &str,
        rule_id: &str,
        org_id: &OrganizationId,
        tenant_id: Option<&TenantId>,
        now: SystemTime,
    ) -> Result<Option<&PolicyException>, PolicyError> {
        for ex in self.exceptions.values() {
            if ex.policy_id == policy_id
                && ex.rule_id == rule_id
                && &ex.organization_id == org_id
                && (ex.tenant_id.as_ref() == tenant_id || ex.tenant_id.is_none())
            {
                if !ex.is_valid(now) {
                    return Err(PolicyError::ExceptionExpired {
                        exception_id: ex.exception_id.clone(),
                        expired_at: format!("{:?}", ex.expires_at),
                    });
                }
                return Ok(Some(ex));
            }
        }
        Ok(None)
    }
}

/// Policy evaluation engine with automated exception checking.
pub struct PolicyEngine {
    policy: EnterprisePolicy,
    registry: Arc<RwLock<ExceptionRegistry>>,
}

impl PolicyEngine {
    pub fn new(policy: EnterprisePolicy, registry: Arc<RwLock<ExceptionRegistry>>) -> Self {
        Self { policy, registry }
    }

    /// Evaluates raw resource assertions against the policy and active exceptions.
    pub async fn evaluate(
        &self,
        org_id: &OrganizationId,
        tenant_id: Option<&TenantId>,
        resource_id: &str,
        detected_violations: Vec<(String, String)>, // (rule_id, violation_message)
        now: SystemTime,
    ) -> Result<PolicyEvaluationResult, PolicyError> {
        self.policy.verify_digest()?;

        let registry = self.registry.read().await;
        let mut final_violations = Vec::new();
        let mut exemptions_applied = Vec::new();

        for (rule_id, msg) in detected_violations {
            let rule = self
                .policy
                .rules
                .iter()
                .find(|r| r.rule_id == rule_id)
                .ok_or_else(|| PolicyError::RuleNotFound {
                    policy_id: self.policy.policy_id.clone(),
                    rule_id: rule_id.clone(),
                })?;

            // Check if active exception exists
            match registry.lookup_active_exception(
                &self.policy.policy_id,
                &rule_id,
                org_id,
                tenant_id,
                now,
            ) {
                Ok(Some(exception)) => {
                    exemptions_applied.push(exception.exception_id.clone());
                }
                Ok(None) => {
                    final_violations.push(PolicyViolation {
                        rule_id: rule_id.clone(),
                        severity: rule.severity,
                        resource_id: resource_id.to_string(),
                        message: msg,
                    });
                }
                Err(e) => {
                    // Expired exception -> record violation and fail-closed
                    final_violations.push(PolicyViolation {
                        rule_id: rule_id.clone(),
                        severity: rule.severity,
                        resource_id: resource_id.to_string(),
                        message: format!("{msg} (Expired exception: {e})"),
                    });
                }
            }
        }

        let is_compliant = final_violations.is_empty();

        Ok(PolicyEvaluationResult {
            policy_id: self.policy.policy_id.clone(),
            is_compliant,
            violations: final_violations,
            exemptions_applied,
        })
    }
}
