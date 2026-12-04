//! Application lifecycle: staged start, readiness, drain, shutdown, disposal.
//!
//! Ownership (ADR-0053): the kernel owns the state tables and the resource
//! ledger; this module owns the async orchestration that drives them. The
//! provider contract is consumed from `keel-lifecycle` — the layer matrix
//! admits `application -> foundation` and forbids the reverse, so the engine
//! cannot delegate to the legacy host.

pub mod contract;
pub mod engine;
pub mod errors;
pub mod module_state;
pub mod stage;
pub mod state_machine;

pub use contract::{BoxFuture, Disposer, LifecyclePolicy};
pub use engine::{disposer, LifecycleEngine, ResourceDisposer, WorkPermit};
pub use errors::{DisposeFailure, LifecycleError};
pub use module_state::{ModuleToKernelError, MAPPING_VERSION};
pub use stage::{Stage, StageEvent, StageOutcome, StageTrace};
pub use state_machine::{
    validate_transition, ApplicationLifecycle, ApplicationState, Compensator,
    LifecycleTransitionError, TransactionalBootCoordinator,
};

/// Converts a kernel cancellation registration into a future.
///
/// ADR-0051 keeps the kernel free of async, so the bridge lives here: the
/// kernel guarantees exactly-once callback delivery, and this turns one
/// delivery into a wakeup. When the token is already cancelled the callback
/// runs inline during `register`, so the future resolves immediately rather
/// than waiting for a signal that has already been sent.
pub async fn wait_cancelled(token: kernel::CancellationToken) {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    let mut sender = Some(sender);
    token.register(move || {
        if let Some(sender) = sender.take() {
            let _ = sender.send(());
        }
    });
    // An Err means every token clone was dropped, so cancellation can no
    // longer arrive; there is nothing left to wait for.
    let _ = receiver.await;
}
