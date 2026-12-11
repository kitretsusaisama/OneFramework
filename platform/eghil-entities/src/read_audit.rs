//! PHI read-access audit records (MNC-021, HIPAA 164.312(b)).
//!
//! The hash-chained audit trail historically covered mutations only; a read
//! of a PHI-tagged model left no trace. The runtime's audited read
//! chokepoints ([`crate::ModelRuntime::find_audited`],
//! [`crate::ModelRuntime::list_audited`]) hand one [`ReadRecord`] to a
//! [`ReadAudit`] sink per read of a model whose [`crate::ModelDef::is_phi`]
//! holds. On the engine path the sink is the execution unit
//! (`eghil_module_sdk::UnitReadAudit`), so the record lands in the hash
//! chain inside the read's own transaction — and a refused record fails the
//! read closed instead of serving unaudited rows.

use eghil_foundation::AppError;

/// One read-access record: which model was read, under which resource key
/// (`<Model>:<id>` for a find, `<Model>:list` for a list), and how many rows
/// the read returned (0 for a miss).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadRecord {
    pub model: String,
    pub resource: String,
    pub rows: usize,
}

/// Sink for PHI read-access records. Called once per read of a PHI-tagged
/// model, AFTER the store answered; an `Err` fails the read closed.
pub trait ReadAudit {
    fn record_read(&mut self, record: &ReadRecord) -> Result<(), AppError>;
}

/// The named no-op sink for reads served outside an execution unit (route
/// bindings resolved at the HTTP edge, validation probes). Constructing it
/// is an explicit act at each call site, so the residual is visible rather
/// than a silent default.
#[derive(Debug, Default, Clone, Copy)]
pub struct UnauditedReads;

impl ReadAudit for UnauditedReads {
    fn record_read(&mut self, _record: &ReadRecord) -> Result<(), AppError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::InMemoryModelStore;
    use crate::{FieldDef, FieldType, ModelDef, ModelRuntime, Record, ENCRYPTED_CAST};
    use eghil_foundation::TenantId;
    use serde_json::json;
    use std::sync::Arc;
    use uuid::Uuid;

    fn phi_model() -> ModelDef {
        ModelDef::new("Patient", "patients")
            .tenant_scoped()
            .field(FieldDef::new("id", FieldType::Uuid).required())
            .field(FieldDef::new("tenant_id", FieldType::Uuid).required())
            .field(
                FieldDef::new("name", FieldType::Text)
                    .required()
                    .cast(ENCRYPTED_CAST),
            )
            .field(FieldDef::new("created_at", FieldType::Timestamp))
            .field(FieldDef::new("updated_at", FieldType::Timestamp))
            .field(FieldDef::new("deleted_at", FieldType::Timestamp))
    }

    fn phi_runtime() -> ModelRuntime {
        ModelRuntime::new(phi_model()).with_sealer(Arc::new(eghil_tokens::AesGcmSealer::new(
            [7u8; eghil_tokens::KEY_LEN],
        )))
    }

    /// Collects records in order; tests assert exact content.
    #[derive(Default)]
    struct Recorder(Vec<ReadRecord>);

    impl ReadAudit for Recorder {
        fn record_read(&mut self, record: &ReadRecord) -> Result<(), AppError> {
            self.0.push(record.clone());
            Ok(())
        }
    }

    struct Refusing;

    impl ReadAudit for Refusing {
        fn record_read(&mut self, _record: &ReadRecord) -> Result<(), AppError> {
            Err(AppError::validation("audit chain refused the row"))
        }
    }

    fn seed(rt: &ModelRuntime, store: &InMemoryModelStore, tenant: TenantId, name: &str) -> Uuid {
        let mut input = Record::new();
        input.insert("name".into(), json!(name));
        let stored = rt.insert(store, &input, Some(tenant)).unwrap();
        Uuid::parse_str(stored["id"].as_str().unwrap()).unwrap()
    }

    #[test]
    fn mnc_021_the_encrypted_cast_marks_a_model_as_phi() {
        assert!(phi_model().is_phi());
        let plain = ModelDef::new("Slot", "slots")
            .field(FieldDef::new("label", FieldType::Text))
            .field(FieldDef::new("secret", FieldType::Text).cast("hashed"));
        assert!(!plain.is_phi());
        assert_eq!(ENCRYPTED_CAST, "encrypted");
    }

    #[test]
    fn mnc_021_a_list_of_a_phi_model_records_the_reader() {
        let rt = phi_runtime();
        let store = InMemoryModelStore::new();
        let tenant = TenantId::new();
        seed(&rt, &store, tenant, "Ada");
        seed(&rt, &store, tenant, "Grace");

        let mut audit = Recorder::default();
        let page = rt
            .list_audited(&*store, Some(tenant), vec![], &[], None, &mut audit)
            .unwrap();
        assert_eq!(page.items.len(), 2);
        assert_eq!(
            audit.0,
            vec![ReadRecord {
                model: "Patient".into(),
                resource: "Patient:list".into(),
                rows: 2,
            }]
        );
    }

    #[test]
    fn mnc_021_a_list_of_a_non_phi_model_records_nothing() {
        let model = ModelDef::new("Slot", "slots")
            .tenant_scoped()
            .field(FieldDef::new("id", FieldType::Uuid).required())
            .field(FieldDef::new("tenant_id", FieldType::Uuid).required())
            .field(FieldDef::new("label", FieldType::Text))
            .field(FieldDef::new("created_at", FieldType::Timestamp))
            .field(FieldDef::new("updated_at", FieldType::Timestamp))
            .field(FieldDef::new("deleted_at", FieldType::Timestamp));
        let rt = ModelRuntime::new(model);
        let store = InMemoryModelStore::new();
        let tenant = TenantId::new();
        let mut input = Record::new();
        input.insert("label".into(), json!("09:00"));
        rt.insert(&*store, &input, Some(tenant)).unwrap();

        let mut audit = Recorder::default();
        let page = rt
            .list_audited(&*store, Some(tenant), vec![], &[], None, &mut audit)
            .unwrap();
        assert_eq!(page.items.len(), 1);
        assert!(audit.0.is_empty());
    }

    #[test]
    fn mnc_021_a_find_of_a_phi_model_names_the_row() {
        let rt = phi_runtime();
        let store = InMemoryModelStore::new();
        let tenant = TenantId::new();
        let id = seed(&rt, &store, tenant, "Ada");

        let mut audit = Recorder::default();
        assert!(rt
            .find_audited(&*store, id, Some(tenant), &mut audit)
            .unwrap()
            .is_some());
        // A miss still names the resource that was asked for, with zero rows.
        let missing = Uuid::new_v4();
        assert!(rt
            .find_audited(&*store, missing, Some(tenant), &mut audit)
            .unwrap()
            .is_none());
        assert_eq!(
            audit.0,
            vec![
                ReadRecord {
                    model: "Patient".into(),
                    resource: format!("Patient:{id}"),
                    rows: 1,
                },
                ReadRecord {
                    model: "Patient".into(),
                    resource: format!("Patient:{missing}"),
                    rows: 0,
                },
            ]
        );
    }

    #[test]
    fn mnc_021_a_refused_read_record_fails_the_read() {
        let rt = phi_runtime();
        let store = InMemoryModelStore::new();
        let tenant = TenantId::new();
        let id = seed(&rt, &store, tenant, "Ada");

        let err = rt
            .find_audited(&*store, id, Some(tenant), &mut Refusing)
            .unwrap_err();
        assert!(
            err.public_message.contains("audit chain refused"),
            "{}",
            err.public_message
        );
        let err = rt
            .list_audited(&*store, Some(tenant), vec![], &[], None, &mut Refusing)
            .unwrap_err();
        assert!(
            err.public_message.contains("audit chain refused"),
            "{}",
            err.public_message
        );
    }
}
