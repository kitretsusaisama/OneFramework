//! Resource ownership ledger (KAF-001 P6.2).
//!
//! Synchronous ownership *bookkeeping* only, so it lives in the kernel: ADR-0051
//! keeps `crates/kernel` free of async and IO. Executing `async fn dispose()`
//! against what is recorded here is the application engine's job.
//!
//! The invariant this file exists to make un-skippable is that every acquired
//! resource has exactly one owner and a recorded release, so that "we dropped
//! it, presumably" is replaced by a report that can be asserted in a test.

use std::collections::HashMap;

use crate::error::AppError;
use crate::lifecycle::state::AppState;

/// Handle for one owned acquisition. Monotonic per ledger, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ResourceId(pub u64);

/// What owns a resource. Required on every acquisition: an unowned resource is
/// the leak this ledger is meant to make impossible.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum OwnerKind {
    /// Owned by the application instance itself; released during `Stopping`.
    Application,
    /// Owned by one provider; released in provider-shutdown order.
    Provider(String),
    /// Owned by an application scope (DI scope, tenant scope).
    Scope(String),
    /// Owned by one request; released when the request scope closes.
    Request(String),
    /// Owned by a background task; released when the task is joined or cancelled.
    Task(String),
}

impl OwnerKind {
    /// Stable name for diagnostics and ownership assertions.
    pub fn owner_name(&self) -> &str {
        match self {
            Self::Application => "application",
            Self::Provider(n) | Self::Scope(n) | Self::Request(n) | Self::Task(n) => n.as_str(),
        }
    }

    /// Teardown grouping: a resource is only released together with its owner.
    pub fn is_request_scoped(&self) -> bool {
        matches!(self, Self::Request(_))
    }
}

/// One recorded acquisition and, once released, its release.
#[derive(Debug, Clone)]
pub struct Acquisition {
    pub id: ResourceId,
    pub owner: OwnerKind,
    /// What was acquired, e.g. `database.pool`, `queue.consumer`.
    pub kind: String,
    /// Human-addressable identity, distinct from `kind` when several exist.
    pub label: String,
    /// Order of acquisition within the ledger; disposal is the reverse.
    pub sequence: u64,
    /// Resources that must be disposed *after* this one.
    pub depends_on: Vec<ResourceId>,
    /// Whether a disposer is owed. A resource acquired without disposal need
    /// records `false` deliberately; leaving it unset is not permitted.
    pub disposal_required: bool,
    pub released: bool,
    pub release_sequence: Option<u64>,
}

/// One resource still held when its owner reached a terminal state.
///
/// The label is carried deliberately: kind and owner alone cannot distinguish
/// two pools held by the same provider, which is exactly the case an operator
/// needs to act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeakedResource {
    pub id: ResourceId,
    pub kind: String,
    pub label: String,
    pub owner: String,
}

/// Resources still held when an owner reached a terminal state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeakReport {
    pub outstanding: Vec<LeakedResource>,
}

impl LeakReport {
    pub fn is_clean(&self) -> bool {
        self.outstanding.is_empty()
    }

    /// Deterministic, actionable description for diagnostics and test failure.
    pub fn describe(&self) -> String {
        if self.outstanding.is_empty() {
            return "no leaked resources".to_string();
        }
        let items: Vec<String> = self
            .outstanding
            .iter()
            .map(|leak| {
                format!(
                    "#{} {} `{}` owned by {}",
                    leak.id.0, leak.kind, leak.label, leak.owner
                )
            })
            .collect();
        format!("{} leaked resource(s): {}", items.len(), items.join(", "))
    }
}

/// Ledger of acquisitions for one application instance.
#[derive(Debug, Default)]
pub struct ResourceLedger {
    next_sequence: u64,
    entries: HashMap<ResourceId, Acquisition>,
}

impl ResourceLedger {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record an acquisition. Fails when the owner is unnamed or a declared
    /// dependency is unknown or already released — a dependency that has been
    /// released cannot keep the dependent alive.
    pub fn acquire(
        &mut self,
        owner: OwnerKind,
        kind: impl Into<String>,
        label: impl Into<String>,
        depends_on: Vec<ResourceId>,
        disposal_required: bool,
    ) -> Result<ResourceId, AppError> {
        if owner.owner_name().is_empty() {
            return Err(AppError::validation(
                "resource acquisition refused: owner name is empty",
            ));
        }
        let kind = kind.into();
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        let id = ResourceId(sequence);
        for dep in &depends_on {
            match self.entries.get(dep) {
                None => {
                    return Err(AppError::not_found(format!(
                        "resource dependency not acquired: dependency {dep:?} for kind {kind:?}"
                    )))
                }
                Some(entry) if entry.released => {
                    return Err(AppError::conflict(format!(
                        "resource dependency already released: dependency {dep:?} for kind {kind:?}"
                    )))
                }
                Some(_) => {}
            }
        }
        self.entries.insert(
            id,
            Acquisition {
                id,
                owner,
                kind,
                label: label.into(),
                sequence,
                depends_on,
                disposal_required,
                released: false,
                release_sequence: None,
            },
        );
        Ok(id)
    }

    /// Record a release. Refuses a second release of the same id and refuses to
    /// release while a still-held dependent exists, which is what makes cleanup
    /// order a checked property rather than a convention.
    pub fn release(&mut self, id: ResourceId) -> Result<Acquisition, AppError> {
        let blockers: Vec<ResourceId> = self
            .entries
            .values()
            .filter(|e| !e.released && e.depends_on.contains(&id))
            .map(|e| e.id)
            .collect();
        if !blockers.is_empty() {
            return Err(AppError::conflict(format!(
                "resource {id:?} still has outstanding dependents {blockers:?}; release them first"
            )));
        }
        let entry = self
            .entries
            .get_mut(&id)
            .ok_or_else(|| AppError::not_found(format!("unknown resource {id:?}")))?;
        if entry.released {
            return Err(AppError::conflict(format!(
                "resource {id:?} already released at sequence {:?}",
                entry.release_sequence
            )));
        }
        let sequence = self.next_sequence;
        self.next_sequence += 1;
        entry.released = true;
        entry.release_sequence = Some(sequence);
        Ok(entry.clone())
    }

    pub fn get(&self, id: ResourceId) -> Option<&Acquisition> {
        self.entries.get(&id)
    }

    pub fn is_released(&self, id: ResourceId) -> bool {
        self.entries.get(&id).is_some_and(|e| e.released)
    }

    /// Resources still held, in acquisition order.
    pub fn outstanding(&self) -> Vec<&Acquisition> {
        let mut v: Vec<&Acquisition> = self.entries.values().filter(|e| !e.released).collect();
        v.sort_by_key(|e| e.sequence);
        v
    }

    pub fn outstanding_for_owner(&self, owner: &OwnerKind) -> Vec<&Acquisition> {
        self.outstanding()
            .into_iter()
            .filter(|e| &e.owner == owner)
            .collect()
    }

    /// Disposal order for the resources currently held.
    ///
    /// `X depends_on D` means D must outlive X, so D disposes *after* X: this is
    /// a reverse-topological order over the dependency graph. Ties break on
    /// descending acquisition sequence, so two runs over the same ledger agree
    /// exactly.
    ///
    /// Infallible, and the ordering is guaranteed to terminate, because a cycle
    /// cannot be built: [`ResourceLedger::acquire`] requires every declared
    /// dependency to already exist and still be held, so a dependency edge always
    /// points from a higher acquisition sequence to a lower one. Detecting a cycle
    /// here would be unreachable code; the invariant is proved at the boundary
    /// instead.
    pub fn disposal_order(&self) -> Vec<ResourceId> {
        let held = self.outstanding();
        let sequence_of: HashMap<ResourceId, u64> =
            held.iter().map(|e| (e.id, e.sequence)).collect();
        // Count, per resource, how many still-held resources depend on it. A
        // resource may be disposed only when that count reaches zero.
        let mut dependents: HashMap<ResourceId, usize> = held
            .iter()
            .map(|e| (e.id, 0usize))
            .collect();
        for e in &held {
            for dep in &e.depends_on {
                if let Some(count) = dependents.get_mut(dep) {
                    *count += 1;
                }
            }
        }
        let mut ready: Vec<ResourceId> = dependents
            .iter()
            .filter(|(_, count)| **count == 0)
            .map(|(id, _)| *id)
            .collect();
        let mut order = Vec::with_capacity(held.len());
        while !ready.is_empty() {
            let pick = *ready
                .iter()
                .max_by_key(|id| sequence_of.get(id).copied().unwrap_or(0))
                .expect("ready is non-empty");
            ready.retain(|id| *id != pick);
            order.push(pick);
            let entry = &self.entries[&pick];
            for dep in &entry.depends_on {
                if let Some(count) = dependents.get_mut(dep) {
                    *count -= 1;
                    if *count == 0 {
                        ready.push(*dep);
                    }
                }
            }
        }
        debug_assert_eq!(
            order.len(),
            held.len(),
            "an acyclic ledger must fully order every held resource"
        );
        order
    }

    /// Resources still held at a terminal application state.
    pub fn leak_report(&self, state: AppState) -> LeakReport {
        if !state.is_terminal() {
            return LeakReport::default();
        }
        LeakReport {
            outstanding: self
                .outstanding()
                .into_iter()
                .map(|e| LeakedResource {
                    id: e.id,
                    kind: e.kind.clone(),
                    label: e.label.clone(),
                    owner: e.owner.owner_name().to_string(),
                })
                .collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
