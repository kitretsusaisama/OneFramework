//! Integration tests for Enterprise Notification Engine & User Consent Gate (MNC-022, P9.3).

use kernel::identity::{PrincipalId, TenantId};
use platform_services::notifications::{
    ConsentRegistry, NotificationAttachment, NotificationCategory, NotificationChannel,
    NotificationEngine, NotificationMessage, MAX_ATTACHMENT_BYTES,
};
use std::sync::Arc;

#[tokio::test]
async fn test_notification_multi_channel_dispatch() {
    let consent_reg = Arc::new(ConsentRegistry::new());
    let engine = NotificationEngine::new(consent_reg.clone());

    let tenant_id = TenantId::new();
    let patient = PrincipalId::new();

    // Grant consent for Email and SMS
    consent_reg
        .grant_consent(tenant_id, patient.clone(), NotificationChannel::Email)
        .await;
    consent_reg
        .grant_consent(tenant_id, patient.clone(), NotificationChannel::Sms)
        .await;

    // Dispatch Email notification
    let msg_email = NotificationMessage {
        tenant_id,
        principal_id: patient.clone(),
        channel: NotificationChannel::Email,
        category: NotificationCategory::OperationalReminder,
        recipient: "patient@example.com".into(),
        subject: "Appointment Reminder".into(),
        body: "Your appointment is tomorrow at 10:00 AM".into(),
        idempotency_key: None,
    };

    let receipt_email = engine.dispatch(msg_email, Vec::new()).await.unwrap();
    assert_eq!(receipt_email.channel, NotificationChannel::Email);
    assert!(!receipt_email.deduplicated);

    // Dispatch SMS notification
    let msg_sms = NotificationMessage {
        tenant_id,
        principal_id: patient,
        channel: NotificationChannel::Sms,
        category: NotificationCategory::OperationalReminder,
        recipient: "+15551234567".into(),
        subject: "SMS Reminder".into(),
        body: "Reply YES to confirm your appointment".into(),
        idempotency_key: None,
    };

    let receipt_sms = engine.dispatch(msg_sms, Vec::new()).await.unwrap();
    assert_eq!(receipt_sms.channel, NotificationChannel::Sms);
    assert!(!receipt_sms.deduplicated);
}

#[tokio::test]
async fn test_notification_consent_gate_refusal_mnc_022() {
    let consent_reg = Arc::new(ConsentRegistry::new());
    let engine = NotificationEngine::new(consent_reg);

    let tenant_id = TenantId::new();
    let user_without_consent = PrincipalId::new();

    // Attempt to dispatch promotional SMS without consent
    let unconsented_msg = NotificationMessage {
        tenant_id,
        principal_id: user_without_consent.clone(),
        channel: NotificationChannel::Sms,
        category: NotificationCategory::Marketing,
        recipient: "+15559876543".into(),
        subject: "Promo Offer".into(),
        body: "Get 20% off your next wellness checkup!".into(),
        idempotency_key: None,
    };

    let err = engine
        .dispatch(unconsented_msg, Vec::new())
        .await
        .expect_err("Unconsented notification must be rejected per MNC-022");

    assert_eq!(err.code, "KSN_CONSENT_REFUSED");

    // Critical transactional alerts bypass marketing consent (e.g. 2FA)
    let critical_msg = NotificationMessage {
        tenant_id,
        principal_id: user_without_consent,
        channel: NotificationChannel::Sms,
        category: NotificationCategory::CriticalTransactional,
        recipient: "+15559876543".into(),
        subject: "2FA Security Code".into(),
        body: "Your verification code is 482910".into(),
        idempotency_key: None,
    };

    let receipt = engine
        .dispatch(critical_msg, Vec::new())
        .await
        .expect("Critical transactional alert should be permitted");
    assert!(!receipt.deduplicated);
}

#[tokio::test]
async fn test_notification_idempotent_deduplication() {
    let consent_reg = Arc::new(ConsentRegistry::new());
    let engine = NotificationEngine::new(consent_reg.clone());

    let tenant_id = TenantId::new();
    let principal = PrincipalId::new();

    consent_reg
        .grant_consent(tenant_id, principal.clone(), NotificationChannel::Email)
        .await;

    let msg = NotificationMessage {
        tenant_id,
        principal_id: principal,
        channel: NotificationChannel::Email,
        category: NotificationCategory::OperationalReminder,
        recipient: "client@example.com".into(),
        subject: "Invoice #9012".into(),
        body: "Invoice ready for review".into(),
        idempotency_key: Some("invoice-9012-dispatch".into()),
    };

    // 1st transmission
    let r1 = engine.dispatch(msg.clone(), Vec::new()).await.unwrap();
    assert!(!r1.deduplicated);

    // 2nd transmission (e.g. queue worker retry) is detected as duplicate and suppressed
    let r2 = engine.dispatch(msg, Vec::new()).await.unwrap();
    assert!(r2.deduplicated);
    assert_eq!(r2.delivery_id, "dedup-invoice-9012-dispatch");
}

#[tokio::test]
async fn test_notification_attachment_size_cap() {
    let consent_reg = Arc::new(ConsentRegistry::new());
    let engine = NotificationEngine::new(consent_reg.clone());

    let tenant_id = TenantId::new();
    let principal = PrincipalId::new();

    consent_reg
        .grant_consent(tenant_id, principal.clone(), NotificationChannel::Email)
        .await;

    // Exceed MAX_ATTACHMENT_BYTES (10 MB + 1 byte)
    let oversize_attachment = NotificationAttachment {
        filename: "massive_scan.raw".into(),
        content_type: "application/octet-stream".into(),
        data: vec![0u8; MAX_ATTACHMENT_BYTES + 1],
    };

    let msg = NotificationMessage {
        tenant_id,
        principal_id: principal,
        channel: NotificationChannel::Email,
        category: NotificationCategory::OperationalReminder,
        recipient: "scan@example.com".into(),
        subject: "Scan Results".into(),
        body: "Attached file".into(),
        idempotency_key: None,
    };

    let err = engine
        .dispatch(msg, vec![oversize_attachment])
        .await
        .expect_err("Oversize attachment must be rejected");

    assert!(err.message.contains("exceeds maximum limit"));
}
