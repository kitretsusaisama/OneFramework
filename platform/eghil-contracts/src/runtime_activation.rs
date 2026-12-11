//! Durable runtime activation authority contracts.
//!
//! The database-backed authority is the single durable source of truth for the
//! desired generation. A serving process may project this state into its local
//! immutable snapshot/handler registry, but it must never promote a local pointer
//! without a matching committed authority record.

use eghil_foundation::{futures::BoxFuture, AppError};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Immutable runtime identity. `sha256` is lowercase hexadecimal over the
/// canonical signed generation manifest, not merely the route/config snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeGenerationRef {
    pub generation: u64,
    pub sha256: String,
}

impl RuntimeGenerationRef {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.generation == 0 {
            return Err(AppError::validation("runtime generation zero is reserved"));
        }
        if self.sha256.len() != 64
            || !self
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(AppError::validation(
                "runtime generation digest must be 64 lowercase hexadecimal characters",
            ));
        }
        Ok(())
    }
}

/// A candidate activation intent submitted by a fenced controller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeActivationIntent {
    /// Stable cluster/service authority namespace, not a tenant- or client-supplied value.
    pub authority_key: String,
    /// Idempotency identity for this activation attempt.
    pub activation_id: Uuid,
    /// Monotonic epoch issued by the shared fencing authority.
    pub fencing_epoch: u64,
    /// Exact immutable artifact identity being activated.
    pub target: RuntimeGenerationRef,
    /// Compare-and-swap precondition. `None` means the authority has no active generation.
    pub expected_active: Option<RuntimeGenerationRef>,
}

impl RuntimeActivationIntent {
    pub fn validate(&self) -> Result<(), AppError> {
        validate_authority_key(&self.authority_key)?;
        if self.activation_id.is_nil() {
            return Err(AppError::validation("activation id must not be nil"));
        }
        if self.fencing_epoch == 0 {
            return Err(AppError::validation(
                "activation fencing epoch must be greater than zero",
            ));
        }
        self.target.validate()?;
        if let Some(expected) = &self.expected_active {
            expected.validate()?;
            if self.target.generation <= expected.generation {
                return Err(AppError::validation(
                    "runtime activation generation sequence must strictly increase; rollback must publish a new generation identity",
                ));
            }
        }
        Ok(())
    }
}

/// Durable projection of one authority key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeActivationStatus {
    Empty,
    Prepared,
    Active,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeActivationState {
    pub authority_key: String,
    pub event_sequence: u64,
    /// Highest generation number ever reserved by a prepare attempt, including rejected attempts.
    /// Prevents reuse of a sequence with different immutable content.
    pub highest_generation: u64,
    pub fencing_epoch: u64,
    pub active: Option<RuntimeGenerationRef>,
    pub active_activation_id: Option<Uuid>,
    pub pending: Option<RuntimeActivationIntent>,
    pub status: RuntimeActivationStatus,
}

pub fn validate_authority_key(value: &str) -> Result<(), AppError> {
    if value.trim().is_empty()
        || value.len() > 160
        || !value.is_ascii()
        || value.bytes().any(|byte| byte.is_ascii_control())
    {
        return Err(AppError::validation(
            "runtime activation authority key must be 1..160 printable ASCII bytes",
        ));
    }
    Ok(())
}

/// Transactional, shared activation authority. Implementations must perform
/// the fence validation, compare-and-swap, head update, and immutable event
/// append in one database transaction. Returning an error from `commit` does
/// not prove that COMMIT failed; callers must `read` and compare
/// `active_activation_id` before retrying or publishing traffic.
pub trait RuntimeActivationAuthority: Send + Sync {
    fn read<'a>(
        &'a self,
        authority_key: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeActivationState>, AppError>>;

    /// Persist a prepared intent without changing the active generation.
    /// Repeating the exact same activation id + payload is idempotent.
    fn prepare<'a>(
        &'a self,
        intent: RuntimeActivationIntent,
    ) -> BoxFuture<'a, Result<RuntimeActivationState, AppError>>;

    /// Atomically make the exact prepared target authoritative. Repeating a
    /// successful commit for the same activation id is idempotent.
    fn commit<'a>(
        &'a self,
        authority_key: &'a str,
        activation_id: Uuid,
        fencing_epoch: u64,
    ) -> BoxFuture<'a, Result<RuntimeActivationState, AppError>>;

    /// Reject the exact pending activation while the same fencing epoch is live.
    fn reject<'a>(
        &'a self,
        authority_key: &'a str,
        activation_id: Uuid,
        fencing_epoch: u64,
        reason_code: &'a str,
    ) -> BoxFuture<'a, Result<RuntimeActivationState, AppError>>;

    /// A newer fenced leader may abandon an older leader's uncommitted intent.
    /// This operation is valid only when the current token epoch is strictly
    /// greater than the pending intent's epoch. It never changes the active pointer.
    fn abandon_stale<'a>(
        &'a self,
        authority_key: &'a str,
        activation_id: Uuid,
        fencing_epoch: u64,
    ) -> BoxFuture<'a, Result<RuntimeActivationState, AppError>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn generation(number: u64, digest: char) -> RuntimeGenerationRef {
        RuntimeGenerationRef {
            generation: number,
            sha256: digest.to_string().repeat(64),
        }
    }

    #[test]
    fn intent_requires_monotonic_generation_even_for_rollback_payloads() {
        let current = generation(12, 'a');
        let same_sequence_new_digest = RuntimeActivationIntent {
            authority_key: "prod-cluster".into(),
            activation_id: Uuid::new_v4(),
            fencing_epoch: 4,
            target: generation(12, 'b'),
            expected_active: Some(current.clone()),
        };
        assert!(same_sequence_new_digest.validate().is_err());

        let lower_sequence_rollback = RuntimeActivationIntent {
            authority_key: "prod-cluster".into(),
            activation_id: Uuid::new_v4(),
            fencing_epoch: 4,
            target: generation(11, 'c'),
            expected_active: Some(current),
        };
        assert!(lower_sequence_rollback.validate().is_err());

        let new_sequence_old_artifact = RuntimeActivationIntent {
            authority_key: "prod-cluster".into(),
            activation_id: Uuid::new_v4(),
            fencing_epoch: 4,
            target: generation(13, 'a'),
            expected_active: Some(generation(12, 'b')),
        };
        assert!(new_sequence_old_artifact.validate().is_ok());
    }

    #[test]
    fn generation_digest_must_be_canonical_lowercase_sha256_hex() {
        assert!(generation(1, 'a').validate().is_ok());
        let mut uppercase = generation(1, 'A');
        assert!(uppercase.validate().is_err());
        uppercase.sha256 = "0".repeat(63);
        assert!(uppercase.validate().is_err());
    }
}
