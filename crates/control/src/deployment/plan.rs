//! Immutable deployment plan definition and cryptographic plan digest.

use crate::rollout::CanaryThresholds;
use kernel::digest::ContentDigest;
use kernel::identity::{ApplicationId, EnvironmentId, GenerationId, PrincipalId, RegionId};
use serde::{Deserialize, Serialize};
use std::fmt;
use time::OffsetDateTime;
use uuid::Uuid;

/// Strongly typed deployment identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DeploymentId(pub Uuid);

impl DeploymentId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }

    pub fn as_uuid(&self) -> &Uuid {
        &self.0
    }
}

impl Default for DeploymentId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for DeploymentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Strategy for rolling out a deployment to the fleet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DeploymentStrategy {
    Rolling {
        max_unavailable: u32,
        batch_size: u32,
    },
    Canary {
        initial_percentage: u8,
        step_percentage: u8,
        thresholds: CanaryThresholds,
    },
    BlueGreen {
        cutover_deadline_seconds: u64,
    },
    RegionByRegion {
        region_order: Vec<RegionId>,
    },
}

impl Default for DeploymentStrategy {
    fn default() -> Self {
        Self::Rolling {
            max_unavailable: 1,
            batch_size: 2,
        }
    }
}

/// Immutable deployment plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DeploymentPlan {
    pub id: DeploymentId,
    pub application_id: ApplicationId,
    pub environment_id: EnvironmentId,
    pub target_generation: GenerationId,
    pub target_artifact_digest: ContentDigest,
    pub strategy: DeploymentStrategy,
    /// The principal who requested this deployment. Part of the digest so it
    /// cannot be changed after the fact, and the party an approval must be
    /// independent of (separation of duties, L18 §12.3).
    pub requested_by: PrincipalId,
    pub plan_digest: ContentDigest,
    pub created_at: OffsetDateTime,
}

impl DeploymentPlan {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: DeploymentId,
        application_id: ApplicationId,
        environment_id: EnvironmentId,
        target_generation: GenerationId,
        target_artifact_digest: ContentDigest,
        strategy: DeploymentStrategy,
        requested_by: PrincipalId,
        now: OffsetDateTime,
    ) -> Self {
        let plan_digest = Self::compute_digest(
            &id,
            &application_id,
            &environment_id,
            &target_generation,
            &target_artifact_digest,
            &strategy,
            &requested_by,
        );

        Self {
            id,
            application_id,
            environment_id,
            target_generation,
            target_artifact_digest,
            strategy,
            requested_by,
            plan_digest,
            created_at: now,
        }
    }

    /// Computes the deterministic SHA-256 digest over all immutable plan attributes.
    pub fn compute_digest(
        id: &DeploymentId,
        app: &ApplicationId,
        env: &EnvironmentId,
        gen: &GenerationId,
        artifact: &ContentDigest,
        strategy: &DeploymentStrategy,
        requested_by: &PrincipalId,
    ) -> ContentDigest {
        let serialized = format!(
            "{}:{}:{}:{}:{}:{:?}:{}",
            id, app, env, gen, artifact, strategy, requested_by
        );
        ContentDigest::of_bytes(serialized.as_bytes())
    }
}
