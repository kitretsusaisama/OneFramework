//! MNC-011 (S-011b): a slot's capacity is ONE live BOOKED appointment, and the
//! scarce resource is the slot — not the (patient, slot) pair.
//!
//! Three surfaces must agree or the fix is half a fix:
//!
//! 1. the **manifest probe rule** (`unique:Appointment,slot,status=booked`)
//!    answered by [`keel_models::StoreProbe`] over the model store;
//! 2. the **domain guard** ([`AppointmentStore::has_conflict`]) the book
//!    handler consults before dispatch;
//! 3. the **schema's arbiter** — the partial unique index (pg) / generated
//!    columns (MySQL) that turns a probe-then-insert race winner collision
//!    into 23505/1062, mapped to CONFLICT by the dialect model stores.
//!
//! Surface 3 needs a live engine and is proven by `modelstore_conformance`
//! (`unique_index_blocks_double_booking`) and the `pg_modelstore` pair; the
//! lanes here cover surfaces 1 and 2 in-process, including the two halves the
//! old row missed: a cancelled booking used to BLOCK the slot forever (the
//! rule was status-blind), and two different patients used to be able to HOLD
//! it at once (the guard was keyed on the pair).

use std::sync::Arc;

use keel_appointments_contract::{appointment_model, Appointment, AppointmentStore};
use keel_foundation::TenantId;
use keel_models::{InMemoryModelStore, ModelProbe, ModelStore, StoreProbe, UnauditedReads};
use uuid::Uuid;

const SLOT: &str = "2026-09-01T10:00Z";
/// The rule's literal where pair: `unique:Appointment,slot,status=booked`.
fn booked_where() -> (String, String) {
    ("status".to_string(), "booked".to_string())
}

/// A probe over the same backend the domain store writes through — the boot
/// wiring in one pair of lines.
fn fixture() -> (
    Arc<InMemoryModelStore>,
    AppointmentStore,
    StoreProbe,
    TenantId,
) {
    let backend = InMemoryModelStore::new();
    let tenant = TenantId::new();
    let store = AppointmentStore::new(backend.clone());
    let probe = StoreProbe::new(appointment_model(), backend.clone());
    (backend, store, probe, tenant)
}

fn booking(tenant: TenantId, patient: &str, slot: &str) -> Appointment {
    Appointment {
        id: Uuid::now_v7(),
        tenant,
        patient: patient.to_string(),
        slot: slot.to_string(),
        status: keel_appointments_contract::AppointmentStatus::Booked,
        version: 1,
        principal: None,
    }
}

#[test]
fn mnc_011_a_second_patient_cannot_take_a_held_slot_on_either_guard() {
    let (_backend, store, probe, tenant) = fixture();
    store.insert(booking(tenant, "A. Patient", SLOT)).unwrap();

    // The manifest rule's probe: slot column narrowed by status=booked.
    assert!(
        probe
            .has_row(Some(tenant), "slot", SLOT, &[booked_where()], None,)
            .unwrap(),
        "the probe must answer 'taken' for the slot another patient holds"
    );
    // The domain guard consults the same predicate, keyed on the slot alone.
    assert!(store.has_conflict(tenant, SLOT, &mut UnauditedReads).unwrap());
    // A different slot stays open.
    assert!(!store.has_conflict(tenant, "2026-09-01T11:00Z", &mut UnauditedReads).unwrap());
}

#[test]
fn mnc_011_a_cancelled_booking_frees_the_slot_and_the_status_pair_is_load_bearing() {
    let (_backend, store, probe, tenant) = fixture();

    let held = store
        .insert(booking(tenant, "A. Patient", SLOT))
        .unwrap();

    // Cancel using the exact revision observed when the booking was created.
    // This prevents a stale cancellation from overwriting a concurrent update.
    let (before, cancelled) = store
        .cancel(
            tenant,
            held.id,
            Some(held.version),
            &mut UnauditedReads,
        )
        .unwrap();

    assert_eq!(
        before.version, held.version,
        "cancellation must use the revision originally observed"
    );

    assert_eq!(
        cancelled.status,
        AppointmentStatus::Cancelled,
        "the booking must transition to cancelled"
    );

    assert!(
        cancelled.version > held.version,
        "cancellation must advance the model revision"
    );

    // With the rule's status=booked pair, the slot is open again.
    assert!(
        !probe
            .has_row(Some(tenant), "slot", SLOT, &[booked_where()], None,)
            .unwrap(),
        "a cancelled row must not hold the slot"
    );

    assert!(
        !store
            .has_conflict(tenant, SLOT, &mut UnauditedReads)
            .unwrap(),
        "a cancelled booking must not conflict with a new booking"
    );

    // Without the status predicate, the old status-blind probe would still
    // answer "taken". The status pair is what makes the rule correct.
    assert!(
        probe
            .has_row(Some(tenant), "slot", SLOT, &[], None)
            .unwrap(),
        "the cancelled row still exists: only the status filter frees it"
    );

    // The freed slot must accept a new booking.
    store
        .insert(booking(tenant, "B. Patient", SLOT))
        .expect("a cancelled booking frees the slot for the next patient");
}

#[test]
fn mnc_011_a_trashed_booking_frees_the_slot() {
    let (backend, store, probe, tenant) = fixture();
    let held = store.insert(booking(tenant, "A. Patient", SLOT)).unwrap();
    assert!(
        backend
            .delete(&appointment_model(), held.id, Some(tenant))
            .unwrap(),
        "the soft delete marks the row"
    );

    assert!(
        !probe
            .has_row(Some(tenant), "slot", SLOT, &[], None)
            .unwrap(),
        "the trash veil keeps a deleted row out of the probe"
    );
    assert!(!store.has_conflict(tenant, SLOT, &mut UnauditedReads).unwrap());
}

#[test]
fn mnc_011_slot_capacity_is_scoped_to_the_tenant() {
    let (_backend, store, probe, tenant) = fixture();
    let other = TenantId::new();
    store.insert(booking(tenant, "A. Patient", SLOT)).unwrap();

    // Two clinics may book the same wall-clock instant; capacity is per tenant.
    assert!(
        !probe
            .has_row(Some(other), "slot", SLOT, &[booked_where()], None,)
            .unwrap(),
        "another tenant's probe never sees this tenant's row"
    );
    assert!(!store.has_conflict(other, SLOT, &mut UnauditedReads).unwrap());
    store
        .insert(booking(other, "C. Patient", SLOT))
        .expect("the other tenant books the same slot freely");
    // ...and neither tenant can take the other's slot a second time.
    assert!(store.has_conflict(tenant, SLOT, &mut UnauditedReads).unwrap());
    assert!(store.has_conflict(other, SLOT, &mut UnauditedReads).unwrap());
}
