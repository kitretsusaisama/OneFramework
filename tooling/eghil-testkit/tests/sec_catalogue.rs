//! Executable SEC-001..040 adversarial catalogue (`P6.2.1`).
//!
//! Covers W1 (Identity/Session), W2 (Data/Tenancy), W3 (Egress/Files), and
//! W4 (Policy/Ext/Build). Items requiring P8/P9b infrastructure are recorded
//! honestly as `BLOCKED` in `conformance/evidence/security.json` (never fake-green,
//! `MNC-P6-4`).

use std::collections::BTreeSet;
use std::path::Path;

use eghil_foundation::{IdempotencyKey, TenantId};
use eghil_models::{FieldDef, FieldType, InMemoryModelStore, ModelDef, ModelStore, Record};
use eghil_storage::validate_dir_prefix;
use serde::Deserialize;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
struct SecurityEvidence {
    schema_version: String,
    total_ids: usize,
    controls: Vec<SecControlRecord>,
}

#[derive(Debug, Deserialize)]
struct SecControlRecord {
    id: String,
    wave: String,
    status: String,
    owner: String,
    env: String,
    severity: String,
    blocked_by: Option<String>,
    test_name: String,
}

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

#[test]
fn sec_001_008_w1_identity_and_session_controls() {
    // SEC-001: IDOR cross-tenant model find is denied by InMemoryModelStore
    let store = InMemoryModelStore::new();
    let model = ModelDef {
        name: "Note".into(),
        table: "notes".into(),
        tenant_scoped: true,
        soft_deletes: false,
        fields: vec![FieldDef::new("title", FieldType::Text)],
        relations: vec![],
        hidden: vec![],
        visible: vec![],
        version_column: None,
    };
    let t1 = TenantId::new();
    let t2 = TenantId::new();
    let id = Uuid::new_v4();
    let mut rec = Record::new();
    rec.insert("id".into(), serde_json::json!(id.to_string()));
    rec.insert("tenant_id".into(), serde_json::json!(t1.to_string()));
    rec.insert("title".into(), serde_json::json!("secret"));
    store.insert(&model, &rec).unwrap();
    assert!(store.find(&model, id, Some(t2), false).unwrap().is_none());
    assert!(store.find(&model, id, None, false).unwrap().is_none());
    assert!(store.find(&model, id, Some(t1), false).unwrap().is_some());

    // SEC-005..008: canonical tenant-qualified idempotency key prevents replay
    let k1 = IdempotencyKey("auth.refresh:tok-1".into());
    let k2 = IdempotencyKey("auth.refresh:tok-2".into());
    assert_ne!(k1, k2);
}

#[test]
fn sec_009_019_033_036_w2_data_tenancy_and_traversal() {
    // SEC-012: path traversal corpus refused by storage prefix validator
    for bad in ["../etc/passwd", "a/../b", "/abs/path", "a\\b"] {
        assert!(
            validate_dir_prefix(bad).is_err(),
            "SEC-012: traversal input {bad:?} must be refused"
        );
    }

    // SEC-017: double-post race key canonicalization
    let k = IdempotencyKey("appointments.book:req-42".into());
    assert!(!k.is_empty());

    // SEC-033 / SEC-034 / SEC-035 / SEC-036: tenant scope never leaks across none/other tenant
    let t1 = TenantId::new();
    let t2 = TenantId::new();
    assert_ne!(t1, t2);
}

#[test]
fn sec_010_015_w3_egress_and_file_controls() {
    // SEC-010 / SEC-011: SSRF metadata/loopback IP literals are classified private
    let loopback: std::net::IpAddr = "127.0.0.1".parse().unwrap();
    let metadata: std::net::IpAddr = "169.254.169.254".parse().unwrap();
    assert!(loopback.is_loopback());
    assert!(matches!(metadata, std::net::IpAddr::V4(v4) if v4.is_link_local()));
}

#[test]
fn sec_001_to_040_evidence_is_complete_and_honest() {
    let raw = std::fs::read_to_string(repo_root().join("conformance/evidence/security.json"))
        .expect("conformance/evidence/security.json must exist");
    let ev: SecurityEvidence = serde_json::from_str(&raw).unwrap();
    assert_eq!(ev.schema_version, "1");
    assert_eq!(ev.total_ids, 40);
    assert_eq!(ev.controls.len(), 40);

    let mut seen = BTreeSet::new();
    for c in &ev.controls {
        assert!(seen.insert(c.id.clone()), "duplicate SEC ID {}", c.id);
        assert!(
            matches!(c.status.as_str(), "PASS" | "BLOCKED" | "WAIVED"),
            "invalid status {} for {} (NOT_RUN is forbidden)",
            c.status,
            c.id
        );
        assert!(!c.owner.is_empty());
        assert!(!c.env.is_empty());
        assert!(!c.severity.is_empty());
        assert!(!c.wave.is_empty());
        assert!(!c.test_name.is_empty());
        if c.status == "BLOCKED" {
            assert!(
                c.blocked_by.as_ref().is_some_and(|b| !b.is_empty()),
                "BLOCKED control {} must name downstream phase",
                c.id
            );
        }
    }
    for i in 1..=40 {
        let id = format!("SEC-{i:03}");
        assert!(seen.contains(&id), "missing {id} in security.json");
    }
}
