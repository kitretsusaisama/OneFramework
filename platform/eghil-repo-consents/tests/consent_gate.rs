//! MNC-022 proof: no consent, no dispatch — and the refusal is named and
//! audited; a grant is an audited command after which the mail goes out; a
//! revocation ends it again; another tenant's grant never satisfies this one.
//!
//! The grant and revoke commands run through the real execution engine (the
//! mutation + audit trail is the engine's own, riding the same unit the
//! backend commits), and the dispatch runs from a handler that pre-checks the
//! gate synchronously so the refusal audit lands in the same unit — exactly
//! the producer pattern D-74 describes. The transport is the in-memory
//! `RecordingMail`, never a live SMTP server.

use std::sync::{Arc, Mutex};

use eghil_consents::ConsentLedger;
use eghil_context::{
    ContextIssuer, ContextReplayGuard, ContextTrustKey, ContextTrustRoot, ContextVerifier,
    ExecutionContext, InMemoryContextReplayGuard, PrincipalContext, ScopeSnapshot, TenantContext,
};
use eghil_execution::{
    AuditOutcome, AuditRecord, AuthorizationPort, AuthzDecision, AuthzRequest, BoxFuture, Engine,
    ExecutionPlan, ExecutionUnit, IdempotencyKey, InMemoryBackend, InMemoryIdempotency,
    MutationRecord, OperationHandler,
};
use eghil_foundation::{
    codes, AppError, AuthorizationRevision, ExecutionProfileKind, OperationId, PrincipalId,
    TenantId,
};
use eghil_notifications::{
    Channel, ConsentKind, ConsentPort, ConsentRefusal, ConsentRequest, DeliveryOrigin,
    InMemoryNotificationStore, MailPort, Mailable, NotificationContext, NotificationDef,
    NotificationStore, NotifyHub, NotifyMessage, ResolvedMailAttachment,
};
use serde_json::{json, Value};
use time::OffsetDateTime;

const SUBJECT: &str = "appointment.booked";
const RECIPIENT: &str = "ada@example.com";

// ---------------------------------------------------------------- fixtures

#[derive(Clone, Default)]
struct RecordingMail {
    sent: Arc<Mutex<Vec<Mailable>>>,
}

impl MailPort for RecordingMail {
    fn send(&self, _msg: &NotifyMessage, _subject: &str) -> Result<(), AppError> {
        Ok(())
    }

    fn send_mailable(
        &self,
        mail: &Mailable,
        _attachments: &[ResolvedMailAttachment],
    ) -> Result<(), AppError> {
        self.sent.lock().unwrap().push(mail.clone());
        Ok(())
    }
}

impl RecordingMail {
    fn count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
}

struct Booked {
    patient: &'static str,
}

impl NotificationDef for Booked {
    fn type_key(&self) -> &str {
        SUBJECT
    }

    fn to_mail(&self) -> Mailable {
        Mailable {
            to: vec![],
            cc: vec![],
            bcc: vec![],
            from: None,
            reply_to: None,
            subject: "Appointment booked".into(),
            text: Some(format!("Booked for {}", self.patient)),
            html: None,
            headers: vec![],
            attachments: vec![],
        }
    }

    fn to_sms(&self) -> String {
        "booked".into()
    }

    fn to_push(&self) -> Value {
        json!({})
    }

    fn to_database(&self) -> Value {
        json!({ "patient": self.patient })
    }
}

struct AllowAll;

impl AuthorizationPort for AllowAll {
    fn authorize(&self, _ctx: &ExecutionContext, _request: &AuthzRequest) -> AuthzDecision {
        AuthzDecision::allow("test.allow-all")
    }
}

fn ctx(
    kind: ExecutionProfileKind,
    principal: PrincipalId,
    tenant: TenantId,
) -> Arc<ExecutionContext> {
    ExecutionContext::builder(kind, OffsetDateTime::now_utc())
        .principal(PrincipalContext {
            id: principal,
            display: None,
        })
        .tenant(TenantContext {
            id: tenant,
            slug: "acme".into(),
            plan: "standard".into(),
        })
        .scope(ScopeSnapshot {
            nodes: vec![],
            tenant_id: None,
            revision: AuthorizationRevision(1),
            computed_at: OffsetDateTime::now_utc(),
        })
        .build()
        .unwrap()
}

fn engine() -> (Engine, Arc<InMemoryBackend>, Arc<ContextIssuer>) {
    let backend = Arc::new(InMemoryBackend::new());
    let mut pkcs8 = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    pkcs8.extend_from_slice(&[0x71; 32]);
    let issuer = Arc::new(
        ContextIssuer::from_pkcs8_der(
            "consent-test-issuer",
            "consent-test-key",
            "eghil-engine",
            30_000,
            &pkcs8,
        )
        .expect("test issuer"),
    );
    let trust = ContextTrustRoot {
        schema_version: ContextTrustRoot::VERSION,
        keys: vec![ContextTrustKey {
            issuer_id: "consent-test-issuer".into(),
            key_id: "consent-test-key".into(),
            public_key_hex: issuer.public_key_hex(),
            audiences: vec!["eghil-engine".into()],
            max_ttl_ms: 30_000,
            revoked: false,
        }],
    };
    let replay: Arc<dyn ContextReplayGuard> = Arc::new(InMemoryContextReplayGuard::default());
    let verifier = Arc::new(
        ContextVerifier::new_local_for_development(trust, "eghil-engine", 1_000, replay)
            .expect("test verifier"),
    );
    let eng = Engine::new(
        Arc::new(AllowAll),
        backend.clone(),
        Arc::new(InMemoryIdempotency::new()),
    )
    .with_context_verifier(verifier);
    (eng, backend, issuer)
}

async fn execute_attested(
    engine: &Engine,
    issuer: &ContextIssuer,
    context: Arc<ExecutionContext>,
    handler: &dyn OperationHandler,
    input: Value,
    idempotency_key: Option<IdempotencyKey>,
) -> Result<eghil_execution::OperationOutcome, AppError> {
    let signed = issuer.sign_context(&context)?;
    engine
        .execute_attested(signed, handler, input, idempotency_key)
        .await
}

/// The producer op: pre-check the consent gate synchronously (so a refusal
/// can be audited on the unit), then dispatch in the async tail. A refused
/// send records the refusal audit and answers `{"refused": true}` — the
/// audit is the evidence, and returning `Ok` is what lets the unit commit it
/// (an `Err` would roll the row back with the rest of the unit).
struct SendBooked {
    plan: ExecutionPlan,
    hub: Arc<NotifyHub>,
}

impl SendBooked {
    fn new(hub: Arc<NotifyHub>) -> Self {
        Self {
            plan: ExecutionPlan::new(
                OperationId::from_static("notification.send_booked"),
                ExecutionProfileKind::Replay,
            ),
            hub,
        }
    }
}

impl OperationHandler for SendBooked {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        _input: Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        let note = Booked { patient: "Ada" };
        let nctx = NotificationContext {
            principal_id: ctx.principal.id,
            tenant_id: ctx.tenant_id(),
            locale: None,
            origin: DeliveryOrigin::default(),
        };
        match self.hub.check_consent(&note, Channel::Email, &nctx) {
            Err(err) if err.code == codes::CONSENT_REFUSED => {
                let refusal = ConsentRefusal::from_error(&err)
                    .expect("a CONSENT_REFUSED error carries its refusal");
                unit.record_audit(AuditRecord {
                    action: ConsentRefusal::ACTION.into(),
                    resource: "notification".into(),
                    authority: ctx.principal.id.to_string(),
                    outcome: AuditOutcome::Denied,
                    detail: refusal.detail(),
                });
                let code = err.code.clone();
                let reason = err.public_message.clone();
                Box::pin(
                    async move { Ok(json!({ "refused": true, "code": code, "reason": reason })) },
                )
            }
            Err(err) => Box::pin(async move { Err(err) }),
            Ok(()) => {
                let hub = Arc::clone(&self.hub);
                Box::pin(async move {
                    hub.dispatch_notification(&note, Channel::Email, Some(RECIPIENT), &nctx)
                        .await?;
                    Ok(json!({ "refused": false, "delivered": true }))
                })
            }
        }
    }
}

/// The grant/revoke command: a store write plus its mutation and audit
/// records on the unit (the ledger itself never audits — D-74).
struct ConsentCommand {
    plan: ExecutionPlan,
    ledger: ConsentLedger,
    revoke: bool,
}

impl ConsentCommand {
    fn grant(ledger: ConsentLedger) -> Self {
        Self {
            plan: ExecutionPlan::new(
                OperationId::from_static("consent.grant"),
                ExecutionProfileKind::Command,
            ),
            ledger,
            revoke: false,
        }
    }

    fn revoke(ledger: ConsentLedger) -> Self {
        Self {
            plan: ExecutionPlan::new(
                OperationId::from_static("consent.revoke"),
                ExecutionProfileKind::Command,
            ),
            ledger,
            revoke: true,
        }
    }
}

impl OperationHandler for ConsentCommand {
    fn plan(&self) -> &ExecutionPlan {
        &self.plan
    }

    fn handle(
        &self,
        ctx: Arc<ExecutionContext>,
        _input: Value,
        unit: &mut dyn ExecutionUnit,
    ) -> BoxFuture<'static, Result<Value, AppError>> {
        let tenant = ctx.tenant_id().expect("tenant-scoped execution");
        let principal = ctx.principal.id;
        let outcome = (|| {
            let change = if self.revoke {
                self.ledger
                    .revoke(tenant, principal, SUBJECT, ConsentKind::Email)?
            } else {
                self.ledger
                    .grant(tenant, principal, SUBJECT, ConsentKind::Email)?
            };
            unit.record_mutation(MutationRecord {
                resource_type: "consent".into(),
                resource_id: Some(change.after.id),
                resource_version: 1,
                before: change
                    .before
                    .as_ref()
                    .map(|g| serde_json::to_value(g).unwrap_or(Value::Null)),
                after: serde_json::to_value(&change.after).unwrap_or(Value::Null),
                stream: None,
            });
            unit.record_audit(AuditRecord {
                action: if self.revoke {
                    "consent.revoke"
                } else {
                    "consent.grant"
                }
                .into(),
                resource: "consent".into(),
                authority: principal.to_string(),
                outcome: AuditOutcome::Success,
                detail: change.detail(),
            });
            Ok(json!({
                "changed": change.changed,
                "granted_at": change.after.granted_at,
                "revoked_at": change.after.revoked_at,
            }))
        })();
        Box::pin(async move { outcome })
    }
}

fn key(name: &str) -> Option<IdempotencyKey> {
    Some(IdempotencyKey(format!("{name}-{}", uuid::Uuid::now_v7())))
}

/// A hub whose routed mail lands in `RecordingMail`, gated by `ledger`.
fn hub_with(ledger: &ConsentLedger) -> (Arc<NotifyHub>, RecordingMail) {
    let mail = RecordingMail::default();
    let mut hub = NotifyHub::empty().with_consent(Arc::new(ledger.clone()));
    hub.mail = Some(Box::new(mail.clone()));
    (Arc::new(hub), mail)
}

// ----------------------------------------------------------------- proofs

/// No grant, no mail: the dispatch is refused with a reason that NAMES the
/// missing consent (subject + kind, never the address), and the refusal is
/// audited — `notification.consent_refused` with the full refusal detail —
/// on the same transaction's unit.
#[tokio::test]
async fn mnc_022_a_dispatch_without_a_grant_is_refused_named_and_audited() {
    let ledger = ConsentLedger::in_memory();
    let (hub, mail) = hub_with(&ledger);
    let (eng, backend, issuer) = engine();
    let principal = PrincipalId::new();
    let tenant = TenantId::new();

    let outcome = execute_attested(
        &eng,
        &issuer,
        ctx(ExecutionProfileKind::Replay, principal, tenant),
        &SendBooked::new(hub),
        json!({}),
        key("refuse"),
    )
    .await
    .expect("the refusal is recorded, not thrown");

    assert_eq!(outcome.result["refused"], json!(true));
    assert_eq!(outcome.result["code"], json!(codes::CONSENT_REFUSED));
    let reason = outcome.result["reason"].as_str().unwrap_or_default();
    assert!(
        reason.contains(SUBJECT),
        "the reason names the missing consent subject: {reason}"
    );
    assert!(reason.contains("email"), "and the kind: {reason}");
    assert!(
        !reason.contains(RECIPIENT),
        "the address never enters the refusal: {reason}"
    );
    assert_eq!(mail.count(), 0, "no mail without a grant");
    assert_eq!(outcome.receipt.audit_written, 1);

    let audits = backend.audits();
    assert_eq!(audits.len(), 1, "exactly the refusal row");
    let row = &audits[0];
    assert_eq!(row.action, ConsentRefusal::ACTION);
    assert_eq!(row.resource, "notification");
    assert_eq!(row.outcome, AuditOutcome::Denied);
    assert_eq!(row.authority, principal.to_string());
    assert_eq!(row.detail["subject"], json!(SUBJECT));
    assert_eq!(row.detail["kind"], json!("email"));
    assert_eq!(row.detail["principal_id"], json!(principal.to_string()));
    assert_eq!(row.detail["tenant_id"], json!(tenant.to_string()));
}

/// A grant is a command with a mutation and a `consent.grant` audit; after
/// it the same dispatch delivers. Re-granting is idempotent: `changed` is
/// false and the original `granted_at` stands — there is no second
/// transition to pretend happened.
#[tokio::test]
async fn mnc_022_a_grant_is_an_audited_command_and_delivers_afterwards() {
    let ledger = ConsentLedger::in_memory();
    let (hub, mail) = hub_with(&ledger);
    let (eng, backend, issuer) = engine();
    let principal = PrincipalId::new();
    let tenant = TenantId::new();

    let granted = execute_attested(
        &eng,
        &issuer,
        ctx(ExecutionProfileKind::Command, principal, tenant),
        &ConsentCommand::grant(ledger.clone()),
        json!({}),
        key("grant"),
    )
    .await
    .expect("grant commits");
    assert_eq!(granted.result["changed"], json!(true));
    assert_eq!(granted.receipt.deltas_written, 1);
    assert_eq!(granted.receipt.audit_written, 1);

    let stones = backend.stones();
    assert_eq!(stones.len(), 1);
    assert_eq!(stones[0].resource_type, "consent");
    assert_eq!(stones[0].tenant_id, Some(tenant));
    let audits = backend.audits();
    assert_eq!(audits.len(), 1);
    assert_eq!(audits[0].action, "consent.grant");
    assert_eq!(audits[0].outcome, AuditOutcome::Success);
    assert_eq!(audits[0].detail["after"]["subject"], json!(SUBJECT));
    assert_eq!(audits[0].detail["after"]["kind"], json!("email"));

    // Idempotent re-grant: the SAME live row, `granted_at` untouched.
    let before = ledger
        .live_grant(&ConsentRequest {
            tenant_id: Some(tenant),
            principal_id: principal,
            subject: SUBJECT.into(),
            kind: ConsentKind::Email,
        })
        .expect("reads")
        .expect("grant is live");
    let again = ledger
        .grant(tenant, principal, SUBJECT, ConsentKind::Email)
        .expect("re-grant applies");
    assert!(!again.changed, "a live grant is not re-stamped");
    assert_eq!(again.after.id, before.id, "the same row");
    assert_eq!(again.after.granted_at, before.granted_at);

    // With the grant live, the dispatch goes out.
    let delivered = execute_attested(
        &eng,
        &issuer,
        ctx(ExecutionProfileKind::Replay, principal, tenant),
        &SendBooked::new(hub),
        json!({}),
        key("deliver"),
    )
    .await
    .expect("dispatch runs");
    assert_eq!(delivered.result["refused"], json!(false));
    assert_eq!(delivered.result["delivered"], json!(true));
    assert_eq!(mail.count(), 1, "the granted mail is delivered");
    assert_eq!(mail.sent.lock().unwrap()[0].to, vec![RECIPIENT.to_string()]);
    assert_eq!(
        backend.audits().len(),
        1,
        "a successful dispatch is not a refusal"
    );
}

/// A revocation is a command too (mutation + `consent.revoke` audit), and
/// after it the same dispatch is refused again — with its own audit row.
#[tokio::test]
async fn mnc_022_a_revocation_is_an_audited_command_and_refuses_again() {
    let ledger = ConsentLedger::in_memory();
    let (hub, mail) = hub_with(&ledger);
    let (eng, backend, issuer) = engine();
    let principal = PrincipalId::new();
    let tenant = TenantId::new();

    ledger
        .grant(tenant, principal, SUBJECT, ConsentKind::Email)
        .expect("grant applies");

    let revoked = execute_attested(
        &eng,
        &issuer,
        ctx(ExecutionProfileKind::Command, principal, tenant),
        &ConsentCommand::revoke(ledger.clone()),
        json!({}),
        key("revoke"),
    )
    .await
    .expect("revoke commits");
    assert_eq!(revoked.result["changed"], json!(true));
    assert!(revoked.result["revoked_at"].is_string());
    assert_eq!(revoked.receipt.deltas_written, 1);
    let audits = backend.audits();
    assert_eq!(audits.len(), 1);
    assert_eq!(audits[0].action, "consent.revoke");
    assert_eq!(audits[0].detail["before"]["revoked_at"], Value::Null);
    assert!(audits[0].detail["after"]["revoked_at"].is_string());

    // Nothing live to revoke the second time: NOT_FOUND, never a fabricated
    // second transition.
    let err = ledger
        .revoke(tenant, principal, SUBJECT, ConsentKind::Email)
        .expect_err("already revoked");
    assert_eq!(err.code, codes::NOT_FOUND);

    let refused = execute_attested(
        &eng,
        &issuer,
        ctx(ExecutionProfileKind::Replay, principal, tenant),
        &SendBooked::new(hub),
        json!({}),
        key("after-revoke"),
    )
    .await
    .expect("refusal recorded");
    assert_eq!(refused.result["refused"], json!(true));
    assert_eq!(refused.result["code"], json!(codes::CONSENT_REFUSED));
    assert_eq!(mail.count(), 0, "revoked means not delivered");
    let audits = backend.audits();
    assert_eq!(audits.len(), 2, "revoke + consent_refused");
    assert_eq!(audits[1].action, ConsentRefusal::ACTION);
}

/// Consent is per tenant: a grant in tenant A never satisfies a dispatch
/// under tenant B, even for the same principal and subject.
#[tokio::test]
async fn mnc_022_another_tenants_grant_never_satisfies_this_one() {
    let ledger = ConsentLedger::in_memory();
    let (hub, mail) = hub_with(&ledger);
    let (eng, backend, issuer) = engine();
    let principal = PrincipalId::new();
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();

    ledger
        .grant(tenant_a, principal, SUBJECT, ConsentKind::Email)
        .expect("grant applies");

    // Direct store read: A sees the grant, B does not.
    let request = |tenant| ConsentRequest {
        tenant_id: Some(tenant),
        principal_id: principal,
        subject: SUBJECT.into(),
        kind: ConsentKind::Email,
    };
    assert!(ledger.has_live_grant(&request(tenant_a)).expect("reads"));
    assert!(!ledger.has_live_grant(&request(tenant_b)).expect("reads"));
    // A platform-scoped question (`None` tenant) borrows no tenant's yes.
    assert!(!ledger
        .has_live_grant(&ConsentRequest {
            tenant_id: None,
            ..request(tenant_a)
        })
        .expect("reads"));

    // The dispatch under B is refused and audited as B's refusal.
    let refused = execute_attested(
        &eng,
        &issuer,
        ctx(ExecutionProfileKind::Replay, principal, tenant_b),
        &SendBooked::new(hub),
        json!({}),
        key("tenant-b"),
    )
    .await
    .expect("refusal recorded");
    assert_eq!(refused.result["refused"], json!(true));
    assert_eq!(mail.count(), 0, "A's grant never sends B's mail");
    let audits = backend.audits();
    assert_eq!(audits.len(), 1);
    assert_eq!(audits[0].detail["tenant_id"], json!(tenant_b.to_string()));
}

/// The gate fails closed when no port is wired (a deployment without a
/// consent store does not get to send), and the database channel — the
/// principal's own in-app inbox — is not consent-gated.
#[tokio::test]
async fn mnc_022_an_unwired_gate_refuses_and_the_inbox_channel_needs_no_grant() {
    let principal = PrincipalId::new();
    let tenant = TenantId::new();
    let note = Booked { patient: "Ada" };
    let nctx = NotificationContext {
        principal_id: principal,
        tenant_id: Some(tenant),
        locale: None,
        origin: DeliveryOrigin::default(),
    };

    let mail = RecordingMail::default();
    let mut unwired = NotifyHub::empty();
    unwired.mail = Some(Box::new(mail.clone()));
    let err = unwired
        .dispatch_notification(&note, Channel::Email, Some(RECIPIENT), &nctx)
        .await
        .expect_err("unwired gate fails closed");
    assert_eq!(err.code, codes::NOT_IMPLEMENTED);
    assert_eq!(mail.count(), 0, "nothing left the process");

    let store = Arc::new(InMemoryNotificationStore::new());
    NotifyHub::empty()
        .with_store(store.clone())
        .dispatch_notification(&note, Channel::Database, None, &nctx)
        .await
        .expect("inbox rows need no consent grant");
    let page = store.list(principal, 0, 10).await.expect("lists");
    assert_eq!(page.total, 1);
    assert_eq!(page.rows[0].kind, SUBJECT);
}
