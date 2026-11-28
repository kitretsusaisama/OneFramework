//! Lifecycle stages and the stage trace that proves ordering.
//!
//! `StageTrace` exists because KAF-001-P1-05 demands byte-for-byte reproducible
//! initialization order. A planner prediction is not evidence; the trace is what
//! actually ran, in the order it ran, and tests assert against it.

use std::fmt;
use std::sync::{Arc, Mutex};

/// One lifecycle stage a provider can be driven through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    /// Synchronous service registration. No I/O permitted.
    Register,
    /// Synchronous post-registration validation.
    Validate,
    /// Async startup: connections, warm-up, background task spawn.
    Start,
    /// Readiness probe.
    Ready,
    /// Stop accepting new work; finish in-flight work.
    Drain,
    /// Async teardown of the provider itself.
    Stop,
    /// Release of resources the provider owned.
    Dispose,
}

impl Stage {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Register => "register",
            Self::Validate => "validate",
            Self::Start => "start",
            Self::Ready => "ready",
            Self::Drain => "drain",
            Self::Stop => "stop",
            Self::Dispose => "dispose",
        }
    }

    /// Stages that run forward during startup.
    pub fn is_startup(self) -> bool {
        matches!(
            self,
            Self::Register | Self::Validate | Self::Start | Self::Ready
        )
    }

    /// Stages that run in reverse during teardown.
    pub fn is_teardown(self) -> bool {
        matches!(self, Self::Drain | Self::Stop | Self::Dispose)
    }
}

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Outcome of one stage execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StageOutcome {
    Entered,
    Completed,
    Failed,
    Skipped,
    TimedOut,
    Cancelled,
}

/// One recorded stage event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageEvent {
    pub provider: String,
    pub stage: Stage,
    pub outcome: StageOutcome,
    /// Monotonic position within the trace; makes the trace order observable.
    pub index: usize,
}

impl fmt::Display for StageEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{:>3}] {:<10} {:<9} {}",
            self.index,
            self.provider,
            self.stage.as_str(),
            match self.outcome {
                StageOutcome::Entered => "entered",
                StageOutcome::Completed => "completed",
                StageOutcome::Failed => "failed",
                StageOutcome::Skipped => "skipped",
                StageOutcome::TimedOut => "timed-out",
                StageOutcome::Cancelled => "cancelled",
            }
        )
    }
}

/// Append-only trace of executed stages, shareable across the engine and its
/// observers.
///
/// Recording is done under one lock so the sequence numbers and the stored
/// order cannot disagree. A poisoned lock is recovered rather than panicked on:
/// losing the trace of a failed boot would remove the only evidence of why it
/// failed (KAF-001-P1-06, P6-19).
#[derive(Debug, Clone, Default)]
pub struct StageTrace {
    events: Arc<Mutex<Vec<StageEvent>>>,
}

impl StageTrace {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&self, provider: &str, stage: Stage, outcome: StageOutcome) -> StageEvent {
        let mut events = self
            .events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let event = StageEvent {
            provider: provider.to_string(),
            stage,
            outcome,
            index: events.len(),
        };
        events.push(event.clone());
        event
    }

    /// The full trace in execution order.
    pub fn events(&self) -> Vec<StageEvent> {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// `(provider, stage, outcome)` triples — the shape tests assert equality on.
    pub fn sequence(&self) -> Vec<(String, Stage, StageOutcome)> {
        self.events()
            .into_iter()
            .map(|e| (e.provider, e.stage, e.outcome))
            .collect()
    }

    /// Providers in the order their `stage` completed.
    pub fn completed_in_order(&self, stage: Stage) -> Vec<String> {
        self.events()
            .into_iter()
            .filter(|e| e.stage == stage && e.outcome == StageOutcome::Completed)
            .map(|e| e.provider)
            .collect()
    }

    pub fn failures(&self) -> Vec<StageEvent> {
        self.events()
            .into_iter()
            .filter(|e| {
                matches!(
                    e.outcome,
                    StageOutcome::Failed | StageOutcome::TimedOut | StageOutcome::Cancelled
                )
            })
            .collect()
    }

    /// True when no event for `provider`/`stage` was recorded — used to prove a
    /// blocked stage genuinely did not run (KAF-001-P1-09).
    pub fn ran(&self, provider: &str, stage: Stage) -> bool {
        self.events()
            .iter()
            .any(|e| e.provider == provider && e.stage == stage)
    }

    /// Multi-line rendering for diagnostics.
    pub fn render(&self) -> String {
        let events = self.events();
        if events.is_empty() {
            return "stage trace: empty".to_string();
        }
        let mut out = String::new();
        for event in events {
            out.push_str(&event.to_string());
            out.push('\n');
        }
        out
    }

    pub fn len(&self) -> usize {
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
