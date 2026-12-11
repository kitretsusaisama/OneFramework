//! MNC-018 (unbounded reads): the tenant-wide appointment reads, proven at the
//! layer that owns them.
//!
//! The finding: `count` listed every row and `list()` fell back unbounded when
//! page parameters were absent, so memory grew with the hospital's history on
//! every read. The fix clamps the unpaged `list` to the framework's default
//! page and makes `count` a count. Both halves need a test that the OTHER
//! half cannot fake: a clamp that silently drops rows and a count that just
//! reports the page size are the two ways this "fix" ships broken.

use eghil_appointments_contract::{Appointment, AppointmentStatus, AppointmentStore};
use eghil_foundation::TenantId;
use eghil_models::{InMemoryModelStore, ModelStore, UnauditedReads};
use std::sync::Arc;
use uuid::Uuid;

fn store() -> AppointmentStore {
    let backend: Arc<dyn ModelStore> = InMemoryModelStore::new();
    AppointmentStore::with_phi_key(backend, [9u8; eghil_tokens::KEY_LEN])
}

fn booked_in(tenant: TenantId) -> Appointment {
    Appointment {
        id: Uuid::now_v7(),
        tenant,
        patient: format!("Patient-{}", Uuid::now_v7()),
        slot: "2026-12-01T09:00:00Z".to_string(),
        status: AppointmentStatus::Booked,
        version: 1,
        principal: None,
    }
}

fn seed(store: &AppointmentStore, tenant: TenantId, rows: u32) {
    for _ in 0..rows {
        store.insert(booked_in(tenant)).expect("seeded insert");
    }
}

/// The clamp IS the framework default page: pin its value so a silent raise of
/// `PageReq::default` cannot quietly re-widen the unbounded read.
#[test]
fn mnc_018_the_default_page_clamp_is_the_framework_default_of_twenty_five() {
    assert_eq!(
        eghil_query::PageReq::default().per_page,
        25,
        "the unpaged list's clamp must be the framework default page"
    );
}

/// `list` without page parameters never hands back more than one default page,
/// no matter how many rows the tenant holds.
#[test]
fn mnc_018_the_unpaged_list_returns_at_most_the_default_page_clamp() {
    let store = store();
    let tenant = TenantId::new();
    seed(&store, tenant, 30);

    let rows = store
        .list(tenant, &mut UnauditedReads)
        .expect("tenant read");
    assert_eq!(
        rows.len(),
        eghil_query::PageReq::default().per_page as usize,
        "a 30-row tenant must yield exactly one default page, not every row"
    );
}

/// The clamp is a PAGE, not a DELETE: a caller that asks for the second page
/// still reaches the rows the first page did not return, and the paged read
/// reports the whole window.
#[test]
fn mnc_018_paging_through_the_tenant_reaches_every_row_the_clamp_withheld() {
    let store = store();
    let tenant = TenantId::new();
    seed(&store, tenant, 30);

    let mut seen: Vec<Uuid> = Vec::new();
    for page_no in 1..=2 {
        let page = store
            .list_paged(
                tenant,
                eghil_query::PageReq {
                    page: page_no,
                    per_page: 25,
                },
                &mut UnauditedReads,
            )
            .expect("paged read");
        assert_eq!(
            page.total,
            Some(30),
            "page {page_no} must report the tenant's total, not the page size"
        );
        seen.extend(page.items.iter().map(|a| a.id));
    }
    seen.sort();
    seen.dedup();
    assert_eq!(
        seen.len(),
        30,
        "the two pages together must cover the tenant"
    );
}

/// The count comes from a COUNT, not from the rows: a tenant holding 30 rows
/// counts 30 even though the unpaged list clamps to 25. If `count` were
/// derived from the clamped page it would answer 25 — the silent undercount
/// that makes "how many appointments do we have?" lie on a busy hospital.
#[test]
fn mnc_018_the_count_comes_from_a_count_not_from_the_clamped_rows() {
    let store = store();
    let tenant = TenantId::new();
    seed(&store, tenant, 30);

    let listed = store
        .list(tenant, &mut UnauditedReads)
        .expect("tenant read");
    let counted = store
        .count(tenant, &mut UnauditedReads)
        .expect("tenant count");
    assert_eq!(listed.len(), 25, "precondition: the list is clamped");
    assert_eq!(
        counted, 30,
        "the count must reflect every row, not the clamped page the list returned"
    );
}

/// Count is tenant-scoped: another tenant's history is not this tenant's
/// number. The clamp fix must not have widened the read either.
#[test]
fn mnc_018_the_count_stays_inside_its_tenant() {
    let store = store();
    let here = TenantId::new();
    let there = TenantId::new();
    seed(&store, here, 4);
    seed(&store, there, 11);

    assert_eq!(store.count(here, &mut UnauditedReads).expect("count"), 4);
    assert_eq!(
        store.list(here, &mut UnauditedReads).expect("list").len(),
        4
    );
    // The model is real: the other tenant really holds its 11 rows.
    assert_eq!(store.count(there, &mut UnauditedReads).expect("count"), 11);
}

/// Empty tenant: the clamp changes nothing about a read that has no rows, and
/// the count is zero rather than a fallback to the page size.
#[test]
fn mnc_018_an_empty_tenant_lists_nothing_and_counts_zero() {
    let store = store();
    let tenant = TenantId::new();
    assert!(store
        .list(tenant, &mut UnauditedReads)
        .expect("empty read")
        .is_empty());
    assert_eq!(
        store
            .count(tenant, &mut UnauditedReads)
            .expect("empty count"),
        0
    );
}
