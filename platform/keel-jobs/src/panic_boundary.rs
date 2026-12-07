//! Panic boundary for job handlers (F-25).
//!
//! The HTTP edge turns a panicking handler into a stable error envelope. The
//! job worker needs the same posture: a panic inside a [`JobHandler`] becomes a
//! failed *attempt* — the retry budget and backoff apply, and the worker keeps
//! claiming — rather than an unwind that kills the dispatch task.
//!
//! The panic payload is **never** stored on the job: it can carry a secret,
//! and the job row is admin-visible. The stored message is fixed text.

use keel_foundation::AppError;

use crate::BoxFuture;

/// The stored failure for a panicking handler. Deliberately constant: the
/// payload is untrusted and the row is visible to operators.
pub const PANIC_FAILURE: &str = "job handler panicked; work was not completed";

/// Turn a panic in `future` into an [`AppError`] at the innermost poll.
pub(crate) fn panic_boundary<'a, F>(future: F) -> BoxFuture<'a, Result<(), AppError>>
where
    F: std::future::Future<Output = Result<(), AppError>> + Send + 'a,
{
    Box::pin(PanicBoundary {
        inner: Box::pin(future),
    })
}

/// A future that catches a panic from the inner future.
///
/// Hand-rolled rather than adding a `futures` dependency: the inner future is
/// polled inside `catch_unwind`, so a panic anywhere in its poll chain is
/// caught at the boundary instead of reaching the executor.
struct PanicBoundary<'a> {
    inner: std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), AppError>> + Send + 'a>>,
}

impl std::future::Future for PanicBoundary<'_> {
    type Output = Result<(), AppError>;

    fn poll(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        // `PanicBoundary` is Unpin (it holds a `Pin<Box<..>>`), so the inner
        // future projects without `unsafe`.
        let inner = self.get_mut().inner.as_mut();
        let polled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            std::future::Future::poll(inner, cx)
        }));
        match polled {
            Ok(std::task::Poll::Pending) => std::task::Poll::Pending,
            Ok(std::task::Poll::Ready(result)) => std::task::Poll::Ready(result),
            Err(_payload) => std::task::Poll::Ready(Err(AppError::internal(PANIC_FAILURE))),
        }
    }
}
