//! Atomic credential-generation metadata and revocation-aware opaque leases.
//!
//! Secret bytes are supplied by SecretProvider. A candidate must be fetched,
//! validated and prepared before `rotate` activates it. Every operation using
//! an existing lease must check it at use time so expiry/revocation is not only
//! a registry-query convention.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use eghil_foundation::AppError;

const MAX_OVERLAP_MS: u64 = 86_400_000;
const MAX_PREVIOUS_GENERATIONS: usize = 2;

struct GenerationControl {
    revoked: AtomicBool,
    valid_until_epoch_ms: AtomicU64,
}

impl GenerationControl {
    fn allows(&self, now_epoch_ms: u64, expires_at_epoch_ms: u64) -> bool {
        !self.revoked.load(Ordering::Acquire)
            && now_epoch_ms < expires_at_epoch_ms
            && now_epoch_ms < self.valid_until_epoch_ms.load(Ordering::Acquire)
    }
}

struct CredentialGeneration<T> {
    generation: u64,
    version: String,
    expires_at_epoch_ms: u64,
    value: Arc<T>,
    control: Arc<GenerationControl>,
}

/// A handle intentionally omits the value from Debug and checks revocation at use time.
pub struct CredentialLease<T> {
    generation: u64,
    version: String,
    expires_at_epoch_ms: u64,
    value: Arc<T>,
    control: Arc<GenerationControl>,
}

impl<T> CredentialLease<T> {
    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn expires_at_epoch_ms(&self) -> u64 {
        self.expires_at_epoch_ms
    }

    /// Exposes credential material only while this generation is valid.
    /// The callback is synchronous: do not return borrowed bytes or retain a raw pointer.
    pub fn with_value<R>(
        &self,
        now_epoch_ms: u64,
        use_value: impl FnOnce(&T) -> R,
    ) -> Result<R, AppError> {
        if !self.control.allows(now_epoch_ms, self.expires_at_epoch_ms) {
            return Err(AppError::denied("credential lease is expired or revoked"));
        }
        Ok(use_value(&self.value))
    }
}

impl<T> fmt::Debug for CredentialLease<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CredentialLease")
            .field("generation", &self.generation)
            .field("version", &self.version)
            .field("expires_at_epoch_ms", &self.expires_at_epoch_ms)
            .field("value", &"[REDACTED]")
            .finish()
    }
}

struct RotationState<T> {
    active: Option<CredentialGeneration<T>>,
    previous: BTreeMap<u64, (CredentialGeneration<T>, u64)>,
    revoked: BTreeSet<u64>,
}

pub struct CredentialGenerationRegistry<T> {
    state: RwLock<RotationState<T>>,
}

impl<T> Drop for CredentialGenerationRegistry<T> {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap_or_else(|p| p.into_inner());
        if let Some(active) = state.active.as_ref() {
            active.control.revoked.store(true, Ordering::Release);
        }
        for (generation, (previous, _)) in &state.previous {
            previous.control.revoked.store(true, Ordering::Release);
            state.revoked.insert(*generation);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RotationReceipt {
    pub previous_generation: Option<u64>,
    pub active_generation: u64,
    pub previous_valid_until_epoch_ms: Option<u64>,
}

impl<T> CredentialGenerationRegistry<T> {
    pub fn new(
        generation: u64,
        version: impl Into<String>,
        expires_at_epoch_ms: u64,
        value: T,
    ) -> Result<Self, AppError> {
        let version = version.into();
        if generation == 0
            || version.trim().is_empty()
            || version.len() > 128
            || expires_at_epoch_ms == 0
        {
            return Err(AppError::validation(
                "invalid initial credential generation metadata",
            ));
        }
        Ok(Self {
            state: RwLock::new(RotationState {
                active: Some(CredentialGeneration {
                    generation,
                    version,
                    expires_at_epoch_ms,
                    value: Arc::new(value),
                    control: Arc::new(GenerationControl {
                        revoked: AtomicBool::new(false),
                        valid_until_epoch_ms: AtomicU64::new(expires_at_epoch_ms),
                    }),
                }),
                previous: BTreeMap::new(),
                revoked: BTreeSet::new(),
            }),
        })
    }

    pub fn current(&self, now_epoch_ms: u64) -> Result<CredentialLease<T>, AppError> {
        let state = self.state.read().unwrap_or_else(|p| p.into_inner());
        let active = state
            .active
            .as_ref()
            .ok_or_else(|| AppError::denied("active credential has been revoked"))?;
        if !active
            .control
            .allows(now_epoch_ms, active.expires_at_epoch_ms)
            || state.revoked.contains(&active.generation)
        {
            return Err(AppError::denied("active credential is revoked or expired"));
        }
        Ok(CredentialLease {
            generation: active.generation,
            version: active.version.clone(),
            expires_at_epoch_ms: active.expires_at_epoch_ms,
            value: Arc::clone(&active.value),
            control: Arc::clone(&active.control),
        })
    }

    /// Validates a newly fetched provider credential before atomically activating it.
    /// The callback must verify that a real provider connection can authenticate; it is
    /// bounded by `validation_timeout` and runs before any registry state is changed.
    ///
    /// Nine parameters is the rotation contract: the new generation, its version,
    /// its expiry, the caller's clock, the validator and its timeout, plus the
    /// audit identity. Folding them into a struct would add a type whose only job
    /// is to be a parameter list for a call made once per rotation.
    #[allow(clippy::too_many_arguments)]
    pub async fn prepare_and_rotate<F, Fut>(
        &self,
        generation: u64,
        version: impl Into<String>,
        expires_at_epoch_ms: u64,
        now_epoch_ms: u64,
        overlap_ms: u64,
        validation_timeout: std::time::Duration,
        value: T,
        validate_ready: F,
    ) -> Result<RotationReceipt, AppError>
    where
        F: FnOnce(Arc<T>) -> Fut,
        Fut: Future<Output = Result<(), AppError>>,
    {
        if validation_timeout.is_zero() || validation_timeout > std::time::Duration::from_secs(300)
        {
            return Err(AppError::validation(
                "credential readiness validation timeout is out of bounds",
            ));
        }
        let version = version.into();
        if generation == 0
            || version.trim().is_empty()
            || version.len() > 128
            || expires_at_epoch_ms <= now_epoch_ms
            || overlap_ms > MAX_OVERLAP_MS
        {
            return Err(AppError::validation(
                "invalid candidate credential metadata or overlap",
            ));
        }
        {
            let state = self.state.read().unwrap_or_else(|p| p.into_inner());
            let current_generation = state
                .active
                .as_ref()
                .map(|item| item.generation)
                .unwrap_or(0);
            let version_in_use = state.active.as_ref().map(|item| item.version.as_str())
                == Some(version.as_str())
                || state
                    .previous
                    .values()
                    .any(|(item, _)| item.version == version);
            if generation <= current_generation || state.revoked.contains(&generation) {
                return Err(AppError::conflict(
                    "credential generation must increase monotonically",
                ));
            }
            if version_in_use {
                return Err(AppError::conflict(
                    "credential version is already active or in overlap",
                ));
            }
        }
        let prepared = Arc::new(value);
        match tokio::time::timeout(validation_timeout, validate_ready(Arc::clone(&prepared))).await
        {
            Ok(Ok(())) => {}
            Ok(Err(error)) => return Err(error),
            Err(_) => return Err(AppError::timeout()),
        }
        self.activate(
            generation,
            version,
            expires_at_epoch_ms,
            now_epoch_ms,
            overlap_ms,
            prepared,
        )
    }

    /// Existing leases are bounded by the overlap window and invalidated immediately on revoke.
    fn activate(
        &self,
        generation: u64,
        version: impl Into<String>,
        expires_at_epoch_ms: u64,
        now_epoch_ms: u64,
        overlap_ms: u64,
        value: Arc<T>,
    ) -> Result<RotationReceipt, AppError> {
        let version = version.into();
        if generation == 0
            || version.trim().is_empty()
            || version.len() > 128
            || expires_at_epoch_ms <= now_epoch_ms
            || overlap_ms > MAX_OVERLAP_MS
        {
            return Err(AppError::validation(
                "invalid candidate credential metadata or overlap",
            ));
        }
        let mut state = self.state.write().unwrap_or_else(|p| p.into_inner());
        let current_generation = state
            .active
            .as_ref()
            .map(|item| item.generation)
            .unwrap_or(0);
        if generation <= current_generation || state.revoked.contains(&generation) {
            return Err(AppError::conflict(
                "credential generation must increase monotonically",
            ));
        }
        let version_in_use = state.active.as_ref().map(|item| item.version.as_str())
            == Some(version.as_str())
            || state
                .previous
                .values()
                .any(|(item, _)| item.version == version);
        if version_in_use {
            return Err(AppError::conflict(
                "credential version is already active or in overlap",
            ));
        }
        let previous_valid_until_epoch_ms = state.active.as_ref().map(|item| {
            now_epoch_ms
                .saturating_add(overlap_ms)
                .min(item.expires_at_epoch_ms)
        });
        let previous_generation = state.active.as_ref().map(|item| item.generation);
        if let Some(previous) = state.active.take() {
            let until = previous_valid_until_epoch_ms.unwrap_or(now_epoch_ms);
            previous
                .control
                .valid_until_epoch_ms
                .store(until, Ordering::Release);
            state
                .previous
                .insert(previous.generation, (previous, until));
        }
        let control = Arc::new(GenerationControl {
            revoked: AtomicBool::new(false),
            valid_until_epoch_ms: AtomicU64::new(expires_at_epoch_ms),
        });
        state.active = Some(CredentialGeneration {
            generation,
            version,
            expires_at_epoch_ms,
            value,
            control,
        });
        while state.previous.len() > MAX_PREVIOUS_GENERATIONS {
            if let Some(oldest) = state.previous.keys().next().copied() {
                if let Some((expired, _)) = state.previous.remove(&oldest) {
                    expired.control.revoked.store(true, Ordering::Release);
                    state.revoked.insert(oldest);
                }
            }
        }
        Ok(RotationReceipt {
            previous_generation,
            active_generation: generation,
            previous_valid_until_epoch_ms,
        })
    }

    /// A generation is accepted only while its overlap, expiry and revocation gates permit it.
    pub fn permits_generation(&self, generation: u64, now_epoch_ms: u64) -> bool {
        let state = self.state.read().unwrap_or_else(|p| p.into_inner());
        if state.revoked.contains(&generation) {
            return false;
        }
        if let Some(active) = state.active.as_ref() {
            if active.generation == generation {
                return active
                    .control
                    .allows(now_epoch_ms, active.expires_at_epoch_ms);
            }
        }
        state
            .previous
            .get(&generation)
            .map(|(previous, valid_until)| {
                now_epoch_ms < *valid_until
                    && previous
                        .control
                        .allows(now_epoch_ms, previous.expires_at_epoch_ms)
            })
            .unwrap_or(false)
    }

    pub fn revoke(&self, generation: u64) -> Result<(), AppError> {
        let mut state = self.state.write().unwrap_or_else(|p| p.into_inner());
        let mut found = false;
        if state.active.as_ref().map(|item| item.generation) == Some(generation) {
            if let Some(active) = state.active.take() {
                active.control.revoked.store(true, Ordering::Release);
                found = true;
            }
        }
        if let Some((previous, _)) = state.previous.remove(&generation) {
            previous.control.revoked.store(true, Ordering::Release);
            found = true;
        }
        if !found {
            return Err(AppError::not_found("credential generation"));
        }
        state.revoked.insert(generation);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rotation_is_monotonic_and_old_generation_expires_after_overlap() {
        let registry =
            CredentialGenerationRegistry::new(1, "v1", 10_000, "CANARY_SECRET_V1").unwrap();
        let old_lease = registry.current(500).unwrap();
        let receipt = registry
            .prepare_and_rotate(
                2,
                "v2",
                20_000,
                1_000,
                500,
                std::time::Duration::from_secs(1),
                "CANARY_SECRET_V2",
                |_| async { Ok(()) },
            )
            .await
            .unwrap();
        assert_eq!(receipt.previous_generation, Some(1));
        assert!(registry.permits_generation(1, 1_499));
        assert!(!registry.permits_generation(1, 1_500));
        assert!(old_lease.with_value(1_499, |v| *v).is_ok());
        assert!(old_lease.with_value(1_500, |v| *v).is_err());
        assert!(registry.permits_generation(2, 1_500));
        assert!(registry
            .prepare_and_rotate(
                2,
                "v3",
                30_000,
                2_000,
                0,
                std::time::Duration::from_secs(1),
                "v3",
                |_| async { Ok(()) },
            )
            .await
            .is_err());
    }

    #[test]
    fn revoked_generation_invalidates_already_issued_leases() {
        let registry =
            CredentialGenerationRegistry::new(1, "v1", 10_000, "CANARY_SECRET_V1").unwrap();
        let lease = registry.current(1_000).unwrap();
        registry.revoke(1).unwrap();
        assert!(registry.current(1_000).is_err());
        assert!(!registry.permits_generation(1, 1_000));
        assert!(lease.with_value(1_000, |v| *v).is_err());
    }

    #[test]
    fn credential_diagnostic_handles_redact_material() {
        let registry =
            CredentialGenerationRegistry::new(1, "v1", 10_000, "CANARY_SECRET_V1").unwrap();
        let lease = registry.current(1_000).unwrap();
        let rendered = format!("{lease:?}");
        assert!(!rendered.contains("CANARY_SECRET_V1"));
        assert!(rendered.contains("[REDACTED]"));
        assert_eq!(lease.with_value(1_000, |v| *v).unwrap(), "CANARY_SECRET_V1");
    }

    #[tokio::test]
    async fn rejects_unbounded_overlap_and_reused_previous_version() {
        let registry = CredentialGenerationRegistry::new(1, "v1", 100_000_000, "v1-value").unwrap();
        let validate = |_| async { Ok(()) };
        assert!(registry
            .prepare_and_rotate(
                2,
                "v2",
                100_000_000,
                1_000,
                MAX_OVERLAP_MS + 1,
                std::time::Duration::from_secs(1),
                "v2-value",
                validate
            )
            .await
            .is_err());
        registry
            .prepare_and_rotate(
                2,
                "v2",
                100_000_000,
                1_000,
                10_000,
                std::time::Duration::from_secs(1),
                "v2-value",
                |_| async { Ok(()) },
            )
            .await
            .unwrap();
        assert!(registry
            .prepare_and_rotate(
                3,
                "v1",
                100_000_000,
                2_000,
                0,
                std::time::Duration::from_secs(1),
                "v1-again",
                |_| async { Ok(()) }
            )
            .await
            .is_err());
    }

    #[tokio::test]
    async fn failed_readiness_does_not_activate_candidate() {
        let registry = CredentialGenerationRegistry::new(1, "v1", 100_000, "v1-value").unwrap();
        let result = registry
            .prepare_and_rotate(
                2,
                "v2",
                100_000,
                1_000,
                0,
                std::time::Duration::from_secs(1),
                "v2-value",
                |_| async { Err(AppError::external("provider", "readiness failed")) },
            )
            .await;
        assert!(result.is_err());
        assert_eq!(registry.current(1_000).unwrap().generation(), 1);
    }
}
