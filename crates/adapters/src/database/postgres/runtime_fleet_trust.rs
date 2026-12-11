//! KF20 PostgreSQL host-trust policy and single-use attestation ledger.
use eghil_contracts::{
    RuntimeFleetAttestationChallenge, RuntimeFleetExpectedHostIdentityBinding,
    RuntimeFleetHostAttestationReceipt, RuntimeFleetTrustLedger, RuntimeFleetTrustPolicy,
    RuntimeProviderEvidenceReceipt,
};
use eghil_foundation::{futures::BoxFuture, AppError};
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

#[derive(Clone)]
pub struct PgRuntimeFleetTrustLedger {
    pool: PgPool,
}

impl PgRuntimeFleetTrustLedger {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
    fn err(context: &str, error: impl std::fmt::Display) -> AppError {
        AppError::persistence(format!("{context}: {error}"))
    }
    fn i64(value: u64, name: &str) -> Result<i64, AppError> {
        i64::try_from(value)
            .map_err(|_| AppError::validation(format!("KF20 {name} exceeds BIGINT")))
    }
    fn u64(value: i64, name: &str) -> Result<u64, AppError> {
        u64::try_from(value)
            .map_err(|_| AppError::persistence(format!("KF20 database {name} is negative")))
    }
    async fn platform(tx: &mut Transaction<'_, Postgres>) -> Result<(), AppError> {
        let role: String = sqlx::query_scalar("SELECT current_user")
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| Self::err("verify KF20 verifier role", e))?;
        if role != "eghil_trust_verifier" {
            return Err(AppError::denied(
                "KF20 trust ledger requires dedicated eghil_trust_verifier database role",
            ));
        }
        Ok(())
    }
    fn decode_policy(row: &sqlx::postgres::PgRow) -> Result<RuntimeFleetTrustPolicy, AppError> {
        let value = RuntimeFleetTrustPolicy {
            authority_key: row
                .try_get("authority_key")
                .map_err(|e| Self::err("decode KF20 policy authority", e))?,
            operation_id: row
                .try_get("operation_id")
                .map_err(|e| Self::err("decode KF20 policy operation", e))?,
            policy_epoch: Self::u64(
                row.try_get("policy_epoch")
                    .map_err(|e| Self::err("decode KF20 policy epoch", e))?,
                "policy epoch",
            )?,
            trust_root_sha256: row
                .try_get("trust_root_sha256")
                .map_err(|e| Self::err("decode KF20 trust root", e))?,
            identity_provider_root_sha256: row
                .try_get("identity_provider_root_sha256")
                .map_err(|e| Self::err("decode KF20 identity provider root", e))?,
            minimum_protocol_version: u32::try_from(
                row.try_get::<i32, _>("minimum_protocol_version")
                    .map_err(|e| Self::err("decode KF20 protocol floor", e))?,
            )
            .map_err(|_| AppError::persistence("negative KF20 protocol floor"))?,
            max_attestation_ttl_ms: Self::u64(
                row.try_get("max_attestation_ttl_ms")
                    .map_err(|e| Self::err("decode KF20 TTL", e))?,
                "TTL",
            )?,
            max_attestation_age_ms: Self::u64(
                row.try_get("max_attestation_age_ms")
                    .map_err(|e| Self::err("decode KF20 age", e))?,
                "age",
            )?,
            clock_skew_allowance_ms: Self::u64(
                row.try_get("clock_skew_allowance_ms")
                    .map_err(|e| Self::err("decode KF20 skew", e))?,
                "clock skew",
            )?,
            require_hardware_backed: row
                .try_get("require_hardware_backed")
                .map_err(|e| Self::err("decode KF20 hardware policy", e))?,
            allowed_identity_issuers: row
                .try_get("allowed_identity_issuers")
                .map_err(|e| Self::err("decode KF20 identity issuers", e))?,
            required_runtime_measurement_sha256: row
                .try_get("required_runtime_measurement_sha256")
                .map_err(|e| Self::err("decode KF20 measurement policy", e))?,
        };
        value.validate()?;
        Ok(value)
    }
    async fn verify_identity_history(
        tx: &mut Transaction<'_, Postgres>,
        binding: &RuntimeFleetExpectedHostIdentityBinding,
    ) -> Result<(), AppError> {
        let epoch = Self::i64(binding.identity_epoch, "identity epoch")?;
        let (count, first, last): (i64, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT COUNT(*),MIN(identity_epoch),MAX(identity_epoch) FROM eghil_runtime_fleet_expected_host_identity_events WHERE authority_key=$1 AND node_id=$2"
        ).bind(&binding.authority_key).bind(&binding.node_id).fetch_one(&mut **tx).await.map_err(|e| Self::err("verify KF20 identity event continuity", e))?;
        if count != epoch || first != Some(1) || last != Some(epoch) {
            return Err(AppError::persistence(
                "KF20 expected host identity history is incomplete or discontinuous",
            ));
        }
        let event: Option<(Uuid, String, String)> = sqlx::query_as(
            "SELECT operation_id,host_identity_issuer,host_identity_sha256 FROM eghil_runtime_fleet_expected_host_identity_events WHERE authority_key=$1 AND node_id=$2 AND identity_epoch=$3"
        ).bind(&binding.authority_key).bind(&binding.node_id).bind(epoch).fetch_optional(&mut **tx).await.map_err(|e| Self::err("read latest KF20 identity event", e))?;
        if event
            != Some((
                binding.operation_id,
                binding.host_identity_issuer.clone(),
                binding.host_identity_sha256.clone(),
            ))
        {
            return Err(AppError::persistence(
                "KF20 expected host identity projection differs from its immutable event",
            ));
        }
        Ok(())
    }
    async fn policy_tx(
        tx: &mut Transaction<'_, Postgres>,
        authority: &str,
        lock: bool,
    ) -> Result<Option<RuntimeFleetTrustPolicy>, AppError> {
        let q = if lock {
            "SELECT authority_key,policy_epoch,operation_id,trust_root_sha256,identity_provider_root_sha256,minimum_protocol_version,max_attestation_ttl_ms,max_attestation_age_ms,clock_skew_allowance_ms,require_hardware_backed,allowed_identity_issuers,required_runtime_measurement_sha256 FROM eghil_runtime_fleet_trust_policies WHERE authority_key=$1 FOR UPDATE"
        } else {
            "SELECT authority_key,policy_epoch,operation_id,trust_root_sha256,identity_provider_root_sha256,minimum_protocol_version,max_attestation_ttl_ms,max_attestation_age_ms,clock_skew_allowance_ms,require_hardware_backed,allowed_identity_issuers,required_runtime_measurement_sha256 FROM eghil_runtime_fleet_trust_policies WHERE authority_key=$1"
        };
        let Some(row) = sqlx::query(q)
            .bind(authority)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| Self::err("read KF20 trust policy", e))?
        else {
            return Ok(None);
        };
        let policy = Self::decode_policy(&row)?;
        let (count,first,last):(i64,Option<i64>,Option<i64>)=sqlx::query_as("SELECT COUNT(*),MIN(policy_epoch),MAX(policy_epoch) FROM eghil_runtime_fleet_trust_policy_events WHERE authority_key=$1")
            .bind(authority).fetch_one(&mut **tx).await.map_err(|e|Self::err("verify KF20 immutable policy event continuity",e))?;
        let expected = i64::try_from(policy.policy_epoch)
            .map_err(|_| AppError::persistence("KF20 policy epoch exceeds BIGINT"))?;
        if count != expected || first != Some(1) || last != Some(expected) {
            return Err(AppError::persistence(
                "KF20 trust policy event history is incomplete or discontinuous",
            ));
        }
        let latest:Option<(Uuid,String,String,serde_json::Value)>=sqlx::query_as("SELECT operation_id,trust_root_sha256,identity_provider_root_sha256,policy_json FROM eghil_runtime_fleet_trust_policy_events WHERE authority_key=$1 AND policy_epoch=$2")
            .bind(authority).bind(expected).fetch_optional(&mut **tx).await.map_err(|e|Self::err("read latest KF20 immutable policy event",e))?;
        let Some((operation_id, root_digest, provider_root_digest, event_json)) = latest else {
            return Err(AppError::persistence(
                "KF20 trust policy projection has no immutable event",
            ));
        };
        let event_policy: RuntimeFleetTrustPolicy = serde_json::from_value(event_json)
            .map_err(|_| AppError::persistence("KF20 immutable policy event JSON is malformed"))?;
        if operation_id != policy.operation_id
            || root_digest != policy.trust_root_sha256
            || provider_root_digest != policy.identity_provider_root_sha256
            || event_policy != policy
        {
            return Err(AppError::persistence(
                "KF20 trust policy projection differs from its latest immutable event",
            ));
        }
        Ok(Some(policy))
    }
    fn decode_receipt(
        r: &sqlx::postgres::PgRow,
    ) -> Result<RuntimeFleetHostAttestationReceipt, AppError> {
        let provider_fields = (
            r.try_get::<Option<String>, _>("provider_statement_sha256")
                .map_err(|e| Self::err("decode KF21 provider statement digest", e))?,
            r.try_get::<Option<Vec<u8>>, _>("provider_signed_statement")
                .map_err(|e| Self::err("decode KF21 provider statement", e))?,
            r.try_get::<Option<String>, _>("provider_signature_envelope_json")
                .map_err(|e| Self::err("decode KF21 provider signature", e))?,
            r.try_get::<Option<String>, _>("evidence_provider_id")
                .map_err(|e| Self::err("decode KF21 evidence provider", e))?,
            r.try_get::<Option<String>, _>("evidence_format")
                .map_err(|e| Self::err("decode KF21 evidence format", e))?,
            r.try_get::<Option<String>, _>("evidence_sha256")
                .map_err(|e| Self::err("decode KF21 evidence digest", e))?,
            r.try_get::<Option<String>, _>("evidence_verifier_id")
                .map_err(|e| Self::err("decode KF21 evidence verifier", e))?,
            r.try_get::<Option<String>, _>("evidence_verifier_version")
                .map_err(|e| Self::err("decode KF21 evidence verifier version", e))?,
        );
        let provider_evidence = match provider_fields {
            (None, None, None, None, None, None, None, None) => None,
            (
                Some(statement_sha256),
                Some(signed_statement),
                Some(signature_envelope_json),
                Some(provider_id),
                Some(evidence_format),
                Some(evidence_sha256),
                Some(verifier_id),
                Some(verifier_version),
            ) => Some(RuntimeProviderEvidenceReceipt {
                statement_sha256,
                signed_statement,
                signature_envelope_json,
                provider_id,
                evidence_format,
                evidence_sha256,
                verifier_id,
                verifier_version,
            }),
            _ => {
                return Err(AppError::persistence(
                    "KF21 provider evidence provenance columns are partially populated",
                ))
            }
        };
        let v = RuntimeFleetHostAttestationReceipt {
            attestation_id: r
                .try_get("attestation_id")
                .map_err(|e| Self::err("decode KF20 attestation id", e))?,
            authority_key: r
                .try_get("authority_key")
                .map_err(|e| Self::err("decode KF20 authority", e))?,
            node_id: r
                .try_get("node_id")
                .map_err(|e| Self::err("decode KF20 node", e))?,
            node_incarnation_id: r
                .try_get("node_incarnation_id")
                .map_err(|e| Self::err("decode KF20 incarnation", e))?,
            challenge_id: r
                .try_get("challenge_id")
                .map_err(|e| Self::err("decode KF20 challenge", e))?,
            challenge_nonce: r
                .try_get("challenge_nonce")
                .map_err(|e| Self::err("decode KF20 challenge nonce", e))?,
            key_id: r
                .try_get("key_id")
                .map_err(|e| Self::err("decode KF20 key id", e))?,
            statement_sha256: r
                .try_get("statement_sha256")
                .map_err(|e| Self::err("decode KF20 statement digest", e))?,
            signed_statement: r
                .try_get("signed_statement")
                .map_err(|e| Self::err("decode KF20 signed statement", e))?,
            signature_envelope_json: r
                .try_get("signature_envelope_json")
                .map_err(|e| Self::err("decode KF20 signature envelope", e))?,
            trust_root_sha256: r
                .try_get("trust_root_sha256")
                .map_err(|e| Self::err("decode KF20 trust root digest", e))?,
            policy_epoch: Self::u64(
                r.try_get("policy_epoch")
                    .map_err(|e| Self::err("decode KF20 policy epoch", e))?,
                "policy epoch",
            )?,
            protocol_version: u32::try_from(
                r.try_get::<i32, _>("protocol_version")
                    .map_err(|e| Self::err("decode KF20 protocol", e))?,
            )
            .map_err(|_| AppError::persistence("negative KF20 protocol"))?,
            capabilities_sha256: r
                .try_get("capabilities_sha256")
                .map_err(|e| Self::err("decode KF20 capabilities", e))?,
            executable_bundle_sha256: r
                .try_get("executable_bundle_sha256")
                .map_err(|e| Self::err("decode KF20 executable", e))?,
            runtime_measurement_sha256: r
                .try_get("runtime_measurement_sha256")
                .map_err(|e| Self::err("decode KF20 measurement", e))?,
            host_identity_epoch: Self::u64(
                r.try_get("host_identity_epoch")
                    .map_err(|e| Self::err("decode KF20 host identity epoch", e))?,
                "host identity epoch",
            )?,
            host_identity_issuer: r
                .try_get("host_identity_issuer")
                .map_err(|e| Self::err("decode KF20 issuer", e))?,
            host_identity_sha256: r
                .try_get("host_identity_sha256")
                .map_err(|e| Self::err("decode KF20 host identity", e))?,
            boot_id_sha256: r
                .try_get("boot_id_sha256")
                .map_err(|e| Self::err("decode KF20 boot id", e))?,
            hardware_backed: r
                .try_get("hardware_backed")
                .map_err(|e| Self::err("decode KF20 hardware flag", e))?,
            issued_at_unix_ms: r
                .try_get("issued_at_unix_ms")
                .map_err(|e| Self::err("decode KF20 issued time", e))?,
            expires_at_unix_ms: r
                .try_get("expires_at_unix_ms")
                .map_err(|e| Self::err("decode KF20 expiry", e))?,
            provider_evidence,
        };
        v.validate()?;
        Ok(v)
    }
}

fn decode_binding(
    row: &sqlx::postgres::PgRow,
) -> Result<RuntimeFleetExpectedHostIdentityBinding, AppError> {
    let value = RuntimeFleetExpectedHostIdentityBinding {
        authority_key: row
            .try_get("authority_key")
            .map_err(|e| PgRuntimeFleetTrustLedger::err("decode KF20 identity authority", e))?,
        node_id: row
            .try_get("node_id")
            .map_err(|e| PgRuntimeFleetTrustLedger::err("decode KF20 identity node", e))?,
        identity_epoch: PgRuntimeFleetTrustLedger::u64(
            row.try_get("identity_epoch")
                .map_err(|e| PgRuntimeFleetTrustLedger::err("decode KF20 identity epoch", e))?,
            "identity epoch",
        )?,
        operation_id: row
            .try_get("operation_id")
            .map_err(|e| PgRuntimeFleetTrustLedger::err("decode KF20 identity operation", e))?,
        host_identity_issuer: row
            .try_get("host_identity_issuer")
            .map_err(|e| PgRuntimeFleetTrustLedger::err("decode KF20 identity issuer", e))?,
        host_identity_sha256: row
            .try_get("host_identity_sha256")
            .map_err(|e| PgRuntimeFleetTrustLedger::err("decode KF20 identity digest", e))?,
    };
    value.validate()?;
    Ok(value)
}

impl RuntimeFleetTrustLedger for PgRuntimeFleetTrustLedger {
    fn read_expected_host_identity<'a>(
        &'a self,
        authority: &'a str,
        node: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetExpectedHostIdentityBinding>, AppError>> {
        Box::pin(async move {
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF20 identity read", e))?;
            Self::platform(&mut tx).await?;
            let row = sqlx::query("SELECT authority_key,node_id,identity_epoch,operation_id,host_identity_issuer,host_identity_sha256 FROM eghil_runtime_fleet_expected_host_identities WHERE authority_key=$1 AND node_id=$2")
            .bind(authority).bind(node).fetch_optional(&mut *tx).await.map_err(|e| Self::err("read KF20 expected host identity", e))?;
            let result = row.as_ref().map(decode_binding).transpose()?;
            if let Some(binding) = &result {
                Self::verify_identity_history(&mut tx, binding).await?;
            }
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF20 identity read", e))?;
            Ok(result)
        })
    }

    fn write_expected_host_identity<'a>(
        &'a self,
        binding: RuntimeFleetExpectedHostIdentityBinding,
        expected: Option<u64>,
    ) -> BoxFuture<'a, Result<RuntimeFleetExpectedHostIdentityBinding, AppError>> {
        Box::pin(async move {
            binding.validate()?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF20 identity binding", e))?;
            Self::platform(&mut tx).await?;
            let status: Option<String> = sqlx::query_scalar("SELECT status FROM eghil_runtime_fleet_members WHERE authority_key=$1 AND node_id=$2 FOR UPDATE")
            .bind(&binding.authority_key).bind(&binding.node_id).fetch_optional(&mut *tx).await.map_err(|e| Self::err("lock KF20 identity member", e))?;
            if !matches!(status.as_deref(), Some("expected" | "drained")) {
                return Err(AppError::denied(
                    "KF20 host identity can only be bound to an expected or drained fleet member",
                ));
            }
            let row = sqlx::query("SELECT authority_key,node_id,identity_epoch,operation_id,host_identity_issuer,host_identity_sha256 FROM eghil_runtime_fleet_expected_host_identities WHERE authority_key=$1 AND node_id=$2 FOR UPDATE")
            .bind(&binding.authority_key).bind(&binding.node_id).fetch_optional(&mut *tx).await.map_err(|e| Self::err("lock KF20 host identity projection", e))?;
            let current = row.as_ref().map(decode_binding).transpose()?;
            if let Some(current) = &current {
                Self::verify_identity_history(&mut tx, current).await?;
            }
            let live_lease: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM eghil_runtime_serving_admission_leases WHERE authority_key=$1 AND node_id=$2 AND lease_expires_at>clock_timestamp())")
            .bind(&binding.authority_key).bind(&binding.node_id).fetch_one(&mut *tx).await.map_err(|e| Self::err("check KF20 identity rebind admission lease", e))?;
            if live_lease {
                return Err(AppError::conflict("KF20 host identity cannot be rebound while a prior admission lease remains live"));
            }
            if let Some(current) = &current {
                if current.operation_id == binding.operation_id {
                    if current == &binding {
                        tx.commit()
                            .await
                            .map_err(|e| Self::err("commit KF20 idempotent identity retry", e))?;
                        return Ok(current.clone());
                    }
                    return Err(AppError::conflict(
                        "KF20 host identity operation id was reused with a different payload",
                    ));
                }
            }
            let next = match (expected, current.as_ref()) {
                (None, None) => 1,
                (Some(epoch), Some(current)) if current.identity_epoch == epoch => epoch
                    .checked_add(1)
                    .ok_or_else(|| AppError::conflict("KF20 host identity epoch exhausted"))?,
                (None, Some(_)) => {
                    return Err(AppError::conflict(
                        "KF20 host identity is already bound; expected epoch is required",
                    ))
                }
                (Some(_), None) => {
                    return Err(AppError::conflict("KF20 host identity binding disappeared"))
                }
                _ => {
                    return Err(AppError::conflict(
                        "KF20 host identity epoch compare-and-swap failed",
                    ))
                }
            };
            if binding.identity_epoch != next {
                return Err(AppError::conflict(
                    "KF20 host identity epoch must advance exactly once",
                ));
            }
            let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM eghil_runtime_fleet_expected_host_identity_events WHERE authority_key=$1 AND node_id=$2")
            .bind(&binding.authority_key).bind(&binding.node_id).fetch_one(&mut *tx).await.map_err(|e| Self::err("verify KF20 host identity event count", e))?;
            let wanted = current
                .as_ref()
                .map(|v| i64::try_from(v.identity_epoch).unwrap_or(i64::MAX))
                .unwrap_or(0);
            if count != wanted {
                return Err(AppError::persistence(
                    "KF20 host identity event history is incomplete or divergent",
                ));
            }
            sqlx::query("INSERT INTO eghil_runtime_fleet_expected_host_identities(authority_key,node_id,identity_epoch,operation_id,host_identity_issuer,host_identity_sha256) VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(authority_key,node_id) DO UPDATE SET identity_epoch=EXCLUDED.identity_epoch,operation_id=EXCLUDED.operation_id,host_identity_issuer=EXCLUDED.host_identity_issuer,host_identity_sha256=EXCLUDED.host_identity_sha256,updated_at=clock_timestamp()")
            .bind(&binding.authority_key).bind(&binding.node_id).bind(Self::i64(binding.identity_epoch,"identity epoch")?).bind(binding.operation_id).bind(&binding.host_identity_issuer).bind(&binding.host_identity_sha256).execute(&mut *tx).await.map_err(|e| Self::err("write KF20 expected host identity", e))?;
            sqlx::query("INSERT INTO eghil_runtime_fleet_expected_host_identity_events(authority_key,node_id,identity_epoch,operation_id,host_identity_issuer,host_identity_sha256) VALUES($1,$2,$3,$4,$5,$6)")
            .bind(&binding.authority_key).bind(&binding.node_id).bind(Self::i64(binding.identity_epoch,"identity epoch")?).bind(binding.operation_id).bind(&binding.host_identity_issuer).bind(&binding.host_identity_sha256).execute(&mut *tx).await.map_err(|e| Self::err("append KF20 host identity event", e))?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF20 host identity binding", e))?;
            Ok(binding)
        })
    }

    fn read_policy<'a>(
        &'a self,
        authority: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetTrustPolicy>, AppError>> {
        Box::pin(async move {
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF20 policy read", e))?;
            Self::platform(&mut tx).await?;
            let p = Self::policy_tx(&mut tx, authority, false).await?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF20 policy read", e))?;
            Ok(p)
        })
    }
    fn write_policy<'a>(
        &'a self,
        policy: RuntimeFleetTrustPolicy,
        expected: Option<u64>,
    ) -> BoxFuture<'a, Result<RuntimeFleetTrustPolicy, AppError>> {
        Box::pin(async move {
            policy.validate()?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF20 policy update", e))?;
            Self::platform(&mut tx).await?;
            let current = Self::policy_tx(&mut tx, &policy.authority_key, true).await?;
            if let Some(existing) = &current {
                if existing.operation_id == policy.operation_id {
                    if existing == &policy {
                        tx.commit()
                            .await
                            .map_err(|e| Self::err("commit KF20 idempotent policy retry", e))?;
                        return Ok(existing.clone());
                    }
                    return Err(AppError::conflict(
                        "KF20 policy operation id was reused with a different payload",
                    ));
                }
            }
            let next = match (expected, current) {
                (None, None) => 1,
                (Some(e), Some(c)) if c.policy_epoch == e => e
                    .checked_add(1)
                    .ok_or_else(|| AppError::conflict("KF20 policy epoch exhausted"))?,
                (None, Some(_)) => return Err(AppError::conflict("KF20 policy already exists")),
                (Some(_), None) => return Err(AppError::conflict("KF20 policy disappeared")),
                _ => {
                    return Err(AppError::conflict(
                        "KF20 policy epoch compare-and-swap failed",
                    ))
                }
            };
            if policy.policy_epoch != next {
                return Err(AppError::conflict(
                    "KF20 policy epoch must advance exactly once",
                ));
            }
            let op = policy.operation_id;
            let json = serde_json::to_value(&policy)
                .map_err(|_| AppError::validation("KF20 policy cannot be serialized"))?;
            sqlx::query("INSERT INTO eghil_runtime_fleet_trust_policies(authority_key,policy_epoch,operation_id,trust_root_sha256,identity_provider_root_sha256,minimum_protocol_version,max_attestation_ttl_ms,max_attestation_age_ms,clock_skew_allowance_ms,require_hardware_backed,allowed_identity_issuers,required_runtime_measurement_sha256) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12) ON CONFLICT(authority_key) DO UPDATE SET policy_epoch=EXCLUDED.policy_epoch,operation_id=EXCLUDED.operation_id,trust_root_sha256=EXCLUDED.trust_root_sha256,identity_provider_root_sha256=EXCLUDED.identity_provider_root_sha256,minimum_protocol_version=EXCLUDED.minimum_protocol_version,max_attestation_ttl_ms=EXCLUDED.max_attestation_ttl_ms,max_attestation_age_ms=EXCLUDED.max_attestation_age_ms,clock_skew_allowance_ms=EXCLUDED.clock_skew_allowance_ms,require_hardware_backed=EXCLUDED.require_hardware_backed,allowed_identity_issuers=EXCLUDED.allowed_identity_issuers,required_runtime_measurement_sha256=EXCLUDED.required_runtime_measurement_sha256,updated_at=clock_timestamp()")
          .bind(&policy.authority_key).bind(Self::i64(policy.policy_epoch,"policy epoch")?).bind(op).bind(&policy.trust_root_sha256).bind(&policy.identity_provider_root_sha256).bind(i32::try_from(policy.minimum_protocol_version).map_err(|_|AppError::validation("KF20 protocol floor overflow"))?).bind(Self::i64(policy.max_attestation_ttl_ms,"attestation TTL")?).bind(Self::i64(policy.max_attestation_age_ms,"attestation age")?).bind(Self::i64(policy.clock_skew_allowance_ms,"clock skew")?).bind(policy.require_hardware_backed).bind(&policy.allowed_identity_issuers).bind(&policy.required_runtime_measurement_sha256).execute(&mut *tx).await.map_err(|e|Self::err("write KF20 trust policy",e))?;
            sqlx::query("INSERT INTO eghil_runtime_fleet_trust_policy_events(authority_key,policy_epoch,operation_id,trust_root_sha256,identity_provider_root_sha256,policy_json) VALUES($1,$2,$3,$4,$5,$6)").bind(&policy.authority_key).bind(Self::i64(policy.policy_epoch,"policy epoch")?).bind(op).bind(&policy.trust_root_sha256).bind(&policy.identity_provider_root_sha256).bind(json).execute(&mut *tx).await.map_err(|e|Self::err("append KF20 trust policy event",e))?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF20 policy update", e))?;
            Ok(policy)
        })
    }
    fn issue_challenge<'a>(
        &'a self,
        c: RuntimeFleetAttestationChallenge,
    ) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move {
            c.validate()?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF20 challenge issue", e))?;
            Self::platform(&mut tx).await?;
            let member_status:Option<String>=sqlx::query_scalar("SELECT status FROM eghil_runtime_fleet_members WHERE authority_key=$1 AND node_id=$2 FOR SHARE")
            .bind(&c.authority_key).bind(&c.node_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("verify KF20 expected node",e))?;
            if !matches!(member_status.as_deref(), Some("expected" | "drained")) {
                return Err(AppError::denied(
                    "KF20 challenges may only be issued to expected or drained inventory members",
                ));
            }
            let policy = Self::policy_tx(&mut tx, &c.authority_key, true)
                .await?
                .ok_or_else(|| {
                    AppError::denied(
                        "KF20 trust policy must be installed before challenge issuance",
                    )
                })?;
            let identity_row=sqlx::query("SELECT identity_epoch,host_identity_issuer,host_identity_sha256,operation_id FROM eghil_runtime_fleet_expected_host_identities WHERE authority_key=$1 AND node_id=$2 FOR SHARE").bind(&c.authority_key).bind(&c.node_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("read KF20 expected host identity",e))?.ok_or_else(||AppError::denied("KF20 challenge requires an operator-pinned host identity"))?;
            let identity_epoch: i64 = identity_row
                .try_get("identity_epoch")
                .map_err(|e| Self::err("decode challenge identity epoch", e))?;
            let identity_issuer: String = identity_row
                .try_get("host_identity_issuer")
                .map_err(|e| Self::err("decode challenge identity issuer", e))?;
            if identity_epoch != Self::i64(c.host_identity_epoch, "host identity epoch")?
                || !policy.allowed_identity_issuers.contains(&identity_issuer)
                || c.policy_epoch != policy.policy_epoch
                || c.trust_root_sha256 != policy.trust_root_sha256
                || c.identity_provider_root_sha256 != policy.identity_provider_root_sha256
            {
                return Err(AppError::denied("KF20 challenge identity or policy snapshot differs from the active trust policy"));
            }
            let current_binding = decode_binding(&identity_row)?;
            Self::verify_identity_history(&mut tx, &current_binding).await?;
            let ttl = c
                .expires_at_unix_ms
                .checked_sub(c.issued_at_unix_ms)
                .ok_or_else(|| AppError::validation("KF20 challenge TTL overflow"))?;
            let skew = i64::try_from(policy.clock_skew_allowance_ms).unwrap_or(i64::MAX);
            let max_ttl =
                i64::try_from(policy.max_attestation_ttl_ms.min(120_000)).unwrap_or(120_000);
            let db_now: i64 =
                sqlx::query_scalar("(EXTRACT(EPOCH FROM clock_timestamp())*1000)::BIGINT")
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|e| Self::err("read KF20 database clock", e))?;
            if ttl <= 0
                || ttl > max_ttl
                || c.issued_at_unix_ms > db_now.saturating_add(skew)
                || c.issued_at_unix_ms < db_now.saturating_sub(skew)
                || c.expires_at_unix_ms <= db_now
            {
                return Err(AppError::validation(
                    "KF20 challenge lifetime or clock skew violates active policy",
                ));
            }
            sqlx::query("INSERT INTO eghil_runtime_fleet_attestation_challenges(authority_key,node_id,challenge_id,host_identity_epoch,policy_epoch,trust_root_sha256,identity_provider_root_sha256,nonce,issued_at,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,to_timestamp($9::double precision/1000.0),to_timestamp($10::double precision/1000.0))")
          .bind(&c.authority_key).bind(&c.node_id).bind(c.challenge_id).bind(Self::i64(c.host_identity_epoch,"host identity epoch")?).bind(Self::i64(c.policy_epoch,"policy epoch")?).bind(&c.trust_root_sha256).bind(&c.identity_provider_root_sha256).bind(&c.nonce).bind(c.issued_at_unix_ms as f64).bind(c.expires_at_unix_ms as f64).execute(&mut *tx).await.map_err(|e|Self::err("persist KF20 single-use challenge",e))?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF20 challenge", e))?;
            Ok(())
        })
    }
    fn read_challenge<'a>(
        &'a self,
        a: &'a str,
        n: &'a str,
        id: Uuid,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetAttestationChallenge>, AppError>> {
        Box::pin(async move {
            let row=sqlx::query("SELECT authority_key,node_id,challenge_id,host_identity_epoch,policy_epoch,trust_root_sha256,identity_provider_root_sha256,nonce,(EXTRACT(EPOCH FROM issued_at)*1000)::BIGINT AS issued_ms,(EXTRACT(EPOCH FROM expires_at)*1000)::BIGINT AS expires_ms FROM eghil_runtime_fleet_attestation_challenges WHERE authority_key=$1 AND node_id=$2 AND challenge_id=$3 AND consumed_at IS NULL AND expires_at>clock_timestamp()")
          .bind(a).bind(n).bind(id).fetch_optional(&self.pool).await.map_err(|e|Self::err("read KF20 challenge",e))?;
            row.map(|r| {
                Ok(RuntimeFleetAttestationChallenge {
                    authority_key: r
                        .try_get("authority_key")
                        .map_err(|e| Self::err("decode challenge authority", e))?,
                    node_id: r
                        .try_get("node_id")
                        .map_err(|e| Self::err("decode challenge node", e))?,
                    challenge_id: r
                        .try_get("challenge_id")
                        .map_err(|e| Self::err("decode challenge id", e))?,
                    host_identity_epoch: Self::u64(
                        r.try_get("host_identity_epoch")
                            .map_err(|e| Self::err("decode challenge identity epoch", e))?,
                        "host identity epoch",
                    )?,
                    policy_epoch: Self::u64(
                        r.try_get("policy_epoch")
                            .map_err(|e| Self::err("decode challenge policy epoch", e))?,
                        "policy epoch",
                    )?,
                    trust_root_sha256: r
                        .try_get("trust_root_sha256")
                        .map_err(|e| Self::err("decode challenge trust root", e))?,
                    identity_provider_root_sha256: r
                        .try_get("identity_provider_root_sha256")
                        .map_err(|e| Self::err("decode challenge provider root", e))?,
                    nonce: r
                        .try_get("nonce")
                        .map_err(|e| Self::err("decode challenge nonce", e))?,
                    issued_at_unix_ms: r
                        .try_get("issued_ms")
                        .map_err(|e| Self::err("decode challenge issued", e))?,
                    expires_at_unix_ms: r
                        .try_get("expires_ms")
                        .map_err(|e| Self::err("decode challenge expiry", e))?,
                })
            })
            .transpose()
        })
    }
    fn consume_verified<'a>(
        &'a self,
        r: RuntimeFleetHostAttestationReceipt,
    ) -> BoxFuture<'a, Result<RuntimeFleetHostAttestationReceipt, AppError>> {
        Box::pin(async move {
            r.validate()?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF20 attestation consume", e))?;
            Self::platform(&mut tx).await?;
            let challenge=sqlx::query("SELECT nonce,host_identity_epoch,policy_epoch,trust_root_sha256,identity_provider_root_sha256,consumed_at,expires_at>clock_timestamp() AS live,(EXTRACT(EPOCH FROM issued_at)*1000)::BIGINT AS issued_ms,(EXTRACT(EPOCH FROM expires_at)*1000)::BIGINT AS expires_ms,(EXTRACT(EPOCH FROM clock_timestamp())*1000)::BIGINT AS now_ms FROM eghil_runtime_fleet_attestation_challenges WHERE authority_key=$1 AND node_id=$2 AND challenge_id=$3 FOR UPDATE").bind(&r.authority_key).bind(&r.node_id).bind(r.challenge_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("lock KF20 challenge",e))?.ok_or_else(||AppError::denied("KF20 challenge is unknown"))?;
            let challenge_identity_epoch: i64 = challenge
                .try_get("host_identity_epoch")
                .map_err(|e| Self::err("decode KF20 challenge identity epoch", e))?;
            let challenge_policy_epoch: i64 = challenge
                .try_get("policy_epoch")
                .map_err(|e| Self::err("decode KF20 challenge policy epoch", e))?;
            let challenge_trust_root: String = challenge
                .try_get("trust_root_sha256")
                .map_err(|e| Self::err("decode KF20 challenge serving root", e))?;
            let challenge_provider_root: String = challenge
                .try_get("identity_provider_root_sha256")
                .map_err(|e| Self::err("decode KF20 challenge provider root", e))?;
            let nonce: String = challenge
                .try_get("nonce")
                .map_err(|e| Self::err("decode KF20 challenge nonce", e))?;
            let consumed: Option<time::OffsetDateTime> = challenge
                .try_get("consumed_at")
                .map_err(|e| Self::err("decode KF20 consumed state", e))?;
            let live: bool = challenge
                .try_get("live")
                .map_err(|e| Self::err("decode KF20 challenge liveness", e))?;
            let challenge_issued: i64 = challenge
                .try_get("issued_ms")
                .map_err(|e| Self::err("decode KF20 challenge issued", e))?;
            let challenge_expires: i64 = challenge
                .try_get("expires_ms")
                .map_err(|e| Self::err("decode KF20 challenge expiry", e))?;
            let db_now: i64 = challenge
                .try_get("now_ms")
                .map_err(|e| Self::err("decode KF20 DB clock", e))?;
            if consumed.is_some() || !live || nonce != r.challenge_nonce {
                return Err(AppError::denied(
                    "KF20 challenge is expired, already consumed or nonce-mismatched",
                ));
            }
            let policy = Self::policy_tx(&mut tx, &r.authority_key, true)
                .await?
                .ok_or_else(|| AppError::denied("KF20 trust policy is missing"))?;
            let identity_row=sqlx::query("SELECT identity_epoch,host_identity_issuer,host_identity_sha256 FROM eghil_runtime_fleet_expected_host_identities WHERE authority_key=$1 AND node_id=$2 FOR SHARE").bind(&r.authority_key).bind(&r.node_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("recheck KF20 host identity binding",e))?.ok_or_else(||AppError::denied("KF20 expected host identity binding disappeared"))?;
            let identity_epoch: i64 = identity_row
                .try_get("identity_epoch")
                .map_err(|e| Self::err("decode current host identity epoch", e))?;
            let identity_issuer: String = identity_row
                .try_get("host_identity_issuer")
                .map_err(|e| Self::err("decode current host identity issuer", e))?;
            let identity_digest: String = identity_row
                .try_get("host_identity_sha256")
                .map_err(|e| Self::err("decode current host identity digest", e))?;
            if identity_epoch != challenge_identity_epoch
                || Self::i64(r.host_identity_epoch, "receipt identity epoch")? != identity_epoch
                || identity_issuer != r.host_identity_issuer
                || identity_digest != r.host_identity_sha256
            {
                return Err(AppError::denied("KF20 host identity binding changed or receipt does not match the pinned identity"));
            }
            let member_status:Option<String>=sqlx::query_scalar("SELECT status FROM eghil_runtime_fleet_members WHERE authority_key=$1 AND node_id=$2 FOR SHARE").bind(&r.authority_key).bind(&r.node_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("recheck KF20 challenge member status",e))?;
            if !matches!(member_status.as_deref(), Some("expected" | "drained")) {
                return Err(AppError::denied(
                    "KF20 node left the expected/drained state before attestation was consumed",
                ));
            }
            let ttl = r.expires_at_unix_ms.saturating_sub(r.issued_at_unix_ms);
            let age = db_now.saturating_sub(r.issued_at_unix_ms);
            let skew = i64::try_from(policy.clock_skew_allowance_ms).unwrap_or(i64::MAX);
            let max_ttl = i64::try_from(policy.max_attestation_ttl_ms).unwrap_or(i64::MAX);
            let max_age = i64::try_from(policy.max_attestation_age_ms).unwrap_or(i64::MAX);
            if challenge_policy_epoch != Self::i64(policy.policy_epoch, "policy epoch")?
                || challenge_trust_root != policy.trust_root_sha256
                || challenge_provider_root != policy.identity_provider_root_sha256
                || r.trust_root_sha256 != policy.trust_root_sha256
                || r.policy_epoch != policy.policy_epoch
                || r.protocol_version < policy.minimum_protocol_version
                || ttl <= 0
                || ttl > max_ttl
                || age > max_age.saturating_add(skew)
                || r.issued_at_unix_ms > db_now.saturating_add(skew)
                || r.issued_at_unix_ms < challenge_issued.saturating_sub(skew)
                || r.expires_at_unix_ms > challenge_expires.saturating_add(skew)
                || r.expires_at_unix_ms < db_now.saturating_sub(skew)
                || (policy.require_hardware_backed && !r.hardware_backed)
                || !policy
                    .allowed_identity_issuers
                    .contains(&r.host_identity_issuer)
                || policy
                    .required_runtime_measurement_sha256
                    .as_ref()
                    .is_some_and(|digest| digest != &r.runtime_measurement_sha256)
            {
                return Err(AppError::denied("KF20 verified receipt no longer satisfies active DB trust policy, challenge window or freshness"));
            }
            let update=sqlx::query("UPDATE eghil_runtime_fleet_attestation_challenges SET consumed_at=clock_timestamp() WHERE authority_key=$1 AND node_id=$2 AND challenge_id=$3 AND nonce=$4 AND consumed_at IS NULL AND expires_at>clock_timestamp()")
          .bind(&r.authority_key).bind(&r.node_id).bind(r.challenge_id).bind(&nonce).execute(&mut *tx).await.map_err(|e|Self::err("consume KF20 challenge",e))?;
            if update.rows_affected() != 1 {
                return Err(AppError::conflict(
                    "KF20 challenge consume compare-and-swap failed",
                ));
            }
            sqlx::query("INSERT INTO eghil_runtime_fleet_host_attestations(attestation_id,authority_key,node_id,node_incarnation_id,challenge_id,challenge_nonce,key_id,statement_sha256,signed_statement,signature_envelope_json,trust_root_sha256,policy_epoch,protocol_version,capabilities_sha256,executable_bundle_sha256,runtime_measurement_sha256,host_identity_epoch,host_identity_issuer,host_identity_sha256,boot_id_sha256,hardware_backed,issued_at,expires_at,provider_statement_sha256,provider_signed_statement,provider_signature_envelope_json,evidence_provider_id,evidence_format,evidence_sha256,evidence_verifier_id,evidence_verifier_version) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,to_timestamp($22::double precision/1000.0),to_timestamp($23::double precision/1000.0),$24,$25,$26,$27,$28,$29,$30,$31)")
          .bind(r.attestation_id).bind(&r.authority_key).bind(&r.node_id).bind(r.node_incarnation_id).bind(r.challenge_id).bind(&r.challenge_nonce).bind(&r.key_id).bind(&r.statement_sha256).bind(&r.signed_statement).bind(&r.signature_envelope_json).bind(&r.trust_root_sha256).bind(Self::i64(r.policy_epoch,"policy epoch")?).bind(i32::try_from(r.protocol_version).map_err(|_|AppError::validation("KF20 protocol overflow"))?).bind(&r.capabilities_sha256).bind(&r.executable_bundle_sha256).bind(&r.runtime_measurement_sha256).bind(Self::i64(r.host_identity_epoch,"host identity epoch")?).bind(&r.host_identity_issuer).bind(&r.host_identity_sha256).bind(&r.boot_id_sha256).bind(r.hardware_backed).bind(r.issued_at_unix_ms as f64).bind(r.expires_at_unix_ms as f64)
          .bind(r.provider_evidence.as_ref().map(|p|p.statement_sha256.as_str()))
          .bind(r.provider_evidence.as_ref().map(|p|p.signed_statement.as_slice()))
          .bind(r.provider_evidence.as_ref().map(|p|p.signature_envelope_json.as_str()))
          .bind(r.provider_evidence.as_ref().map(|p|p.provider_id.as_str()))
          .bind(r.provider_evidence.as_ref().map(|p|p.evidence_format.as_str()))
          .bind(r.provider_evidence.as_ref().map(|p|p.evidence_sha256.as_str()))
          .bind(r.provider_evidence.as_ref().map(|p|p.verifier_id.as_str()))
          .bind(r.provider_evidence.as_ref().map(|p|p.verifier_version.as_str())).execute(&mut *tx).await.map_err(|e|Self::err("append immutable KF20 host-attestation receipt",e))?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF20 attestation receipt", e))?;
            Ok(r)
        })
    }
    fn read_latest<'a>(
        &'a self,
        a: &'a str,
        n: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetHostAttestationReceipt>, AppError>> {
        Box::pin(async move {
            let q="SELECT attestation_id,authority_key,node_id,node_incarnation_id,challenge_id,challenge_nonce,key_id,statement_sha256,signed_statement,signature_envelope_json,trust_root_sha256,policy_epoch,protocol_version,capabilities_sha256,executable_bundle_sha256,runtime_measurement_sha256,host_identity_epoch,host_identity_issuer,host_identity_sha256,boot_id_sha256,hardware_backed,(EXTRACT(EPOCH FROM issued_at)*1000)::BIGINT AS issued_at_unix_ms,(EXTRACT(EPOCH FROM expires_at)*1000)::BIGINT AS expires_at_unix_ms ,provider_statement_sha256,provider_signed_statement,provider_signature_envelope_json,evidence_provider_id,evidence_format,evidence_sha256,evidence_verifier_id,evidence_verifier_version FROM eghil_runtime_fleet_host_attestations WHERE authority_key=$1 AND node_id=$2 ORDER BY verified_at DESC LIMIT 1";
            sqlx::query(q)
                .bind(a)
                .bind(n)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| Self::err("read latest KF20 host attestation", e))?
                .as_ref()
                .map(Self::decode_receipt)
                .transpose()
        })
    }
}
