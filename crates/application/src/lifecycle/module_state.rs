//! RF09 — the ratified adapter between the two component-lifecycle enums.
//!
//! `keel_lifecycle::ModuleState` (the provider/module machine consumed by the
//! host's `/readyz` and module registry) and `kernel::lifecycle::state::
//! LifecycleState` (the canonical component machine, KAF-001 P6.1) both track
//! "one owned component inside a running application". They are not the same
//! machine and must not be aliased, but the host layer has to translate one
//! into the other wherever a module state is published onto the kernel axis.
//!
//! ## The mapping is versioned
//!
//! [`MAPPING_VERSION`] is part of the contract: a persisted or logged mapping
//! consumer that stores the pair must be able to tell which table produced it.
//! Bump it whenever a pair changes.
//!
//! ## The mapping is not transition-preserving, and that is deliberate
//!
//! Two asymmetries are real and are encoded here rather than papered over:
//!
//! * `ModuleState` has **no drain phases**. `LifecycleState::Draining` and
//!   `::Stopping` therefore have no `ModuleState` source, and the reverse
//!   direction refuses them (see [`ModuleToKernelError::NoModuleState`]) instead
//!   of inventing a `Ready` that would claim a draining module still serves.
//! * `ModuleState::Failed` **may still transition to `Stopped`** (a failed
//!   startup can finish teardown), while `LifecycleState::Failed` is terminal.
//!   So a `ModuleState::Failed` module is mapped to `LifecycleState::Failed`
//!   for *observation*, but the kernel machine is not then driven onward: the
//!   module machine remains the authority for that component's teardown.
//!
//! Anything that needs the combined teardown view must therefore ask the module
//! machine, not infer it from the mapped kernel state.

use kernel::lifecycle::state::LifecycleState;
use keel_lifecycle::ModuleState;

/// Version of the mapping table below. Bump on any pair change.
pub const MAPPING_VERSION: u32 = 1;

/// A `LifecycleState` with no `ModuleState` counterpart.
///
/// Returned for the drain tail only. It is an error rather than a fallback
/// because every candidate fallback (`Ready`, `Stopped`) would misreport a
/// module that is still finishing owned work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ModuleToKernelError {
    #[error("lifecycle state {0:?} has no module-state counterpart (drain tail)")]
    NoModuleState(LifecycleState),
}

/// The forward table. Total: every module state has a kernel component state.
pub fn to_kernel(state: ModuleState) -> LifecycleState {
    match state {
        ModuleState::Discovered => LifecycleState::Discovered,
        ModuleState::Validated => LifecycleState::Validated,
        ModuleState::Registered => LifecycleState::Registered,
        ModuleState::Initialized => LifecycleState::Initialized,
        // The one rename: a module that has finished booting and is serving
        // is `Active` on the kernel axis.
        ModuleState::Ready => LifecycleState::Active,
        ModuleState::Degraded => LifecycleState::Degraded,
        ModuleState::Disabled => LifecycleState::Disabled,
        ModuleState::Stopped => LifecycleState::Stopped,
        ModuleState::Failed => LifecycleState::Failed,
    }
}

/// The reverse table. Partial: the drain tail is refused.
pub fn to_module(state: LifecycleState) -> Result<ModuleState, ModuleToKernelError> {
    match state {
        LifecycleState::Discovered => Ok(ModuleState::Discovered),
        LifecycleState::Validated => Ok(ModuleState::Validated),
        LifecycleState::Registered => Ok(ModuleState::Registered),
        LifecycleState::Initialized => Ok(ModuleState::Initialized),
        LifecycleState::Active => Ok(ModuleState::Ready),
        LifecycleState::Degraded => Ok(ModuleState::Degraded),
        LifecycleState::Disabled => Ok(ModuleState::Disabled),
        LifecycleState::Stopped => Ok(ModuleState::Stopped),
        LifecycleState::Failed => Ok(ModuleState::Failed),
        LifecycleState::Draining | LifecycleState::Stopping => {
            Err(ModuleToKernelError::NoModuleState(state))
        }
    }
}

#[cfg(test)]
mod tests {
    //! Model tests for the ratified mapping. Each asserts a behaviour of the
    //! table or of one of the two asymmetries, not merely that a value converts.

    use super::*;

    const ALL_MODULE_STATES: [ModuleState; 9] = [
        ModuleState::Discovered,
        ModuleState::Validated,
        ModuleState::Registered,
        ModuleState::Initialized,
        ModuleState::Ready,
        ModuleState::Degraded,
        ModuleState::Disabled,
        ModuleState::Stopped,
        ModuleState::Failed,
    ];

    const ALL_KERNEL_STATES: [LifecycleState; 11] = [
        LifecycleState::Discovered,
        LifecycleState::Validated,
        LifecycleState::Registered,
        LifecycleState::Initialized,
        LifecycleState::Active,
        LifecycleState::Degraded,
        LifecycleState::Draining,
        LifecycleState::Stopping,
        LifecycleState::Stopped,
        LifecycleState::Disabled,
        LifecycleState::Failed,
    ];

    #[test]
    fn ready_maps_to_active_and_every_other_pair_is_the_identity() {
        use LifecycleState as K;
        assert_eq!(to_kernel(ModuleState::Ready), K::Active);
        // The identity pairs, spelled out so a rename cannot pass unnoticed.
        let identity = [
            (ModuleState::Discovered, K::Discovered),
            (ModuleState::Validated, K::Validated),
            (ModuleState::Registered, K::Registered),
            (ModuleState::Initialized, K::Initialized),
            (ModuleState::Degraded, K::Degraded),
            (ModuleState::Disabled, K::Disabled),
            (ModuleState::Stopped, K::Stopped),
            (ModuleState::Failed, K::Failed),
        ];
        for (module, kernel) in identity {
            assert_eq!(to_kernel(module), kernel, "{module:?}");
            assert_ne!(kernel, K::Active, "only Ready may map to Active");
        }
    }

    #[test]
    fn the_forward_mapping_is_injective() {
        // Two module states may share a kernel state only if one is Ready/Active;
        // the table above maps 9 sources onto 9 targets, so it must be 1:1.
        let mut seen = std::collections::BTreeSet::new();
        for state in ALL_MODULE_STATES {
            assert!(
                seen.insert(to_kernel(state)),
                "{state:?} collides with an earlier module state"
            );
        }
    }

    #[test]
    fn only_the_two_serving_module_states_map_to_kernel_serving_states() {
        for state in ALL_MODULE_STATES {
            assert_eq!(
                state.is_serving(),
                to_kernel(state).is_serving(),
                "{state:?}: serving posture must survive the translation"
            );
        }
    }

    #[test]
    fn the_drain_tail_has_no_module_state_and_is_refused() {
        for state in [LifecycleState::Draining, LifecycleState::Stopping] {
            assert_eq!(
                to_module(state),
                Err(ModuleToKernelError::NoModuleState(state)),
                "{state:?} must not be silently downgraded to a serving module state"
            );
        }
    }

    #[test]
    fn every_other_kernel_state_round_trips() {
        for state in ALL_KERNEL_STATES {
            match to_module(state) {
                Ok(module) => assert_eq!(
                    to_kernel(module),
                    state,
                    "{state:?} must round-trip through the module axis"
                ),
                Err(_) => {
                    assert!(
                        matches!(state, LifecycleState::Draining | LifecycleState::Stopping),
                        "only the drain tail may fail to convert, got {state:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn failed_terminality_flips_across_the_boundary_and_the_module_machine_keeps_the_edge() {
        // Kernel: Failed is terminal, no transition out.
        assert!(LifecycleState::Failed.is_terminal());
        assert!(!LifecycleState::Failed.can_transition_to(LifecycleState::Stopped));

        // Module: Failed can still finish teardown.
        assert!(!ModuleState::Failed.is_terminal());
        assert!(ModuleState::Failed.can_transition_to(ModuleState::Stopped));

        // Both map to the same observed label, so nobody can mistake the
        // difference by looking at the mapped state alone.
        assert_eq!(to_kernel(ModuleState::Failed), LifecycleState::Failed);
    }

    #[test]
    fn a_failed_module_can_observe_as_failed_and_then_stop_without_dissenting() {
        // Drive the module machine through the real transitions, mapping as we go.
        let mut module = ModuleState::Ready;
        module.transition(ModuleState::Failed).unwrap();
        assert_eq!(to_kernel(module), LifecycleState::Failed);

        // Teardown that the kernel machine would refuse still succeeds on the
        // module machine — the adapter never gates that edge.
        module.transition(ModuleState::Stopped).unwrap();
        assert_eq!(to_kernel(module), LifecycleState::Stopped);
    }

    #[test]
    fn the_mapping_wears_its_version() {
        assert_eq!(MAPPING_VERSION, 1, "bump the constant when a pair changes");
    }
}
