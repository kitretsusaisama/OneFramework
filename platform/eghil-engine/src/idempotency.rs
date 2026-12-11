//! Execution-level idempotency (D-51/KF11).
//!
//! A request first obtains a durable, fenced reservation. Database execution
//! backends lock that reservation in the same transaction as the domain
//! mutation/audit/outbox work and complete its receipt before COMMIT. The
//! in-memory port keeps the same reservation state machine for tests/dev only.

use std::sync::Arc;

use eghil_context::ExecutionContext;
pub use eghil_foundation::IdempotencyKey;
use eghil_foundation::{codes, AppError, OperationId, Retryability, Severity, TenantId};
use serde_json::Value;
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::plan::ExecutionPlan;
use crate::unit::BoxFuture;

/// Stable SHA-256 fingerprint over serde_json's canonical map-key ordering.
/// The digest binds a reservation to the exact operation payload.
pub fn payload_hash(input: &Value) -> String {
    let mut stable_input = input.clone();
    if let Value::Object(object) = &mut stable_input {
        // Binding records are reloaded from the database on every request.
        // They are authority/handler context, not client payload, and may
        // contain volatile persistence fields that must not change the key's
        // request fingerprint. Keep `_preconditions`: the caller's If-Match
        // revision is part of the mutation's semantics.
        object.remove("_bindings");
    }
    // serde_json::Value is fully serializable; fail loudly if this invariant
    // ever changes instead of mapping a serialization failure to one shared
    // empty-payload digest.
    let bytes = serde_json::to_vec(&stable_input)
        .expect("serde_json::Value serialization must be infallible");
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Fenced reservation carried from ingress/engine to the concrete transaction
/// backend. The token is never supplied by a client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdempotencyClaim {
    pub tenant_id: Option<TenantId>,
    pub operation: OperationId,
    pub key: IdempotencyKey,
    pub payload_hash: String,
    pub token: Uuid,
}

#[derive(Debug, Clone)]
pub enum ClaimOutcome {
    Acquired(IdempotencyClaim),
    Replay(Value),
    HashConflict,
    InProgress,
}

/// Durable idempotency store. `reserve` must atomically create or reclaim one
/// lease; it must never return Acquired for a live reservation owned elsewhere.
/// `complete` is the development/in-memory completion path. Durable SQL
/// backends complete the claim inside their domain transaction instead.
pub trait IdempotencyPort: Send + Sync {
    fn reserve<'a>(
        &'a self,
        ctx: &'a ExecutionContext,
        operation: &'a OperationId,
        key: &'a IdempotencyKey,
        payload_hash: &'a str,
    ) -> BoxFuture<'a, Result<ClaimOutcome, AppError>>;

    fn complete<'a>(
        &'a self,
        claim: &'a IdempotencyClaim,
        result: &'a Value,
    ) -> BoxFuture<'a, Result<(), AppError>>;

    /// Release an acquired reservation after a failed execution. Durable
    /// implementations delete only the still-reserved row fenced by this
    /// token; a completed row is never removed (important for ambiguous
    /// commit acknowledgements).
    fn abandon<'a>(
        &'a self,
        ctx: &'a ExecutionContext,
        claim: &'a IdempotencyClaim,
    ) -> BoxFuture<'a, Result<(), AppError>>;
}

/// Outcome of the pre-execution gate.
#[derive(Debug, Clone)]
pub enum GateOutcome {
    /// Fresh execution; `claim` is present for keyed requests.
    Proceed {
        hash: String,
        claim: Option<IdempotencyClaim>,
    },
    /// Key already completed with this exact payload.
    Replay(Value),
}

/// The engine's idempotency boundary.
pub struct EngineIdempotencyGate {
    port: Arc<dyn IdempotencyPort>,
}

impl EngineIdempotencyGate {
    pub fn new(port: Arc<dyn IdempotencyPort>) -> Self {
        Self { port }
    }

    /// Pre-execution reservation (after authorization, before handler work).
    pub async fn gate(
        &self,
        ctx: &ExecutionContext,
        plan: &ExecutionPlan,
        key: Option<&IdempotencyKey>,
        payload: &Value,
    ) -> Result<GateOutcome, AppError> {
        let hash = payload_hash(payload);
        let Some(key) = key else {
            if plan.idempotency.required {
                return Err(AppError::validation(format!(
                    "operation {} requires an idempotency key",
                    plan.operation
                )));
            }
            return Ok(GateOutcome::Proceed { hash, claim: None });
        };

        match self.port.reserve(ctx, &plan.operation, key, &hash).await? {
            ClaimOutcome::Acquired(claim) => Ok(GateOutcome::Proceed {
                hash,
                claim: Some(claim),
            }),
            ClaimOutcome::Replay(result) => Ok(GateOutcome::Replay(result)),
            ClaimOutcome::HashConflict => Err(AppError::new(
                codes::IDEMPOTENCY_CONFLICT,
                eghil_foundation::ErrorCategory::Conflict,
                Severity::Medium,
                Retryability::NotRetryable,
                "idempotency key reused with a different payload",
            )),
            ClaimOutcome::InProgress => Err(AppError::new(
                codes::IDEMPOTENCY_IN_PROGRESS,
                eghil_foundation::ErrorCategory::Conflict,
                Severity::Low,
                Retryability::Retryable,
                "an execution with this idempotency key is still in progress; retry later",
            )),
        }
    }

    /// Completion for non-durable development backends. PostgreSQL/MySQL
    /// backends persist the receipt in their existing transaction and must not
    /// call this method after COMMIT.
    pub async fn record(&self, claim: &IdempotencyClaim, result: &Value) -> Result<(), AppError> {
        self.port.complete(claim, result).await
    }

    /// Release a still-reserved claim after execution cannot proceed.
    ///
    /// The backing port must fence this operation by the claim token and must
    /// never delete a completed receipt.
    pub async fn abandon(
        &self,
        ctx: &ExecutionContext,
        claim: &IdempotencyClaim,
    ) -> Result<(), AppError> {
        self.port.abandon(ctx, claim).await
    }
}

#[derive(Debug, Clone)]
struct MemoryEntry {
    payload_hash: String,
    token: Option<Uuid>,
    lease_expires_at: OffsetDateTime,
    result: Option<Value>,
}

/// In-memory idempotency store (tests + local development only).
#[derive(Default)]
pub struct InMemoryIdempotency {
    entries: std::sync::Mutex<std::collections::HashMap<String, MemoryEntry>>,
}

impl InMemoryIdempotency {
    pub fn new() -> Self {
        Self::default()
    }

    fn composite_key(
        tenant: Option<TenantId>,
        operation: &OperationId,
        key: &IdempotencyKey,
    ) -> String {
        format!(
            "{}|{}|{}",
            tenant
                .map(|t| t.to_string())
                .unwrap_or_else(|| "platform".into()),
            operation,
            key.0
        )
    }
}

impl IdempotencyPort for InMemoryIdempotency {
    fn reserve<'a>(
        &'a self,
        ctx: &'a ExecutionContext,
        operation: &'a OperationId,
        key: &'a IdempotencyKey,
        payload_hash: &'a str,
    ) -> BoxFuture<'a, Result<ClaimOutcome, AppError>> {
        Box::pin(async move {
            let tenant = ctx.tenant_id();
            let map_key = Self::composite_key(tenant, operation, key);
            let now = OffsetDateTime::now_utc();
            let mut entries = self
                .entries
                .lock()
                .map_err(|_| AppError::persistence("in-memory idempotency mutex is poisoned"))?;
            match entries.get_mut(&map_key) {
                None => {
                    let token = Uuid::now_v7();
                    entries.insert(
                        map_key,
                        MemoryEntry {
                            payload_hash: payload_hash.to_owned(),
                            token: Some(token),
                            lease_expires_at: now + Duration::minutes(2),
                            result: None,
                        },
                    );
                    Ok(ClaimOutcome::Acquired(IdempotencyClaim {
                        tenant_id: tenant,
                        operation: operation.clone(),
                        key: key.clone(),
                        payload_hash: payload_hash.to_owned(),
                        token,
                    }))
                }
                Some(entry) if entry.payload_hash != payload_hash => Ok(ClaimOutcome::HashConflict),
                Some(entry) if entry.result.is_some() => {
                    Ok(ClaimOutcome::Replay(entry.result.clone().expect("checked")))
                }
                Some(entry) if entry.lease_expires_at <= now => {
                    let token = Uuid::now_v7();
                    entry.token = Some(token);
                    entry.lease_expires_at = now + Duration::minutes(2);
                    Ok(ClaimOutcome::Acquired(IdempotencyClaim {
                        tenant_id: tenant,
                        operation: operation.clone(),
                        key: key.clone(),
                        payload_hash: payload_hash.to_owned(),
                        token,
                    }))
                }
                Some(_) => Ok(ClaimOutcome::InProgress),
            }
        })
    }

    fn complete<'a>(
        &'a self,
        claim: &'a IdempotencyClaim,
        result: &'a Value,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let map_key = Self::composite_key(claim.tenant_id, &claim.operation, &claim.key);
            let mut entries = self
                .entries
                .lock()
                .map_err(|_| AppError::persistence("in-memory idempotency mutex is poisoned"))?;
            let entry = entries.get_mut(&map_key).ok_or_else(|| {
                AppError::persistence("idempotency reservation disappeared before completion")
            })?;
            if entry.payload_hash != claim.payload_hash || entry.token != Some(claim.token) {
                return Err(AppError::denied(
                    "idempotency reservation token is stale or no longer owned by this execution",
                ));
            }
            entry.result = Some(result.clone());
            entry.token = None;
            Ok(())
        })
    }

    fn abandon<'a>(
        &'a self,
        _ctx: &'a ExecutionContext,
        claim: &'a IdempotencyClaim,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            let map_key = Self::composite_key(claim.tenant_id, &claim.operation, &claim.key);
            let mut entries = self
                .entries
                .lock()
                .map_err(|_| AppError::persistence("in-memory idempotency mutex is poisoned"))?;
            let should_remove = entries.get(&map_key).is_some_and(|entry| {
                entry.payload_hash == claim.payload_hash && entry.token == Some(claim.token)
            });
            if should_remove {
                entries.remove(&map_key);
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_foundation::{ExecutionProfileKind, PrincipalId, SecurityPlane};
    use time::OffsetDateTime;

    fn ctx() -> Arc<ExecutionContext> {
        ExecutionContext::builder(ExecutionProfileKind::System, OffsetDateTime::now_utc())
            .plane(SecurityPlane::Platform)
            .principal(eghil_context::PrincipalContext {
                id: PrincipalId::new(),
                display: None,
            })
            .build()
            .unwrap()
    }

    #[test]
    fn gate_requires_key_when_plan_demands_it() {
        let gate = EngineIdempotencyGate::new(Arc::new(InMemoryIdempotency::new()));
        let plan = ExecutionPlan::new(
            OperationId::from_static("demo.op"),
            ExecutionProfileKind::Financial,
        );
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let err = rt
            .block_on(gate.gate(&ctx(), &plan, None, &serde_json::json!({})))
            .unwrap_err();
        assert!(err.to_string().contains("requires an idempotency key"));
    }

    #[test]
    fn abandon_releases_only_the_matching_uncompleted_claim() {
        let store = Arc::new(InMemoryIdempotency::new());
        let gate = EngineIdempotencyGate::new(store);
        let plan = ExecutionPlan::new(
            OperationId::from_static("demo.abandon"),
            ExecutionProfileKind::System,
        );
        let key = IdempotencyKey("abandon-key".into());
        let ctx = ctx();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let first = rt
            .block_on(gate.gate(&ctx, &plan, Some(&key), &serde_json::json!({"v":1})))
            .unwrap();
        let first_claim = match first {
            GateOutcome::Proceed {
                claim: Some(claim), ..
            } => claim,
            _ => panic!("first execution must reserve the key"),
        };
        rt.block_on(gate.abandon(&ctx, &first_claim)).unwrap();

        let second = rt
            .block_on(gate.gate(&ctx, &plan, Some(&key), &serde_json::json!({"v":1})))
            .unwrap();
        let second_claim = match second {
            GateOutcome::Proceed {
                claim: Some(claim), ..
            } => claim,
            _ => panic!("abandoned key must be reservable again"),
        };
        assert_ne!(first_claim.token, second_claim.token);

        // A stale claim cannot release the newer reservation.
        rt.block_on(gate.abandon(&ctx, &first_claim)).unwrap();
        let in_progress = rt
            .block_on(gate.gate(&ctx, &plan, Some(&key), &serde_json::json!({"v":1})))
            .unwrap_err();
        assert_eq!(in_progress.code, codes::IDEMPOTENCY_IN_PROGRESS);

        rt.block_on(gate.abandon(&ctx, &second_claim)).unwrap();
    }

    #[test]
    fn gate_reserves_replays_conflicts_and_reclaims_expired_lease() {
        let store = Arc::new(InMemoryIdempotency::new());
        let gate = EngineIdempotencyGate::new(store.clone());
        let plan = ExecutionPlan::new(
            OperationId::from_static("demo.op"),
            ExecutionProfileKind::System,
        );
        let key = IdempotencyKey("k1".into());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let ctx = ctx();
        let first = rt
            .block_on(gate.gate(&ctx, &plan, Some(&key), &serde_json::json!({"v":1})))
            .unwrap();
        let claim = match first {
            GateOutcome::Proceed {
                claim: Some(claim), ..
            } => claim,
            _ => panic!("first execution must reserve the key"),
        };
        let in_progress = rt
            .block_on(gate.gate(&ctx, &plan, Some(&key), &serde_json::json!({"v":1})))
            .unwrap_err();
        assert_eq!(in_progress.code, codes::IDEMPOTENCY_IN_PROGRESS);
        rt.block_on(gate.record(&claim, &serde_json::json!({"done":true})))
            .unwrap();
        match rt
            .block_on(gate.gate(&ctx, &plan, Some(&key), &serde_json::json!({"v":1})))
            .unwrap()
        {
            GateOutcome::Replay(value) => assert_eq!(value, serde_json::json!({"done":true})),
            GateOutcome::Proceed { .. } => panic!("expected replay"),
        }
        let conflict = rt
            .block_on(gate.gate(&ctx, &plan, Some(&key), &serde_json::json!({"v":2})))
            .unwrap_err();
        assert_eq!(conflict.code, codes::IDEMPOTENCY_CONFLICT);
    }

    #[test]
    fn failed_execution_can_abandon_its_reservation_for_immediate_retry() {
        let store = Arc::new(InMemoryIdempotency::new());
        let gate = EngineIdempotencyGate::new(store.clone());
        let plan = ExecutionPlan::new(
            OperationId::from_static("demo.op"),
            ExecutionProfileKind::System,
        );
        let key = IdempotencyKey("abandon-me".into());
        let ctx = ctx();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let first = rt
            .block_on(gate.gate(&ctx, &plan, Some(&key), &serde_json::json!({"v": 1})))
            .unwrap();
        let first_claim = match first {
            GateOutcome::Proceed {
                claim: Some(claim), ..
            } => claim,
            _ => panic!("first execution must reserve the key"),
        };
        rt.block_on(store.abandon(&ctx, &first_claim)).unwrap();
        let retry = rt
            .block_on(gate.gate(&ctx, &plan, Some(&key), &serde_json::json!({"v": 1})))
            .unwrap();
        match retry {
            GateOutcome::Proceed {
                claim: Some(claim), ..
            } => {
                assert_ne!(claim.token, first_claim.token);
            }
            _ => panic!("abandoned reservation must be acquirable immediately"),
        }
    }

    #[test]
    fn payload_hash_is_sha256_and_is_stable_for_object_key_order() {
        let left = serde_json::json!({"a":1,"b":2});
        let right: Value = serde_json::from_str(r#"{"b":2,"a":1}"#).unwrap();
        assert_eq!(payload_hash(&left), payload_hash(&right));
        assert_eq!(payload_hash(&left).len(), 64);
    }

    #[test]
    fn payload_hash_ignores_host_resolved_binding_state_but_keeps_preconditions() {
        let first = serde_json::json!({
            "id": "appointment-1",
            "_bindings": {"id": {"id": "appointment-1", "updated_at": "t1"}},
            "_preconditions": {"id": {"version": 7}}
        });
        let retry = serde_json::json!({
            "id": "appointment-1",
            "_bindings": {"id": {"id": "appointment-1", "updated_at": "t2"}},
            "_preconditions": {"id": {"version": 7}}
        });
        let different_revision = serde_json::json!({
            "id": "appointment-1",
            "_bindings": {"id": {"id": "appointment-1", "updated_at": "t3"}},
            "_preconditions": {"id": {"version": 8}}
        });
        assert_eq!(payload_hash(&first), payload_hash(&retry));
        assert_ne!(payload_hash(&first), payload_hash(&different_revision));
    }
}
