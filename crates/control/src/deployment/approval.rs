//! Cryptographic approval binding for immutable deployment plans.

use super::error::DeploymentError;
use super::plan::{DeploymentId, DeploymentPlan};
use kernel::digest::ContentDigest;
use kernel::identity::PrincipalId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

/// Formal approval granted to an exact deployment plan digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeploymentApproval {
    pub deployment_id: DeploymentId,
    pub approved_plan_digest: ContentDigest,
    pub approved_by: PrincipalId,
    pub approved_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

impl DeploymentApproval {
    pub fn new(
        deployment_id: DeploymentId,
        approved_plan_digest: ContentDigest,
        approved_by: PrincipalId,
        ttl_seconds: i64,
        now: OffsetDateTime,
    ) -> Self {
        Self {
            deployment_id,
            approved_plan_digest,
            approved_by,
            approved_at: now,
            expires_at: now + time::Duration::seconds(ttl_seconds),
        }
    }

    /// Verifies that this approval binds to the target plan's digest and has not expired.
    pub fn verify_against_plan(
        &self,
        plan: &DeploymentPlan,
        now: OffsetDateTime,
    ) -> Result<(), DeploymentError> {
        if self.deployment_id != plan.id {
            return Err(DeploymentError::ApprovalMissing(*plan.id.as_uuid()));
        }

        // Separation of duties (L18 §12.3): the approver must be independent
        // of the requester. Bind both to the immutable plan so the check cannot
        // be defeated by mutating either side after submission.
        if self.approved_by == plan.requested_by {
            return Err(DeploymentError::SelfApproval {
                deployment_id: *plan.id.as_uuid(),
                principal: *self.approved_by.as_uuid(),
            });
        }

        if self.approved_plan_digest != plan.plan_digest {
            return Err(DeploymentError::ApprovalDigestMismatch {
                plan_digest: plan.plan_digest.to_string(),
                approved_digest: self.approved_plan_digest.to_string(),
            });
        }

        if now > self.expires_at {
            return Err(DeploymentError::ApprovalExpired {
                deployment_id: *plan.id.as_uuid(),
                expired_at: self.expires_at.unix_timestamp(),
                now: now.unix_timestamp(),
            });
        }

        Ok(())
    }
}
