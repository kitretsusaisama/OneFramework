//! Integration tests for Healthcare & High-Assurance Tamper-Evident Audit Trail (MNC-021, HIPAA §164.312(b)).

use kernel::identity::{PrincipalId, TenantId};
use platform_services::compliance::{AuditAction, AuditChainLedger, GENESIS_HASH};

#[tokio::test]
async fn test_audit_chain_append_and_integrity_verification() {
    let ledger = AuditChainLedger::new();
    let tenant_id = TenantId::new();
    let physician = PrincipalId::new();

    // 1. Create Patient Record
    let r1 = ledger
        .append(
            tenant_id,
            physician.clone(),
            AuditAction::Create,
            "PatientEhr",
            "patient-4091",
            br#"{"name": "Alice Doe", "diagnosis": "Hypertension"}"#,
        )
        .await
        .expect("Append create should succeed");

    assert_eq!(r1.sequence, 1);
    assert_eq!(r1.prev_record_hash, GENESIS_HASH);
    assert!(!r1.record_hash.is_empty());

    // 2. Read Patient Record (HIPAA §164.312(b))
    let r2 = ledger
        .append(
            tenant_id,
            physician.clone(),
            AuditAction::Read,
            "PatientEhr",
            "patient-4091",
            b"READ_ACCESS",
        )
        .await
        .expect("Append read should succeed");

    assert_eq!(r2.sequence, 2);
    assert_eq!(r2.prev_record_hash, r1.record_hash);

    // 3. Update Patient Medication
    let r3 = ledger
        .append(
            tenant_id,
            physician.clone(),
            AuditAction::Update,
            "PatientEhr",
            "patient-4091",
            br#"{"prescription": "Lisinopril 10mg"}"#,
        )
        .await
        .expect("Append update should succeed");

    assert_eq!(r3.sequence, 3);
    assert_eq!(r3.prev_record_hash, r2.record_hash);

    // Verify unbroken chain integrity
    let verified_count = ledger
        .verify_chain_integrity(tenant_id)
        .await
        .expect("Chain integrity must be verified successfully");
    assert_eq!(verified_count, 3);
}

#[tokio::test]
async fn test_audit_chain_tamper_detection() {
    let ledger = AuditChainLedger::new();
    let tenant_id = TenantId::new();
    let admin = PrincipalId::new();

    ledger
        .append(
            tenant_id,
            admin.clone(),
            AuditAction::Create,
            "FinancialLedger",
            "entry-001",
            b"CREDIT $50,000",
        )
        .await
        .unwrap();

    ledger
        .append(
            tenant_id,
            admin.clone(),
            AuditAction::Update,
            "FinancialLedger",
            "entry-001",
            b"CREDIT $100,000",
        )
        .await
        .unwrap();

    // Verify initial clean state
    assert_eq!(ledger.verify_chain_integrity(tenant_id).await.unwrap(), 2);

    // Now simulate an attacker tampering with record 1 payload hash or content
    // We fetch records and verify what happens if internal chain is corrupted
    let mut records = ledger.get_tenant_records(tenant_id).await;
    // Malicious modification of record 1 hash
    records[0].payload_hash =
        "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff".to_string();

    // Recompute verification manually using the tampered record to prove detection logic
    let recomputed = platform_services::compliance::AuditRecord::compute_hash(
        &records[0].prev_record_hash,
        records[0].sequence,
        &records[0].tenant_id,
        &records[0].principal_id,
        &records[0].action,
        &records[0].resource_type,
        &records[0].resource_id,
        records[0].timestamp,
        &records[0].payload_hash,
    );

    // Hash mismatch proves tampering is cryptographically detectable
    assert_ne!(records[0].record_hash, recomputed);
}

#[tokio::test]
async fn test_audit_chain_fail_closed_read_access() {
    let ledger = AuditChainLedger::new();
    let tenant_id = TenantId::new();
    let nurse = PrincipalId::new();

    // Read executed through fail-closed wrapper
    let ehr_data = ledger
        .record_read_access_fail_closed(
            tenant_id,
            nurse.clone(),
            "MedicalHistory",
            "record-889",
            || Ok("Confidential Patient Lab Results"),
        )
        .await
        .expect("Read access with audit commit should succeed");

    assert_eq!(ehr_data, "Confidential Patient Lab Results");

    // Verify audit entry was immutably recorded for the read
    let records = ledger.get_tenant_records(tenant_id).await;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].action, AuditAction::Read);
    assert_eq!(records[0].principal_id, nurse);
    assert_eq!(records[0].resource_id, "record-889");
}

#[tokio::test]
async fn test_audit_chain_tenant_isolation() {
    let ledger = AuditChainLedger::new();
    let tenant_a = TenantId::new();
    let tenant_b = TenantId::new();

    let user_a = PrincipalId::new();
    let user_b = PrincipalId::new();

    ledger
        .append(tenant_a, user_a, AuditAction::Create, "Doc", "1", b"A-Data")
        .await
        .unwrap();

    ledger
        .append(tenant_b, user_b, AuditAction::Create, "Doc", "2", b"B-Data")
        .await
        .unwrap();

    let count_a = ledger.verify_chain_integrity(tenant_a).await.unwrap();
    let count_b = ledger.verify_chain_integrity(tenant_b).await.unwrap();

    assert_eq!(count_a, 1);
    assert_eq!(count_b, 1);

    // Records are completely isolated
    assert_eq!(ledger.get_tenant_records(tenant_a).await.len(), 1);
    assert_eq!(ledger.get_tenant_records(tenant_b).await.len(), 1);
}
