//! KF20 MySQL host-trust policy and single-use attestation ledger.
use eghil_contracts::{
    RuntimeFleetAttestationChallenge, RuntimeFleetExpectedHostIdentityBinding,
    RuntimeFleetHostAttestationReceipt, RuntimeFleetTrustLedger, RuntimeFleetTrustPolicy,
    RuntimeProviderEvidenceReceipt,
};
use eghil_foundation::{futures::BoxFuture, AppError};
use sqlx::{MySql, MySqlPool, Row, Transaction};
use uuid::Uuid;

#[derive(Clone)]
pub struct MySqlRuntimeFleetTrustLedger {
    pool: MySqlPool,
}
impl MySqlRuntimeFleetTrustLedger {
    pub fn new(pool: MySqlPool) -> Self {
        Self { pool }
    }
    fn err(c: &str, e: impl std::fmt::Display) -> AppError {
        AppError::persistence(format!("{c}: {e}"))
    }
    fn i64(v: u64, n: &str) -> Result<i64, AppError> {
        i64::try_from(v).map_err(|_| AppError::validation(format!("KF20 {n} exceeds BIGINT")))
    }
    fn u64(v: i64, n: &str) -> Result<u64, AppError> {
        u64::try_from(v).map_err(|_| AppError::persistence(format!("KF20 {n} is negative")))
    }
    async fn platform(tx: &mut Transaction<'_, MySql>) -> Result<(), AppError> {
        let user: String = sqlx::query_scalar("SELECT CURRENT_USER()")
            .fetch_one(&mut **tx)
            .await
            .map_err(|e| Self::err("verify KF20 DB principal", e))?;
        if !user.starts_with("eghil_trust_verifier@") && !user.starts_with("eghil_trust_verifier")
        {
            return Err(AppError::denied(
                "KF20 trust ledger requires dedicated eghil_trust_verifier DB principal",
            ));
        }
        Ok(())
    }
    async fn verify_identity_history(
        tx: &mut Transaction<'_, MySql>,
        b: &RuntimeFleetExpectedHostIdentityBinding,
    ) -> Result<(), AppError> {
        let epoch = Self::i64(b.identity_epoch, "identity epoch")?;
        let(count,first,last):(i64,Option<i64>,Option<i64>)=sqlx::query_as("SELECT COUNT(*),MIN(identity_epoch),MAX(identity_epoch) FROM eghil_runtime_fleet_expected_host_identity_events WHERE authority_key=? AND node_id=?").bind(&b.authority_key).bind(&b.node_id).fetch_one(&mut **tx).await.map_err(|e|Self::err("verify KF20 identity event continuity",e))?;
        if count != epoch || first != Some(1) || last != Some(epoch) {
            return Err(AppError::persistence(
                "KF20 expected host identity history is incomplete or discontinuous",
            ));
        }
        let ev:Option<(Uuid,String,String)>=sqlx::query_as("SELECT operation_id,host_identity_issuer,host_identity_sha256 FROM eghil_runtime_fleet_expected_host_identity_events WHERE authority_key=? AND node_id=? AND identity_epoch=?").bind(&b.authority_key).bind(&b.node_id).bind(epoch).fetch_optional(&mut **tx).await.map_err(|e|Self::err("read latest KF20 identity event",e))?;
        if ev
            != Some((
                b.operation_id,
                b.host_identity_issuer.clone(),
                b.host_identity_sha256.clone(),
            ))
        {
            return Err(AppError::persistence(
                "KF20 expected host identity projection differs from immutable event",
            ));
        }
        Ok(())
    }
    fn decode_policy(r: &sqlx::mysql::MySqlRow) -> Result<RuntimeFleetTrustPolicy, AppError> {
        let raw: String = r
            .try_get("allowed_identity_issuers")
            .map_err(|e| Self::err("decode KF20 issuers", e))?;
        let issuers: Vec<String> = serde_json::from_str(&raw)
            .map_err(|_| AppError::persistence("KF20 allowed_identity_issuers JSON is invalid"))?;
        let p =
            RuntimeFleetTrustPolicy {
                authority_key: r
                    .try_get("authority_key")
                    .map_err(|e| Self::err("decode KF20 authority", e))?,
                operation_id: r
                    .try_get("operation_id")
                    .map_err(|e| Self::err("decode KF20 policy operation", e))?,
                policy_epoch: Self::u64(
                    r.try_get("policy_epoch")
                        .map_err(|e| Self::err("decode KF20 epoch", e))?,
                    "policy epoch",
                )?,
                trust_root_sha256: r
                    .try_get("trust_root_sha256")
                    .map_err(|e| Self::err("decode KF20 trust root", e))?,
                identity_provider_root_sha256: r
                    .try_get("identity_provider_root_sha256")
                    .map_err(|e| Self::err("decode KF20 identity provider root", e))?,
                minimum_protocol_version: u32::try_from(
                    r.try_get::<i32, _>("minimum_protocol_version")
                        .map_err(|e| Self::err("decode KF20 protocol floor", e))?,
                )
                .map_err(|_| AppError::persistence("negative KF20 protocol floor"))?,
                max_attestation_ttl_ms: Self::u64(
                    r.try_get("max_attestation_ttl_ms")
                        .map_err(|e| Self::err("decode KF20 ttl", e))?,
                    "ttl",
                )?,
                max_attestation_age_ms: Self::u64(
                    r.try_get("max_attestation_age_ms")
                        .map_err(|e| Self::err("decode KF20 age", e))?,
                    "age",
                )?,
                clock_skew_allowance_ms: Self::u64(
                    r.try_get("clock_skew_allowance_ms")
                        .map_err(|e| Self::err("decode KF20 skew", e))?,
                    "skew",
                )?,
                require_hardware_backed: r
                    .try_get("require_hardware_backed")
                    .map_err(|e| Self::err("decode KF20 hardware policy", e))?,
                allowed_identity_issuers: issuers,
                required_runtime_measurement_sha256: r
                    .try_get("required_runtime_measurement_sha256")
                    .map_err(|e| Self::err("decode KF20 required measurement", e))?,
            };
        p.validate()?;
        Ok(p)
    }
    async fn policy_tx(
        tx: &mut Transaction<'_, MySql>,
        a: &str,
        lock: bool,
    ) -> Result<Option<RuntimeFleetTrustPolicy>, AppError> {
        let q = if lock {
            "SELECT * FROM eghil_runtime_fleet_trust_policies WHERE authority_key=? FOR UPDATE"
        } else {
            "SELECT * FROM eghil_runtime_fleet_trust_policies WHERE authority_key=?"
        };
        let Some(row) = sqlx::query(q)
            .bind(a)
            .fetch_optional(&mut **tx)
            .await
            .map_err(|e| Self::err("read KF20 trust policy", e))?
        else {
            return Ok(None);
        };
        let policy = Self::decode_policy(&row)?;
        let (count,first,last):(i64,Option<i64>,Option<i64>)=sqlx::query_as("SELECT COUNT(*),MIN(policy_epoch),MAX(policy_epoch) FROM eghil_runtime_fleet_trust_policy_events WHERE authority_key=?").bind(a).fetch_one(&mut **tx).await.map_err(|e|Self::err("verify KF20 policy event continuity",e))?;
        let epoch = Self::i64(policy.policy_epoch, "policy epoch")?;
        if count != epoch || first != Some(1) || last != Some(epoch) {
            return Err(AppError::persistence(
                "KF20 trust policy event history is incomplete or discontinuous",
            ));
        }
        let ev=sqlx::query("SELECT operation_id,trust_root_sha256,identity_provider_root_sha256,policy_json FROM eghil_runtime_fleet_trust_policy_events WHERE authority_key=? AND policy_epoch=?").bind(a).bind(epoch).fetch_optional(&mut **tx).await.map_err(|e|Self::err("read latest KF20 policy event",e))?.ok_or_else(||AppError::persistence("KF20 trust policy projection has no immutable event"))?;
        let op: Uuid = ev
            .try_get("operation_id")
            .map_err(|e| Self::err("decode KF20 event operation", e))?;
        let digest: String = ev
            .try_get("trust_root_sha256")
            .map_err(|e| Self::err("decode KF20 event trust root", e))?;
        let provider_digest: String = ev
            .try_get("identity_provider_root_sha256")
            .map_err(|e| Self::err("decode KF20 event provider root", e))?;
        let json: String = ev
            .try_get("policy_json")
            .map_err(|e| Self::err("decode KF20 policy event JSON", e))?;
        let event_policy: RuntimeFleetTrustPolicy = serde_json::from_str(&json)
            .map_err(|_| AppError::persistence("KF20 immutable policy event JSON is malformed"))?;
        if op != policy.operation_id
            || digest != policy.trust_root_sha256
            || provider_digest != policy.identity_provider_root_sha256
            || event_policy != policy
        {
            return Err(AppError::persistence(
                "KF20 trust policy projection differs from its latest immutable event",
            ));
        }
        Ok(Some(policy))
    }
    fn decode_receipt(
        r: &sqlx::mysql::MySqlRow,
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
                .map_err(|e| Self::err("decode KF20 key", e))?,
            statement_sha256: r
                .try_get("statement_sha256")
                .map_err(|e| Self::err("decode KF20 statement", e))?,
            signed_statement: r
                .try_get("signed_statement")
                .map_err(|e| Self::err("decode KF20 signed statement", e))?,
            signature_envelope_json: r
                .try_get("signature_envelope_json")
                .map_err(|e| Self::err("decode KF20 signature envelope", e))?,
            trust_root_sha256: r
                .try_get("trust_root_sha256")
                .map_err(|e| Self::err("decode KF20 root", e))?,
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
                    .map_err(|e| Self::err("decode KF20 identity epoch", e))?,
                "identity epoch",
            )?,
            host_identity_issuer: r
                .try_get("host_identity_issuer")
                .map_err(|e| Self::err("decode KF20 issuer", e))?,
            host_identity_sha256: r
                .try_get("host_identity_sha256")
                .map_err(|e| Self::err("decode KF20 host", e))?,
            boot_id_sha256: r
                .try_get("boot_id_sha256")
                .map_err(|e| Self::err("decode KF20 boot", e))?,
            hardware_backed: r
                .try_get("hardware_backed")
                .map_err(|e| Self::err("decode KF20 hardware", e))?,
            issued_at_unix_ms: r
                .try_get("issued_at_unix_ms")
                .map_err(|e| Self::err("decode KF20 issued", e))?,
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
    r: &sqlx::mysql::MySqlRow,
) -> Result<RuntimeFleetExpectedHostIdentityBinding, AppError> {
    let v = RuntimeFleetExpectedHostIdentityBinding {
        authority_key: r
            .try_get("authority_key")
            .map_err(|e| MySqlRuntimeFleetTrustLedger::err("decode KF20 identity authority", e))?,
        node_id: r
            .try_get("node_id")
            .map_err(|e| MySqlRuntimeFleetTrustLedger::err("decode KF20 identity node", e))?,
        identity_epoch: MySqlRuntimeFleetTrustLedger::u64(
            r.try_get("identity_epoch")
                .map_err(|e| MySqlRuntimeFleetTrustLedger::err("decode KF20 identity epoch", e))?,
            "identity epoch",
        )?,
        operation_id: r
            .try_get("operation_id")
            .map_err(|e| MySqlRuntimeFleetTrustLedger::err("decode KF20 identity operation", e))?,
        host_identity_issuer: r
            .try_get("host_identity_issuer")
            .map_err(|e| MySqlRuntimeFleetTrustLedger::err("decode KF20 identity issuer", e))?,
        host_identity_sha256: r
            .try_get("host_identity_sha256")
            .map_err(|e| MySqlRuntimeFleetTrustLedger::err("decode KF20 identity digest", e))?,
    };
    v.validate()?;
    Ok(v)
}
impl RuntimeFleetTrustLedger for MySqlRuntimeFleetTrustLedger {
    fn read_expected_host_identity<'a>(
        &'a self,
        a: &'a str,
        n: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetExpectedHostIdentityBinding>, AppError>> {
        Box::pin(async move {
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF20 identity read", e))?;
            Self::platform(&mut tx).await?;
            let row=sqlx::query("SELECT authority_key,node_id,identity_epoch,operation_id,host_identity_issuer,host_identity_sha256 FROM eghil_runtime_fleet_expected_host_identities WHERE authority_key=? AND node_id=?").bind(a).bind(n).fetch_optional(&mut *tx).await.map_err(|e|Self::err("read KF20 expected identity",e))?;
            let v = row.as_ref().map(decode_binding).transpose()?;
            if let Some(b) = &v {
                Self::verify_identity_history(&mut tx, b).await?;
            }
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF20 identity read", e))?;
            Ok(v)
        })
    }
    fn write_expected_host_identity<'a>(
        &'a self,
        b: RuntimeFleetExpectedHostIdentityBinding,
        expected: Option<u64>,
    ) -> BoxFuture<'a, Result<RuntimeFleetExpectedHostIdentityBinding, AppError>> {
        Box::pin(async move {
            b.validate()?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF20 identity binding", e))?;
            Self::platform(&mut tx).await?;
            let status:Option<String>=sqlx::query_scalar("SELECT status FROM eghil_runtime_fleet_members WHERE authority_key=? AND node_id=? FOR UPDATE").bind(&b.authority_key).bind(&b.node_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("lock KF20 member for identity binding",e))?;
            if !matches!(status.as_deref(), Some("expected" | "drained")) {
                return Err(AppError::denied(
                    "KF20 host identity binding requires an expected or drained fleet member",
                ));
            }
            let row=sqlx::query("SELECT authority_key,node_id,identity_epoch,operation_id,host_identity_issuer,host_identity_sha256 FROM eghil_runtime_fleet_expected_host_identities WHERE authority_key=? AND node_id=? FOR UPDATE").bind(&b.authority_key).bind(&b.node_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("lock KF20 identity projection",e))?;
            let current = row.as_ref().map(decode_binding).transpose()?;
            if let Some(c) = &current {
                Self::verify_identity_history(&mut tx, c).await?;
            }
            let live:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM eghil_runtime_serving_admission_leases WHERE authority_key=? AND node_id=? AND lease_expires_at>UTC_TIMESTAMP(6))").bind(&b.authority_key).bind(&b.node_id).fetch_one(&mut *tx).await.map_err(|e|Self::err("check KF20 identity rebind lease",e))?;
            if live {
                return Err(AppError::conflict("KF20 host identity cannot be rebound while a prior admission lease remains live"));
            }
            if let Some(c) = &current {
                if c.operation_id == b.operation_id {
                    if c == &b {
                        tx.commit()
                            .await
                            .map_err(|e| Self::err("commit idempotent KF20 identity retry", e))?;
                        return Ok(c.clone());
                    }
                    return Err(AppError::conflict(
                        "KF20 identity operation id reused with different payload",
                    ));
                }
            }
            let next = match (expected, current.as_ref()) {
                (None, None) => 1,
                (Some(e), Some(c)) if c.identity_epoch == e => e
                    .checked_add(1)
                    .ok_or_else(|| AppError::conflict("KF20 identity epoch exhausted"))?,
                (None, Some(_)) => {
                    return Err(AppError::conflict(
                        "KF20 identity already bound; expected epoch required",
                    ))
                }
                (Some(_), None) => {
                    return Err(AppError::conflict("KF20 identity binding disappeared"))
                }
                _ => return Err(AppError::conflict("KF20 identity epoch CAS failed")),
            };
            if b.identity_epoch != next {
                return Err(AppError::conflict(
                    "KF20 identity epoch must advance exactly once",
                ));
            }
            let count:i64=sqlx::query_scalar("SELECT COUNT(*) FROM eghil_runtime_fleet_expected_host_identity_events WHERE authority_key=? AND node_id=?").bind(&b.authority_key).bind(&b.node_id).fetch_one(&mut *tx).await.map_err(|e|Self::err("verify KF20 identity event history",e))?;
            let wanted = current
                .as_ref()
                .map(|v| i64::try_from(v.identity_epoch).unwrap_or(i64::MAX))
                .unwrap_or(0);
            if count != wanted {
                return Err(AppError::persistence(
                    "KF20 expected host identity event history is incomplete or divergent",
                ));
            }
            sqlx::query("INSERT INTO eghil_runtime_fleet_expected_host_identities(authority_key,node_id,identity_epoch,operation_id,host_identity_issuer,host_identity_sha256) VALUES(?,?,?,?,?,?) ON DUPLICATE KEY UPDATE identity_epoch=VALUES(identity_epoch),operation_id=VALUES(operation_id),host_identity_issuer=VALUES(host_identity_issuer),host_identity_sha256=VALUES(host_identity_sha256),updated_at=UTC_TIMESTAMP(6)").bind(&b.authority_key).bind(&b.node_id).bind(Self::i64(b.identity_epoch,"identity epoch")?).bind(b.operation_id).bind(&b.host_identity_issuer).bind(&b.host_identity_sha256).execute(&mut *tx).await.map_err(|e|Self::err("write KF20 expected identity",e))?;
            sqlx::query("INSERT INTO eghil_runtime_fleet_expected_host_identity_events(authority_key,node_id,identity_epoch,operation_id,host_identity_issuer,host_identity_sha256) VALUES(?,?,?,?,?,?)").bind(&b.authority_key).bind(&b.node_id).bind(Self::i64(b.identity_epoch,"identity epoch")?).bind(b.operation_id).bind(&b.host_identity_issuer).bind(&b.host_identity_sha256).execute(&mut *tx).await.map_err(|e|Self::err("append KF20 identity event",e))?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF20 identity binding", e))?;
            Ok(b)
        })
    }

    fn read_policy<'a>(
        &'a self,
        a: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetTrustPolicy>, AppError>> {
        Box::pin(async move {
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF20 policy read", e))?;
            Self::platform(&mut tx).await?;
            let p = Self::policy_tx(&mut tx, a, false).await?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF20 policy read", e))?;
            Ok(p)
        })
    }
    fn write_policy<'a>(
        &'a self,
        p: RuntimeFleetTrustPolicy,
        expected: Option<u64>,
    ) -> BoxFuture<'a, Result<RuntimeFleetTrustPolicy, AppError>> {
        Box::pin(async move {
            p.validate()?;
            let mut tx = self
                .pool
                .begin()
                .await
                .map_err(|e| Self::err("begin KF20 policy update", e))?;
            Self::platform(&mut tx).await?;
            let current = Self::policy_tx(&mut tx, &p.authority_key, true).await?;
            if let Some(existing) = &current {
                if existing.operation_id == p.operation_id {
                    if existing == &p {
                        tx.commit()
                            .await
                            .map_err(|e| Self::err("commit KF20 idempotent policy retry", e))?;
                        return Ok(existing.clone());
                    }
                    return Err(AppError::conflict(
                        "KF20 policy operation id reused with different payload",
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
                _ => return Err(AppError::conflict("KF20 policy CAS failed")),
            };
            if p.policy_epoch != next {
                return Err(AppError::conflict(
                    "KF20 policy epoch must advance exactly once",
                ));
            }
            let op = p.operation_id;
            let issuers = serde_json::to_string(&p.allowed_identity_issuers)
                .map_err(|_| AppError::validation("KF20 issuers cannot serialize"))?;
            let json = serde_json::to_string(&p)
                .map_err(|_| AppError::validation("KF20 policy cannot serialize"))?;
            sqlx::query("INSERT INTO eghil_runtime_fleet_trust_policies(authority_key,policy_epoch,operation_id,trust_root_sha256,identity_provider_root_sha256,minimum_protocol_version,max_attestation_ttl_ms,max_attestation_age_ms,clock_skew_allowance_ms,require_hardware_backed,allowed_identity_issuers,required_runtime_measurement_sha256) VALUES(?,?,?,?,?,?,?,?,?,?,?,?) ON DUPLICATE KEY UPDATE policy_epoch=VALUES(policy_epoch),operation_id=VALUES(operation_id),trust_root_sha256=VALUES(trust_root_sha256),identity_provider_root_sha256=VALUES(identity_provider_root_sha256),minimum_protocol_version=VALUES(minimum_protocol_version),max_attestation_ttl_ms=VALUES(max_attestation_ttl_ms),max_attestation_age_ms=VALUES(max_attestation_age_ms),clock_skew_allowance_ms=VALUES(clock_skew_allowance_ms),require_hardware_backed=VALUES(require_hardware_backed),allowed_identity_issuers=VALUES(allowed_identity_issuers),required_runtime_measurement_sha256=VALUES(required_runtime_measurement_sha256),updated_at=UTC_TIMESTAMP(6)").bind(&p.authority_key).bind(Self::i64(p.policy_epoch,"epoch")?).bind(op).bind(&p.trust_root_sha256).bind(&p.identity_provider_root_sha256).bind(p.minimum_protocol_version as i32).bind(Self::i64(p.max_attestation_ttl_ms,"ttl")?).bind(Self::i64(p.max_attestation_age_ms,"age")?).bind(Self::i64(p.clock_skew_allowance_ms,"skew")?).bind(p.require_hardware_backed).bind(issuers).bind(&p.required_runtime_measurement_sha256).execute(&mut *tx).await.map_err(|e|Self::err("write KF20 trust policy",e))?;
            sqlx::query("INSERT INTO eghil_runtime_fleet_trust_policy_events(authority_key,policy_epoch,operation_id,trust_root_sha256,identity_provider_root_sha256,policy_json) VALUES(?,?,?,?,?,?)").bind(&p.authority_key).bind(Self::i64(p.policy_epoch,"epoch")?).bind(op).bind(&p.trust_root_sha256).bind(&p.identity_provider_root_sha256).bind(json).execute(&mut *tx).await.map_err(|e|Self::err("append KF20 policy event",e))?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF20 policy", e))?;
            Ok(p)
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
            let status:Option<String>=sqlx::query_scalar("SELECT status FROM eghil_runtime_fleet_members WHERE authority_key=? AND node_id=? FOR SHARE").bind(&c.authority_key).bind(&c.node_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("check KF20 expected member",e))?;
            if !matches!(status.as_deref(), Some("expected" | "drained")) {
                return Err(AppError::denied(
                    "KF20 challenge requires expected or drained inventory member",
                ));
            }
            let p = Self::policy_tx(&mut tx, &c.authority_key, true)
                .await?
                .ok_or_else(|| {
                    AppError::denied(
                        "KF20 trust policy must be installed before challenge issuance",
                    )
                })?;
            let identity_row=sqlx::query("SELECT authority_key,node_id,identity_epoch,operation_id,host_identity_issuer,host_identity_sha256 FROM eghil_runtime_fleet_expected_host_identities WHERE authority_key=? AND node_id=? FOR SHARE").bind(&c.authority_key).bind(&c.node_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("read KF20 expected host identity",e))?.ok_or_else(||AppError::denied("KF20 challenge requires an operator-pinned host identity"))?;
            let binding = decode_binding(&identity_row)?;
            Self::verify_identity_history(&mut tx, &binding).await?;
            if binding.identity_epoch != c.host_identity_epoch
                || !p
                    .allowed_identity_issuers
                    .contains(&binding.host_identity_issuer)
                || c.policy_epoch != p.policy_epoch
                || c.trust_root_sha256 != p.trust_root_sha256
                || c.identity_provider_root_sha256 != p.identity_provider_root_sha256
            {
                return Err(AppError::denied(
                    "KF20 challenge identity or policy snapshot differs from active policy",
                ));
            }
            let ttl = c
                .expires_at_unix_ms
                .checked_sub(c.issued_at_unix_ms)
                .ok_or_else(|| AppError::validation("KF20 challenge TTL overflow"))?;
            let skew = i64::try_from(p.clock_skew_allowance_ms).unwrap_or(i64::MAX);
            let max_ttl = i64::try_from(p.max_attestation_ttl_ms.min(120_000)).unwrap_or(120_000);
            let db_now: i64 =
                sqlx::query_scalar("CAST(UNIX_TIMESTAMP(UTC_TIMESTAMP(6))*1000 AS SIGNED)")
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
            sqlx::query("INSERT INTO eghil_runtime_fleet_attestation_challenges(authority_key,node_id,challenge_id,host_identity_epoch,policy_epoch,trust_root_sha256,identity_provider_root_sha256,nonce,issued_at,expires_at) VALUES(?,?,?,?,?,?,?,?,FROM_UNIXTIME(?/1000.0),FROM_UNIXTIME(?/1000.0))").bind(&c.authority_key).bind(&c.node_id).bind(c.challenge_id).bind(Self::i64(c.host_identity_epoch,"identity epoch")?).bind(Self::i64(c.policy_epoch,"policy epoch")?).bind(&c.trust_root_sha256).bind(&c.identity_provider_root_sha256).bind(&c.nonce).bind(c.issued_at_unix_ms as f64).bind(c.expires_at_unix_ms as f64).execute(&mut *tx).await.map_err(|e|Self::err("persist KF20 challenge",e))?;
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
            let r=sqlx::query("SELECT authority_key,node_id,challenge_id,host_identity_epoch,policy_epoch,trust_root_sha256,identity_provider_root_sha256,nonce,CAST(UNIX_TIMESTAMP(issued_at)*1000 AS SIGNED) issued_ms,CAST(UNIX_TIMESTAMP(expires_at)*1000 AS SIGNED) expires_ms FROM eghil_runtime_fleet_attestation_challenges WHERE authority_key=? AND node_id=? AND challenge_id=? AND consumed_at IS NULL AND expires_at>UTC_TIMESTAMP(6)").bind(a).bind(n).bind(id).fetch_optional(&self.pool).await.map_err(|e|Self::err("read KF20 challenge",e))?;
            r.map(|x| {
                Ok(RuntimeFleetAttestationChallenge {
                    authority_key: x
                        .try_get("authority_key")
                        .map_err(|e| Self::err("decode challenge authority", e))?,
                    node_id: x
                        .try_get("node_id")
                        .map_err(|e| Self::err("decode challenge node", e))?,
                    challenge_id: x
                        .try_get("challenge_id")
                        .map_err(|e| Self::err("decode challenge id", e))?,
                    host_identity_epoch: Self::u64(
                        x.try_get("host_identity_epoch")
                            .map_err(|e| Self::err("decode challenge identity epoch", e))?,
                        "identity epoch",
                    )?,
                    policy_epoch: Self::u64(
                        x.try_get("policy_epoch")
                            .map_err(|e| Self::err("decode challenge policy epoch", e))?,
                        "policy epoch",
                    )?,
                    trust_root_sha256: x
                        .try_get("trust_root_sha256")
                        .map_err(|e| Self::err("decode challenge serving root", e))?,
                    identity_provider_root_sha256: x
                        .try_get("identity_provider_root_sha256")
                        .map_err(|e| Self::err("decode challenge provider root", e))?,
                    nonce: x
                        .try_get("nonce")
                        .map_err(|e| Self::err("decode challenge nonce", e))?,
                    issued_at_unix_ms: x
                        .try_get("issued_ms")
                        .map_err(|e| Self::err("decode challenge issued", e))?,
                    expires_at_unix_ms: x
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
            let c=sqlx::query("SELECT nonce,host_identity_epoch,policy_epoch,trust_root_sha256,identity_provider_root_sha256,consumed_at,expires_at>UTC_TIMESTAMP(6) live,CAST(UNIX_TIMESTAMP(issued_at)*1000 AS SIGNED) issued_ms,CAST(UNIX_TIMESTAMP(expires_at)*1000 AS SIGNED) expires_ms,CAST(UNIX_TIMESTAMP(UTC_TIMESTAMP(6))*1000 AS SIGNED) now_ms FROM eghil_runtime_fleet_attestation_challenges WHERE authority_key=? AND node_id=? AND challenge_id=? FOR UPDATE").bind(&r.authority_key).bind(&r.node_id).bind(r.challenge_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("lock KF20 challenge",e))?.ok_or_else(||AppError::denied("KF20 challenge unknown"))?;
            let challenge_identity_epoch: i64 = c
                .try_get("host_identity_epoch")
                .map_err(|e| Self::err("decode challenge identity epoch", e))?;
            let challenge_policy_epoch: i64 = c
                .try_get("policy_epoch")
                .map_err(|e| Self::err("decode challenge policy epoch", e))?;
            let challenge_trust_root: String = c
                .try_get("trust_root_sha256")
                .map_err(|e| Self::err("decode challenge serving root", e))?;
            let challenge_provider_root: String = c
                .try_get("identity_provider_root_sha256")
                .map_err(|e| Self::err("decode challenge provider root", e))?;
            let nonce: String = c
                .try_get("nonce")
                .map_err(|e| Self::err("decode challenge nonce", e))?;
            let consumed: Option<time::OffsetDateTime> = c
                .try_get("consumed_at")
                .map_err(|e| Self::err("decode challenge consumed", e))?;
            let live: bool = c
                .try_get("live")
                .map_err(|e| Self::err("decode challenge liveness", e))?;
            let issued: i64 = c
                .try_get("issued_ms")
                .map_err(|e| Self::err("decode challenge issued", e))?;
            let expires: i64 = c
                .try_get("expires_ms")
                .map_err(|e| Self::err("decode challenge expiry", e))?;
            let db_now: i64 = c
                .try_get("now_ms")
                .map_err(|e| Self::err("decode database clock", e))?;
            if consumed.is_some() || !live || nonce != r.challenge_nonce {
                return Err(AppError::denied(
                    "KF20 challenge expired, already consumed or nonce-mismatched",
                ));
            }
            let p = Self::policy_tx(&mut tx, &r.authority_key, true)
                .await?
                .ok_or_else(|| AppError::denied("KF20 trust policy missing"))?;
            let identity=sqlx::query("SELECT identity_epoch,host_identity_issuer,host_identity_sha256 FROM eghil_runtime_fleet_expected_host_identities WHERE authority_key=? AND node_id=? FOR SHARE").bind(&r.authority_key).bind(&r.node_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("recheck KF20 expected host identity",e))?.ok_or_else(||AppError::denied("KF20 expected host identity binding disappeared"))?;
            let identity_epoch: i64 = identity
                .try_get("identity_epoch")
                .map_err(|e| Self::err("decode current host identity epoch", e))?;
            let identity_issuer: String = identity
                .try_get("host_identity_issuer")
                .map_err(|e| Self::err("decode current host identity issuer", e))?;
            let identity_digest: String = identity
                .try_get("host_identity_sha256")
                .map_err(|e| Self::err("decode current host identity digest", e))?;
            if identity_epoch != challenge_identity_epoch
                || Self::i64(r.host_identity_epoch, "receipt identity epoch")? != identity_epoch
                || identity_issuer != r.host_identity_issuer
                || identity_digest != r.host_identity_sha256
            {
                return Err(AppError::denied(
                    "KF20 receipt does not match current pinned host identity",
                ));
            }
            let status:Option<String>=sqlx::query_scalar("SELECT status FROM eghil_runtime_fleet_members WHERE authority_key=? AND node_id=? FOR SHARE").bind(&r.authority_key).bind(&r.node_id).fetch_optional(&mut *tx).await.map_err(|e|Self::err("recheck KF20 challenge member state",e))?;
            if !matches!(status.as_deref(), Some("expected" | "drained")) {
                return Err(AppError::denied(
                    "KF20 node left expected/drained state before attestation consumption",
                ));
            }
            let ttl = r.expires_at_unix_ms.saturating_sub(r.issued_at_unix_ms);
            let age = db_now.saturating_sub(r.issued_at_unix_ms);
            let skew = i64::try_from(p.clock_skew_allowance_ms).unwrap_or(i64::MAX);
            let max_ttl = i64::try_from(p.max_attestation_ttl_ms).unwrap_or(i64::MAX);
            let max_age = i64::try_from(p.max_attestation_age_ms).unwrap_or(i64::MAX);
            if challenge_policy_epoch != Self::i64(p.policy_epoch, "policy epoch")?
                || challenge_trust_root != p.trust_root_sha256
                || challenge_provider_root != p.identity_provider_root_sha256
                || p.policy_epoch != r.policy_epoch
                || p.trust_root_sha256 != r.trust_root_sha256
                || r.protocol_version < p.minimum_protocol_version
                || ttl <= 0
                || ttl > max_ttl
                || age > max_age.saturating_add(skew)
                || r.issued_at_unix_ms > db_now.saturating_add(skew)
                || r.issued_at_unix_ms < issued.saturating_sub(skew)
                || r.expires_at_unix_ms > expires.saturating_add(skew)
                || r.expires_at_unix_ms < db_now.saturating_sub(skew)
                || (!r.hardware_backed && p.require_hardware_backed)
                || !p.allowed_identity_issuers.contains(&r.host_identity_issuer)
                || p.required_runtime_measurement_sha256
                    .as_ref()
                    .is_some_and(|d| d != &r.runtime_measurement_sha256)
            {
                return Err(AppError::denied(
                    "KF20 receipt violates active DB trust policy, challenge window or freshness",
                ));
            }
            let upd=sqlx::query("UPDATE eghil_runtime_fleet_attestation_challenges SET consumed_at=UTC_TIMESTAMP(6) WHERE authority_key=? AND node_id=? AND challenge_id=? AND nonce=? AND consumed_at IS NULL AND expires_at>UTC_TIMESTAMP(6)").bind(&r.authority_key).bind(&r.node_id).bind(r.challenge_id).bind(nonce).execute(&mut *tx).await.map_err(|e|Self::err("consume KF20 challenge",e))?;
            if upd.rows_affected() != 1 {
                return Err(AppError::conflict("KF20 challenge CAS failed"));
            }
            sqlx::query("INSERT INTO eghil_runtime_fleet_host_attestations(attestation_id,authority_key,node_id,node_incarnation_id,challenge_id,challenge_nonce,key_id,statement_sha256,signed_statement,signature_envelope_json,trust_root_sha256,policy_epoch,protocol_version,capabilities_sha256,executable_bundle_sha256,runtime_measurement_sha256,host_identity_epoch,host_identity_issuer,host_identity_sha256,boot_id_sha256,hardware_backed,issued_at,expires_at,provider_statement_sha256,provider_signed_statement,provider_signature_envelope_json,evidence_provider_id,evidence_format,evidence_sha256,evidence_verifier_id,evidence_verifier_version) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,FROM_UNIXTIME(?/1000.0),FROM_UNIXTIME(?/1000.0),?,?,?,?,?,?,?,?)").bind(r.attestation_id).bind(&r.authority_key).bind(&r.node_id).bind(r.node_incarnation_id).bind(r.challenge_id).bind(&r.challenge_nonce).bind(&r.key_id).bind(&r.statement_sha256).bind(&r.signed_statement).bind(&r.signature_envelope_json).bind(&r.trust_root_sha256).bind(Self::i64(r.policy_epoch,"policy epoch")?).bind(r.protocol_version as i32).bind(&r.capabilities_sha256).bind(&r.executable_bundle_sha256).bind(&r.runtime_measurement_sha256).bind(Self::i64(r.host_identity_epoch,"identity epoch")?).bind(&r.host_identity_issuer).bind(&r.host_identity_sha256).bind(&r.boot_id_sha256).bind(r.hardware_backed).bind(r.issued_at_unix_ms as f64).bind(r.expires_at_unix_ms as f64)
 .bind(r.provider_evidence.as_ref().map(|p|p.statement_sha256.as_str()))
 .bind(r.provider_evidence.as_ref().map(|p|p.signed_statement.as_slice()))
 .bind(r.provider_evidence.as_ref().map(|p|p.signature_envelope_json.as_str()))
 .bind(r.provider_evidence.as_ref().map(|p|p.provider_id.as_str()))
 .bind(r.provider_evidence.as_ref().map(|p|p.evidence_format.as_str()))
 .bind(r.provider_evidence.as_ref().map(|p|p.evidence_sha256.as_str()))
 .bind(r.provider_evidence.as_ref().map(|p|p.verifier_id.as_str()))
 .bind(r.provider_evidence.as_ref().map(|p|p.verifier_version.as_str())).execute(&mut *tx).await.map_err(|e|Self::err("append KF20 immutable attestation",e))?;
            tx.commit()
                .await
                .map_err(|e| Self::err("commit KF20 attestation", e))?;
            Ok(r)
        })
    }
    fn read_latest<'a>(
        &'a self,
        a: &'a str,
        n: &'a str,
    ) -> BoxFuture<'a, Result<Option<RuntimeFleetHostAttestationReceipt>, AppError>> {
        Box::pin(async move {
            let q="SELECT attestation_id,authority_key,node_id,node_incarnation_id,challenge_id,challenge_nonce,key_id,statement_sha256,signed_statement,signature_envelope_json,trust_root_sha256,policy_epoch,protocol_version,capabilities_sha256,executable_bundle_sha256,runtime_measurement_sha256,host_identity_epoch,host_identity_issuer,host_identity_sha256,boot_id_sha256,hardware_backed,CAST(UNIX_TIMESTAMP(issued_at)*1000 AS SIGNED) issued_at_unix_ms,CAST(UNIX_TIMESTAMP(expires_at)*1000 AS SIGNED) expires_at_unix_ms ,provider_statement_sha256,provider_signed_statement,provider_signature_envelope_json,evidence_provider_id,evidence_format,evidence_sha256,evidence_verifier_id,evidence_verifier_version FROM eghil_runtime_fleet_host_attestations WHERE authority_key=? AND node_id=? ORDER BY verified_at DESC LIMIT 1";
            sqlx::query(q)
                .bind(a)
                .bind(n)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| Self::err("read latest KF20 attestation", e))?
                .as_ref()
                .map(Self::decode_receipt)
                .transpose()
        })
    }
}
