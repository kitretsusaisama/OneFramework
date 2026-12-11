//! The published generation and the cell that holds it (ADR 0028 §1).
//!
//! `RwLock<Arc<RuntimeSnapshot>>` is the swap mechanism root ADR 0015 §3 names
//! as the default: the fork already proves the clone-before-await property with
//! it, `arc_swap` would spend a direct-external slot on an unbudgeted
//! benchmark (D-62), and nothing here needs more than an atomic pointer swap
//! under a lock that readers rarely contend.
//!
//! The cell never invents a generation and never overwrites one in place:
//! publication is compare-and-set on `generation`, so a stale or duplicate
//! candidate is refused and the active set keeps serving (RUN-001, RUN-003).
//! Rollback is not a rewind — the control plane publishes a *newer* generation
//! that carries older revisions.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, RwLock, Weak};
use std::time::{Duration, Instant};

use crate::snapshot::{
    Generation, RuntimeSnapshot, SnapshotError, SnapshotHash, MAX_DRAIN_SECONDS,
    MAX_RETAINED_GENERATIONS,
};

/// Why a publication was refused. In every case the active generation is
/// untouched, which is the property RUN-001 and RUN-003 state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishError {
    /// The candidate does not advance the generation: it is stale, or it
    /// repeats a generation already published.
    Stale {
        active: Generation,
        desired: Generation,
    },
    /// The candidate is not a publishable set.
    Invalid(SnapshotError),
}

impl fmt::Display for PublishError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PublishError::Stale { active, desired } => write!(
                f,
                "candidate generation {desired} does not advance the active generation {active}"
            ),
            PublishError::Invalid(error) => write!(f, "candidate refused: {error}"),
        }
    }
}

impl std::error::Error for PublishError {}

impl From<SnapshotError> for PublishError {
    fn from(error: SnapshotError) -> Self {
        PublishError::Invalid(error)
    }
}

/// One retired generation, kept listed for triage while the ceilings allow.
#[derive(Debug, Clone)]
pub struct RetiredGeneration {
    pub generation: Generation,
    pub hash: SnapshotHash,
    pin: Weak<RuntimeSnapshot>,
    retired_at: Instant,
}

impl RetiredGeneration {
    /// True while any request still holds this generation. The ceilings bound
    /// the *list*, never the pinned state: a retired generation disappears
    /// from triage before it can disappear from a live pin (RUN-005).
    pub fn still_pinned(&self) -> bool {
        self.pin.upgrade().is_some()
    }

    pub fn age(&self) -> Duration {
        self.retired_at.elapsed()
    }
}

#[derive(Debug)]
struct Published {
    active: Arc<RuntimeSnapshot>,
    retired: VecDeque<RetiredGeneration>,
}

/// RAII pin guard over a published generation (`Arc<RuntimeSnapshot>`).
pub type PinGuard = Arc<RuntimeSnapshot>;

/// The single publication point for the serving process.
#[derive(Debug)]
pub struct SnapshotCell {
    state: RwLock<Published>,
}

impl SnapshotCell {
    /// Start serving `first`, which must be a valid generation (never the
    /// unpublished `Generation::ZERO`).
    pub fn new(first: Arc<RuntimeSnapshot>) -> Result<Self, PublishError> {
        first.validate()?;
        Ok(Self {
            state: RwLock::new(Published {
                active: first,
                retired: VecDeque::new(),
            }),
        })
    }

    /// The pin-once-at-entry acquisition: an `Arc` clone, taken before any
    /// await, that cannot change underneath the holder.
    pub fn pin(&self) -> PinGuard {
        Arc::clone(
            &self
                .state
                .read()
                .expect("the snapshot cell is never held across a panic point")
                .active,
        )
    }

    /// Alias for [`Self::pin`] emphasizing the RAII guard role.
    pub fn pin_guard(&self) -> PinGuard {
        self.pin()
    }

    pub fn generation(&self) -> Generation {
        self.pin().generation
    }

    /// Compare-and-set publication: one `Arc` swap, and only for a candidate
    /// that validates and strictly advances the active generation.
    pub fn publish(&self, candidate: Arc<RuntimeSnapshot>) -> Result<Generation, PublishError> {
        candidate.validate()?;
        let mut state = self
            .state
            .write()
            .expect("the snapshot cell is never held across a panic point");
        let active = state.active.generation;
        if candidate.generation.value() <= active.value() {
            return Err(PublishError::Stale {
                active,
                desired: candidate.generation,
            });
        }
        let retired = RetiredGeneration {
            generation: active,
            hash: state.active.hash(),
            pin: Arc::downgrade(&state.active),
            retired_at: Instant::now(),
        };
        state.retired.push_back(retired);
        while state.retired.len() > MAX_RETAINED_GENERATIONS {
            state.retired.pop_front();
        }
        let published = candidate.generation;
        state.active = candidate;
        Ok(published)
    }

    /// The retired generations still listed, newest last.
    pub fn retained(&self) -> Vec<RetiredGeneration> {
        self.state
            .read()
            .expect("the snapshot cell is never held across a panic point")
            .retired
            .iter()
            .map(|entry| RetiredGeneration {
                generation: entry.generation,
                hash: entry.hash.clone(),
                pin: entry.pin.clone(),
                retired_at: entry.retired_at,
            })
            .collect()
    }

    /// Drop retired entries older than `horizon`, returning how many went.
    ///
    /// [`MAX_DRAIN_SECONDS`] is the production ceiling; taking the horizon as a
    /// parameter keeps the drain policy checkable without sleeping.
    pub fn prune_drained(&self, horizon: Duration) -> usize {
        let mut state = self
            .state
            .write()
            .expect("the snapshot cell is never held across a panic point");
        let before = state.retired.len();
        state.retired.retain(|entry| {
            let age = entry.retired_at.elapsed();
            age < horizon && age < Duration::from_secs(MAX_DRAIN_SECONDS)
        });
        before - state.retired.len()
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use crate::snapshot::{ConfigRevision, RouteRevision};

    use super::*;

    /// A snapshot whose digests encode its own generation, so a reader can tell
    /// whether it ever observed a mixed set.
    fn generation_snapshot(value: u64) -> Arc<RuntimeSnapshot> {
        let digest = format!("{:0>2x}", value).repeat(32);
        Arc::new(RuntimeSnapshot::new(
            Generation::new(value),
            RouteRevision {
                manifests_hash: digest.clone(),
                artifact_digest: digest.clone(),
            },
            ConfigRevision {
                version: value,
                hash: digest,
            },
            eghil_foundation::FeatureRevision(value),
            eghil_foundation::AuthorizationRevision(value),
            crate::snapshot::ModulePins::default(),
        ))
    }

    /// Every field of a pinned snapshot must belong to one generation.
    fn assert_coherent(snapshot: &RuntimeSnapshot) {
        let expected = format!("{:0>2x}", snapshot.generation.value()).repeat(32);
        assert_eq!(
            snapshot.routes.manifests_hash, expected,
            "a pinned generation must never mix revisions"
        );
        assert_eq!(snapshot.routes.artifact_digest, expected);
        assert_eq!(snapshot.config.hash, expected);
        assert_eq!(snapshot.config.version, snapshot.generation.value());
    }

    #[test]
    fn boot_refuses_an_unpublished_generation() {
        let zero = generation_snapshot(0);
        assert!(matches!(
            SnapshotCell::new(zero),
            Err(PublishError::Invalid(SnapshotError::Invalid(_)))
        ));
        let mut hollow = RuntimeSnapshot::new(
            Generation::FIRST,
            RouteRevision {
                manifests_hash: String::new(),
                artifact_digest: "b".repeat(64),
            },
            ConfigRevision {
                version: 1,
                hash: "c".repeat(64),
            },
            eghil_foundation::FeatureRevision(1),
            eghil_foundation::AuthorizationRevision(1),
            crate::snapshot::ModulePins::default(),
        );
        hollow.routes.artifact_digest = "d".repeat(64);
        assert!(SnapshotCell::new(Arc::new(hollow)).is_err());
    }

    #[test]
    fn a_stale_or_duplicate_candidate_leaves_active_unchanged() {
        let cell = SnapshotCell::new(generation_snapshot(5)).expect("boot");
        for candidate in [generation_snapshot(3), generation_snapshot(5)] {
            let error = cell
                .publish(candidate)
                .expect_err("a non-advancing candidate is refused");
            assert!(matches!(error, PublishError::Stale { .. }), "{error}");
            assert_eq!(cell.generation(), Generation::new(5));
            assert!(cell.retained().is_empty(), "a refusal retires nothing");
        }
        assert_eq!(
            cell.publish(generation_snapshot(6)).ok(),
            Some(Generation::new(6))
        );
        assert_eq!(cell.generation(), Generation::new(6));
    }

    #[test]
    fn an_invalid_candidate_is_refused_before_it_can_publish() {
        let cell = SnapshotCell::new(generation_snapshot(1)).expect("boot");
        assert!(matches!(
            cell.publish(generation_snapshot(0)),
            Err(PublishError::Invalid(_))
        ));
        assert_eq!(cell.generation(), Generation::FIRST);
    }

    #[test]
    fn readers_only_ever_observe_one_complete_generation() {
        let cell = Arc::new(SnapshotCell::new(generation_snapshot(1)).expect("boot"));
        let mut readers = Vec::new();
        for _ in 0..6 {
            let cell = Arc::clone(&cell);
            readers.push(thread::spawn(move || {
                let mut last = 0;
                for _ in 0..2_000 {
                    let pinned = cell.pin();
                    assert_coherent(&pinned);
                    assert!(
                        pinned.generation.value() >= last,
                        "a reader never travels backwards in generations"
                    );
                    last = pinned.generation.value();
                }
                last
            }));
        }
        for value in 2..=8 {
            cell.publish(generation_snapshot(value)).expect("advance");
        }
        for reader in readers {
            assert!(reader.join().is_ok());
        }
        assert_eq!(cell.generation(), Generation::new(8));
    }

    #[test]
    fn the_triage_table_is_bounded_and_live_pins_survive_it() {
        let cell = SnapshotCell::new(generation_snapshot(1)).expect("boot");
        let held = cell.pin();
        assert_coherent(&held);
        for value in 2..=4 {
            cell.publish(generation_snapshot(value)).expect("advance");
        }
        let retained = cell.retained();
        assert!(
            retained
                .iter()
                .any(|entry| entry.generation == Generation::FIRST && entry.still_pinned()),
            "a retired generation a request still pins must report that it is pinned"
        );
        assert!(
            retained
                .iter()
                .any(|entry| entry.generation == Generation::new(2) && !entry.still_pinned()),
            "an unpinned retired generation must report that it is gone"
        );

        for value in 5..=12 {
            cell.publish(generation_snapshot(value)).expect("advance");
        }
        let retained = cell.retained();
        assert_eq!(
            retained.len(),
            MAX_RETAINED_GENERATIONS,
            "the triage table is capped at MAX_RETAINED_GENERATIONS"
        );
        let mut generations: Vec<Generation> = retained.iter().map(|e| e.generation).collect();
        generations.sort_unstable();
        generations.dedup();
        assert_eq!(
            generations.len(),
            MAX_RETAINED_GENERATIONS,
            "no generation is listed twice"
        );
        assert!(
            !cell
                .retained()
                .iter()
                .any(|entry| entry.generation == Generation::FIRST),
            "generation 1 left the *list*: the ceiling bounds triage, not the pin"
        );
        assert_eq!(held.generation, Generation::FIRST);
        assert_coherent(&held);

        drop(held);
        let pruned = cell.prune_drained(Duration::ZERO);
        assert_eq!(pruned, MAX_RETAINED_GENERATIONS);
        assert!(
            cell.retained().is_empty(),
            "the drain ceiling bounds the list"
        );
        assert_eq!(
            cell.generation(),
            Generation::new(12),
            "active never drains"
        );

        let pinned = cell.pin();
        assert_eq!(cell.prune_drained(Duration::from_secs(60 * 60)), 0);
        assert_eq!(pinned.generation, Generation::new(12));
    }

    #[cfg(feature = "loom")]
    #[test]
    fn loom_feature_seed_concurrent_publish_and_pin_never_regresses() {
        let cell = Arc::new(SnapshotCell::new(generation_snapshot(1)).expect("boot"));
        let reader_cell = Arc::clone(&cell);
        let reader = thread::spawn(move || {
            let mut prev = 1;
            for _ in 0..64 {
                let pinned = reader_cell.pin();
                assert_coherent(&pinned);
                assert!(pinned.generation.value() >= prev);
                prev = pinned.generation.value();
            }
        });
        for g in 2..=6 {
            cell.publish(generation_snapshot(g)).expect("advance");
        }
        reader.join().expect("reader thread");
    }

    #[cfg(feature = "loom")]
    #[test]
    fn loom_concurrent_writers_cas_and_readers_stay_coherent() {
        let cell = Arc::new(SnapshotCell::new(generation_snapshot(1)).expect("boot"));
        let mut handles = Vec::new();
        for _ in 0..4 {
            let c = Arc::clone(&cell);
            handles.push(thread::spawn(move || {
                for _ in 0..64 {
                    let pin = c.pin();
                    assert_coherent(&pin);
                    let _ = c.retained();
                }
            }));
        }
        for writer_id in 0..2 {
            let c = Arc::clone(&cell);
            handles.push(thread::spawn(move || {
                let mut accepted = 0usize;
                for g in 2..=12 {
                    if c.publish(generation_snapshot(g)).is_ok() {
                        accepted += 1;
                    }
                }
                let _ = (writer_id, accepted);
            }));
        }
        for h in handles {
            h.join().expect("thread");
        }
        assert_eq!(cell.generation(), Generation::new(12));
    }
}
