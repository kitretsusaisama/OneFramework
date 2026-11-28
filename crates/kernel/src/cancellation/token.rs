//! Cooperative cancellation token.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

type Callback = Box<dyn FnOnce() + Send + 'static>;

/// Replacement payload resumed when a cancellation callback panicked.
///
/// The original payload cannot be re-raised after `catch_unwind` without
/// capturing it per callback, and re-raising it immediately would skip the
/// remaining callbacks. The failure therefore surfaces as this type: observable,
/// typed, and after every other callback has had its turn.
#[derive(Debug)]
pub struct CancellationCallbackPanic;

impl std::fmt::Display for CancellationCallbackPanic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a cancellation callback panicked; remaining callbacks were run first")
    }
}

impl std::error::Error for CancellationCallbackPanic {}

/// Cooperative cancellation token passed through request contexts and jobs.
///
/// Invariants (KAF-001 P1.2, P6.3):
/// - `cancel()` is monotonic: once cancelled a token is never uncancelled, so a
///   callback registered after cancellation still fires instead of being lost.
/// - Every registered callback runs **exactly once**. Registration and draining
///   both happen under the same lock, which is what makes that atomic;
///   [`CancellationToken::is_cancelled`] stays a lock-free fast path for polling.
/// - Callbacks run on the cancelling thread, in registration order. A panicking
///   callback does not strand the others; its failure is resumed afterwards.
///
/// The async wait is deliberately not here: ADR-0051 keeps the kernel free of
/// async, so the async owner converts these registrations into a future
/// (`application::lifecycle::wait_cancelled`).
#[derive(Debug, Clone)]
pub struct CancellationToken {
    inner: Arc<Inner>,
}

struct Inner {
    cancelled: AtomicBool,
    callbacks: Mutex<Vec<Callback>>,
}

// `Callback` is not `Debug`, so the derived impls are unavailable; the state
// that matters for diagnostics is the flag and how much work is still pending.
impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Inner")
            .field("cancelled", &self.cancelled.load(Ordering::Acquire))
            .field(
                "pending",
                &self.callbacks.lock().map(|g| g.len()).unwrap_or(usize::MAX),
            )
            .finish()
    }
}

impl CancellationToken {
    /// Creates a new uncancelled token.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner {
                cancelled: AtomicBool::new(false),
                callbacks: Mutex::new(Vec::new()),
            }),
        }
    }

    /// Triggers cancellation and runs every registered callback.
    ///
    /// Idempotent: a second call does nothing, because the first call both set
    /// the flag and drained the callbacks under one lock acquisition.
    pub fn cancel(&self) {
        let mut guard = self.lock();
        if self.inner.cancelled.load(Ordering::Acquire) {
            return;
        }
        self.inner.cancelled.store(true, Ordering::Release);
        let pending = std::mem::take(&mut *guard);
        drop(guard);
        Self::run(pending);
    }

    /// Checks if cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::Acquire)
    }

    /// Registers `callback` to run on cancellation, exactly once.
    ///
    /// Returns `true` when the token was already cancelled, in which case
    /// `callback` runs inline before this returns. Callers use that to tell a
    /// registration that will still be notified from one that will not.
    pub fn register(&self, callback: impl FnOnce() + Send + 'static) -> bool {
        let callback: Callback = Box::new(callback);
        let mut guard = self.lock();
        if self.inner.cancelled.load(Ordering::Acquire) {
            drop(guard);
            callback();
            return true;
        }
        guard.push(callback);
        false
    }

    /// Number of callbacks still awaiting cancellation. Diagnostics and tests.
    pub fn pending_callbacks(&self) -> usize {
        self.lock().len()
    }

    /// A child token that cancels when this token cancels.
    ///
    /// Linking is downward only: cancelling the child cannot cancel the parent,
    /// which is what keeps one request's teardown from tearing down the
    /// application. The child keeps its own independent monotonic state.
    pub fn child(&self) -> CancellationToken {
        let child = CancellationToken::new();
        let observer = child.clone();
        self.register(move || observer.cancel());
        child
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Callback>> {
        // A panic inside a callback happens while this guard is NOT held (see
        // `run`), so poisoning here means an unrelated panic left the vec
        // structurally intact. Recovering the guard keeps cancellation available
        // after a panic instead of permanently breaking teardown (P2-23).
        self.inner
            .callbacks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn run(pending: Vec<Callback>) {
        let mut panicked = None;
        for callback in pending {
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback));
            if outcome.is_err() && panicked.is_none() {
                panicked =
                    Some(Box::new(CancellationCallbackPanic) as Box<dyn std::any::Any + Send>);
            }
        }
        if let Some(payload) = panicked {
            std::panic::resume_unwind(payload);
        }
    }
}

impl Default for CancellationToken {
    fn default() -> Self {
        Self::new()
    }
}
