//! MNC-019 (HIPAA 164.312(a)(2)(iv)): the appointments PHI lane, proven at the
//! layer that owns it.
//!
//! `kelson-appointments-contract` sets `[lib] test = false`, so these run as an
//! integration target. The claim has two halves and a test that checks one of
//! them is how an "encryption" feature ships as a plaintext column: a name that
//! READS back is no evidence that it STAYS sealed.

use eghil_appointments_contract::{
    appointment_model, Appointment, AppointmentStatus, AppointmentStore,
};
use eghil_foundation::TenantId;
use eghil_models::{ListOpts, ModelStore, Record, UnauditedReads};
use std::sync::Arc;
use uuid::Uuid;

fn ram_store(key: [u8; eghil_tokens::KEY_LEN]) -> (AppointmentStore, Arc<dyn ModelStore>) {
    let backend: Arc<dyn ModelStore> = eghil_models::InMemoryModelStore::new();
    let store = AppointmentStore::with_phi_key(backend.clone(), key);
    (store, backend)
}

fn booked(patient: &str) -> Appointment {
    Appointment {
        id: Uuid::now_v7(),
        tenant: TenantId::new(),
        patient: patient.to_string(),
        slot: "2026-11-15T10:00:00Z".to_string(),
        status: AppointmentStatus::Booked,
        version: 1,
        principal: None,
    }
}

/// The raw backend, bypassing the store's runtime: what actually rests.
fn raw_row(backend: &Arc<dyn ModelStore>, tenant: TenantId) -> Record {
    let page = backend
        .list(
            &appointment_model(),
            Some(tenant),
            &[],
            &ListOpts::default(),
        )
        .expect("raw read");
    page.items.into_iter().next().expect("one row")
}

/// The name never reaches the stored column, and the store still hands it back
/// to the application — both halves of the finding, in one test.
#[test]
fn mnc_019_the_name_never_rests_in_the_clear_but_the_store_reads_it_back() {
    let (store, backend) = ram_store([1u8; eghil_tokens::KEY_LEN]);
    let appointment = store.insert(booked("Ada Lovelace")).unwrap();
    assert_eq!(appointment.patient, "Ada Lovelace", "the write opens back");

    let stored = raw_row(&backend, appointment.tenant);
    let column = stored["patient"].as_str().expect("a string column");
    assert!(
        !column.contains("Ada"),
        "the stored column carries the name in the clear: {column}"
    );
    assert!(
        column.starts_with("eyJ"),
        "the stored column is the base64 envelope, not raw bytes: {column}"
    );
    assert_eq!(
        store.list(appointment.tenant, &mut UnauditedReads).unwrap()[0].patient,
        "Ada Lovelace",
        "the read path opens the envelope"
    );
}

/// A wrong key refuses; it does not guess. Fail-closed reads are what make the
/// envelope's authentication worth having.
#[test]
fn mnc_019_a_store_with_another_key_cannot_open_the_row() {
    let (store, backend) = ram_store([2u8; eghil_tokens::KEY_LEN]);
    let tenant = store.insert(booked("Ada Lovelace")).unwrap().tenant;
    let other = AppointmentStore::with_phi_key(backend, [3u8; eghil_tokens::KEY_LEN]);
    assert!(
        other.list(tenant, &mut UnauditedReads).is_err(),
        "a foreign key must fail closed, never return a wrong name"
    );
}

/// `principal_id` is the nullable companion of an encrypted row (MNC-020): an
/// unlinked owner stores as null and reads back as none, so the row stays on
/// the tenant-wide staff read instead of claiming an owner.
#[test]
fn mnc_019_a_nullable_column_holds_null_and_the_row_still_round_trips() {
    let (store, backend) = ram_store([4u8; eghil_tokens::KEY_LEN]);
    let appointment = store.insert(booked("Ada Lovelace")).unwrap();
    assert!(appointment.principal.is_none());
    let stored = raw_row(&backend, appointment.tenant);
    assert!(
        stored.get("principal_id").is_none() || stored["principal_id"].is_null(),
        "an unlinked owner is null at rest, not an empty string"
    );
}
