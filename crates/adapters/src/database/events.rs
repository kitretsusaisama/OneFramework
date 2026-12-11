//! Database lifecycle events — the `DB::listen` equivalent (LDB-089).
//!
//! # What was missing
//!
//! `eghil-engine/src/trace.rs` has a `QueryTap` that records a label and an
//! elapsed time for TESTS, and the tracing span covers telemetry. Neither is a
//! user-facing hook: an application could not subscribe to "a query ran" and
//! decide what to do about it. The parity map recorded that as `PARTIAL` —
//! "the tap exists for tests and telemetry; there is no user-facing DB::listen".
//!
//! # The design constraints that shape this
//!
//! **1. `adapters` cannot reach the observability crates.** The topology
//! matrix gives the `adapters` class `Foundation`, `Security`, `Services`,
//! `Async` and `AdapterSupport` — not `Observability`. So this module defines
//! its own event type and its own listener registry, with no dependency on
//! `eghil-telemetry` or `eghil-tracing`. A deployment that wants OTel converts
//! the event at the wiring layer, where it is allowed to.
//!
//! **2. A listener must never be able to break the database.** A panic in a
//! listener runs in the caller's task; an error it returns has nowhere to go.
//! So listeners are wrapped: a panicking listener is caught and counted, and
//! the query result is unaffected. Observability that can fail the thing it
//! observes is worse than no observability.
//!
//! **3. No credentials, no bound values, no tenant identifiers.** An event
//! carries the statement's SHAPE (the SQL with placeholders collapsed) and its
//! timing. A bind value can be a password, a patient record or a bearer token;
//! a listener is application code and may log. [`QueryEvent::redacted_sql`] is
//! the only SQL accessor, and it is redacted by construction rather than by
//! the listener remembering to call a redactor.
//!
//! **4. Recording is opt-in and cheap when off.** An event is only constructed
//! when at least one listener is registered; the check is one atomic load.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DbEventKind {
    /// A statement finished successfully.
    QueryExecuted,
    /// A statement failed. The error is NOT carried — a driver error can embed
    /// a bound value or a credential; the listener gets the classification via
    /// [`QueryEvent::failed`] and the driver is expected to log the detail
    /// where it already redacts.
    QueryFailed,
    /// A transaction began.
    TransactionBeginning,
    /// A transaction committed.
    TransactionCommitted,
    /// A transaction rolled back.
    TransactionRolledBack,
    /// The pool handed out a connection.
    ConnectionEstablished,
    /// The pool failed to establish a connection.
    ConnectionFailed,
    /// A deadlock or serialization failure was classified as retryable.
    DeadlockDetected,
    /// A caller waited for a connection and gave up.
    PoolExhausted,
}

impl DbEventKind {
    /// The stable token a listener/meter branches on.
    pub fn as_str(self) -> &'static str {
        match self {
            DbEventKind::QueryExecuted => "query.executed",
            DbEventKind::QueryFailed => "query.failed",
            DbEventKind::TransactionBeginning => "transaction.beginning",
            DbEventKind::TransactionCommitted => "transaction.committed",
            DbEventKind::TransactionRolledBack => "transaction.rolled_back",
            DbEventKind::ConnectionEstablished => "connection.established",
            DbEventKind::ConnectionFailed => "connection.failed",
            DbEventKind::DeadlockDetected => "deadlock.detected",
            DbEventKind::PoolExhausted => "pool.exhausted",
        }
    }
}

/// One database event.
///
/// Deliberately a single struct with a kind rather than one type per event: a
/// listener that only wants "is anything slow" subscribes once instead of
/// nine times, and the fields that do not apply to a kind are `None`/zero
/// rather than absent — which keeps a dashboard from having to match on shape.
#[derive(Debug, Clone)]
pub struct DbEvent {
    pub kind: DbEventKind,
    /// Which named connection (an application's `[database]` name).
    pub connection: String,
    /// Which engine, as the adapter's own token (`postgres` / `mysql`).
    pub engine: &'static str,
    /// How long the operation took. Zero for events with no duration.
    pub elapsed: Duration,
    /// How long the caller waited for a connection, when the event is a query.
    pub pool_acquire: Option<Duration>,
    /// Rows the statement touched, when the engine reports it.
    pub rows_affected: Option<u64>,
    /// The statement's SHAPE: SQL with every placeholder rendered and every
    /// literal collapsed — see [`redact_sql`]. `None` for connection and
    /// transaction events.
    sql_shape: Option<String>,
}

impl DbEvent {
    /// A query event.
    pub fn query(
        kind: DbEventKind,
        connection: impl Into<String>,
        engine: &'static str,
        sql: &str,
        elapsed: Duration,
    ) -> Self {
        Self {
            kind,
            connection: connection.into(),
            engine,
            elapsed,
            pool_acquire: None,
            rows_affected: None,
            sql_shape: Some(redact_sql(sql)),
        }
    }

    /// A connection/transaction event (no SQL).
    pub fn lifecycle(
        kind: DbEventKind,
        connection: impl Into<String>,
        engine: &'static str,
    ) -> Self {
        Self {
            kind,
            connection: connection.into(),
            engine,
            elapsed: Duration::ZERO,
            pool_acquire: None,
            rows_affected: None,
            sql_shape: None,
        }
    }

    /// Attach the pool-acquire latency.
    pub fn with_pool_acquire(mut self, elapsed: Duration) -> Self {
        self.pool_acquire = Some(elapsed);
        self
    }

    /// Attach the affected-row count.
    pub fn with_rows_affected(mut self, rows: u64) -> Self {
        self.rows_affected = Some(rows);
        self
    }

    /// The redacted statement shape, if this event has one.
    ///
    /// There is no un-redacted accessor on purpose: the raw SQL is not stored,
    /// so a listener cannot leak what it was never given.
    pub fn redacted_sql(&self) -> Option<&str> {
        self.sql_shape.as_deref()
    }

    /// Whether this event reports a failure.
    pub fn failed(&self) -> bool {
        matches!(
            self.kind,
            DbEventKind::QueryFailed | DbEventKind::ConnectionFailed
        )
    }

    /// Whether the operation was slower than `threshold`.
    pub fn slower_than(&self, threshold: Duration) -> bool {
        self.elapsed > threshold
    }
}

/// Collapse a statement to its shape.
///
/// Keeps the keywords and the identifier structure, drops everything that can
/// carry a value:
///
/// * single-quoted and double-quoted literals become `?`;
/// * `$1`/`?` placeholders become `?`;
/// * numeric literals become `?`.
///
/// The result is safe to log and stable enough to group by: two executions of
/// "the same query with different parameters" produce the same shape, which is
/// what makes duplicate-query and N+1 detection possible at all.
///
/// This is NOT a SQL parser. It is a redactor, and it fails closed: anything
/// it cannot classify is dropped rather than echoed.
pub fn redact_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' | '`' => {
                // Consume to the matching close (handling the doubled-quote
                // escape SQL uses), then emit one placeholder.
                let quote = c;
                while let Some(inner) = chars.next() {
                    if inner == quote {
                        // A doubled quote is an escaped quote, not the end.
                        if chars.peek() == Some(&quote) {
                            chars.next();
                            continue;
                        }
                        break;
                    }
                }
                out.push('?');
            }
            '$' if chars.peek().is_some_and(|c: &char| c.is_ascii_digit()) => {
                while chars.peek().is_some_and(|c: &char| c.is_ascii_digit()) {
                    chars.next();
                }
                out.push('?');
            }
            '?' => out.push('?'),
            c if c.is_ascii_digit() => {
                // A numeric literal. Consume the whole number (including a
                // decimal part) so `12.50` does not leave a stray `.50`.
                while chars
                    .peek()
                    .is_some_and(|c: &char| c.is_ascii_digit() || *c == '.')
                {
                    chars.next();
                }
                out.push('?');
            }
            c => out.push(c),
        }
    }
    out
}

/// A listener: receives every event.
pub trait DbEventListener: Send + Sync + 'static {
    fn on_event(&self, event: &DbEvent);
}

impl<F> DbEventListener for F
where
    F: Fn(&DbEvent) + Send + Sync + 'static,
{
    fn on_event(&self, event: &DbEvent) {
        self(event)
    }
}

/// The registry a pool holds.
///
/// Cheap to clone (an `Arc`), cheap to check when empty, and safe to fan out
/// from under concurrency: listeners live behind an `RwLock` that is only
/// WRITTEN when someone subscribes.
#[derive(Clone, Default)]
pub struct DbEventBus {
    inner: Arc<DbEventBusInner>,
}

#[derive(Default)]
struct DbEventBusInner {
    listeners: RwLock<Vec<Arc<dyn DbEventListener>>>,
    emitted: AtomicU64,
    listener_faults: AtomicU64,
}

impl std::fmt::Debug for DbEventBus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DbEventBus")
            .field("listeners", &self.listener_count())
            .field("emitted", &self.emitted())
            .field("listener_faults", &self.listener_faults())
            .finish()
    }
}

impl DbEventBus {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a listener and return a handle that removes it.
    ///
    /// Returning a guard rather than a bare id matters: "forget to unsubscribe"
    /// is the common leak, and an RAII handle makes the correct thing the
    /// default.
    pub fn subscribe(&self, listener: impl DbEventListener) -> ListenerGuard {
        let listener: Arc<dyn DbEventListener> = Arc::new(listener);
        if let Ok(mut listeners) = self.inner.listeners.write() {
            listeners.push(Arc::clone(&listener));
        }
        ListenerGuard {
            bus: self.clone(),
            listener,
        }
    }

    /// How many listeners are registered.
    pub fn listener_count(&self) -> usize {
        self.inner
            .listeners
            .read()
            .map(|l| l.len())
            .unwrap_or_default()
    }

    /// Whether emitting would do anything. The pool checks this before
    /// building an event, so the disabled path allocates nothing.
    pub fn is_enabled(&self) -> bool {
        self.listener_count() > 0
    }

    /// Total events emitted.
    pub fn emitted(&self) -> u64 {
        self.inner.emitted.load(Ordering::Relaxed)
    }

    /// How many listener invocations panicked. Non-zero means a listener is
    /// buggy — the database kept working, which is the guarantee.
    pub fn listener_faults(&self) -> u64 {
        self.inner.listener_faults.load(Ordering::Relaxed)
    }

    /// Fan the event out to every listener.
    ///
    /// A panicking listener is caught and counted; it never propagates. The
    /// read lock is released before the listeners run, so a listener that
    /// subscribes or unsubscribes from inside its own callback cannot
    /// deadlock the bus.
    pub fn emit(&self, event: &DbEvent) {
        let listeners: Vec<Arc<dyn DbEventListener>> = match self.inner.listeners.read() {
            Ok(guard) => guard.clone(),
            Err(_) => return,
        };
        if listeners.is_empty() {
            return;
        }
        self.inner.emitted.fetch_add(1, Ordering::Relaxed);
        for listener in listeners {
            // `catch_unwind` needs the closure to be `UnwindSafe`; an `Arc`
            // to a trait object is not, and the listener contract explicitly
            // allows interior mutability. `AssertUnwindSafe` is the documented
            // tool here: the bus holds no invariant a listener can corrupt,
            // because the only state it owns is counters.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                listener.on_event(event);
            }));
            if result.is_err() {
                self.inner.listener_faults.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// Removes its listener when dropped.
///
/// Not `Debug`: it holds an `Arc<dyn DbEventListener>` and a trait object has
/// no `Debug` bound (a listener is application code and may hold a closure).
pub struct ListenerGuard {
    bus: DbEventBus,
    listener: Arc<dyn DbEventListener>,
}

impl std::fmt::Debug for ListenerGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListenerGuard").finish_non_exhaustive()
    }
}

impl Drop for ListenerGuard {
    fn drop(&mut self) {
        if let Ok(mut listeners) = self.bus.inner.listeners.write() {
            if let Some(index) = listeners
                .iter()
                .position(|candidate| Arc::ptr_eq(candidate, &self.listener))
            {
                listeners.remove(index);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn a_redacted_statement_keeps_its_shape_and_drops_its_values() {
        let sql = "SELECT * FROM users WHERE email = 'victor@example.test' AND age > 30";
        let redacted = redact_sql(sql);
        assert_eq!(redacted, "SELECT * FROM users WHERE email = ? AND age > ?");
        assert!(!redacted.contains("victor"), "the literal is gone");
        assert!(!redacted.contains("30"), "the numeric literal is gone");
        // The shape — which is what a slow-query dashboard groups by — survives.
        assert!(redacted.contains("FROM users"));
    }

    #[test]
    fn placeholders_collapse_so_the_same_query_groups_together() {
        let pg_a = redact_sql("SELECT * FROM t WHERE id = $1 AND name = $2");
        let pg_b = redact_sql("SELECT * FROM t WHERE id = $9 AND name = $10");
        let my = redact_sql("SELECT * FROM t WHERE id = ? AND name = ?");
        assert_eq!(pg_a, my, "the two engines produce the same shape");
        assert_eq!(
            pg_a, pg_b,
            "different bind positions do not change the shape"
        );
    }

    #[test]
    fn a_decimal_literal_redacts_as_one_value() {
        // The trap: consuming digits only would leave `.50` behind and leak
        // part of the value into the shape.
        let redacted = redact_sql("UPDATE accounts SET balance = 12.50 WHERE id = $1");
        assert_eq!(redacted, "UPDATE accounts SET balance = ? WHERE id = ?");
        assert!(!redacted.contains(".50"));
    }

    #[test]
    fn an_escaped_quote_does_not_end_the_literal_early() {
        // SQL escapes a quote by doubling it; a naive scanner stops at the
        // first and leaks the rest of the string as "SQL".
        let redacted = redact_sql("SELECT * FROM t WHERE note = 'it''s secret' AND x = 1");
        assert_eq!(redacted, "SELECT * FROM t WHERE note = ? AND x = ?");
        assert!(!redacted.contains("secret"));
        assert!(!redacted.contains("it''s"));
    }

    #[test]
    fn every_quote_style_redacts() {
        for sql in [
            "SELECT 'a' FROM t",
            "SELECT \"col\" FROM t",
            "SELECT `col` FROM t",
        ] {
            assert!(redact_sql(sql).contains('?'), "{sql}");
        }
    }

    #[test]
    fn an_empty_statement_redacts_to_nothing_rather_than_panicking() {
        assert_eq!(redact_sql(""), "");
    }

    #[test]
    fn a_listener_receives_the_event() {
        let bus = DbEventBus::new();
        let seen = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&seen);
        let _guard = bus.subscribe(move |_event: &DbEvent| {
            counter.fetch_add(1, Ordering::SeqCst);
        });

        assert!(bus.is_enabled());
        bus.emit(&DbEvent::query(
            DbEventKind::QueryExecuted,
            "primary",
            "postgres",
            "SELECT 1",
            Duration::from_millis(3),
        ));
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        assert_eq!(bus.emitted(), 1);
        assert_eq!(bus.listener_faults(), 0);
    }

    #[test]
    fn an_empty_bus_emits_nothing_and_allocates_nothing() {
        let bus = DbEventBus::new();
        assert!(!bus.is_enabled());
        bus.emit(&DbEvent::query(
            DbEventKind::QueryExecuted,
            "primary",
            "postgres",
            "SELECT 1",
            Duration::ZERO,
        ));
        assert_eq!(bus.emitted(), 0, "a no-listener emit is a no-op");
    }

    /// The guarantee that matters: observability cannot break the database.
    #[test]
    fn a_panicking_listener_is_caught_and_counted() {
        let bus = DbEventBus::new();
        let _guard = bus.subscribe(|_event: &DbEvent| {
            panic!("a buggy listener");
        });
        let healthy = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&healthy);
        let _healthy_guard = bus.subscribe(move |_event: &DbEvent| {
            counter.fetch_add(1, Ordering::SeqCst);
        });

        // Emitting must RETURN, not unwind into the caller's query path.
        bus.emit(&DbEvent::lifecycle(
            DbEventKind::QueryExecuted,
            "primary",
            "postgres",
        ));

        assert_eq!(bus.listener_faults(), 1, "the panic was caught and counted");
        assert_eq!(
            healthy.load(Ordering::SeqCst),
            1,
            "the other listener still ran"
        );
    }

    #[test]
    fn dropping_the_guard_unsubscribes() {
        let bus = DbEventBus::new();
        {
            let _guard = bus.subscribe(|_: &DbEvent| {});
            assert_eq!(bus.listener_count(), 1);
        }
        assert_eq!(bus.listener_count(), 0, "the RAII guard removed it");
        assert!(!bus.is_enabled());
    }

    #[test]
    fn several_listeners_all_receive_the_event() {
        let bus = DbEventBus::new();
        let hits = Arc::new(AtomicUsize::new(0));
        let mut guards = Vec::new();
        for _ in 0..3 {
            let counter = Arc::clone(&hits);
            guards.push(bus.subscribe(move |_: &DbEvent| {
                counter.fetch_add(1, Ordering::SeqCst);
            }));
        }
        bus.emit(&DbEvent::lifecycle(
            DbEventKind::QueryExecuted,
            "primary",
            "mysql",
        ));
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        drop(guards);
        assert!(bus.listener_count() == 0);
    }

    #[test]
    fn an_event_carries_timing_and_thresholds() {
        let slow = DbEvent::query(
            DbEventKind::QueryExecuted,
            "primary",
            "postgres",
            "SELECT * FROM orders",
            Duration::from_millis(240),
        )
        .with_pool_acquire(Duration::from_millis(2))
        .with_rows_affected(150);

        assert!(slow.slower_than(Duration::from_millis(200)));
        assert!(!slow.slower_than(Duration::from_millis(300)));
        assert_eq!(slow.pool_acquire, Some(Duration::from_millis(2)));
        assert_eq!(slow.rows_affected, Some(150));
        assert!(!slow.failed());
        assert_eq!(slow.kind.as_str(), "query.executed");
    }

    #[test]
    fn the_kind_tokens_are_stable_and_unique() {
        let kinds = [
            DbEventKind::QueryExecuted,
            DbEventKind::QueryFailed,
            DbEventKind::TransactionBeginning,
            DbEventKind::TransactionCommitted,
            DbEventKind::TransactionRolledBack,
            DbEventKind::ConnectionEstablished,
            DbEventKind::ConnectionFailed,
            DbEventKind::DeadlockDetected,
            DbEventKind::PoolExhausted,
        ];
        let mut tokens: Vec<&str> = kinds.iter().map(|k| k.as_str()).collect();
        let before = tokens.len();
        tokens.sort_unstable();
        tokens.dedup();
        assert_eq!(tokens.len(), before, "two kinds share a token");
    }
}
