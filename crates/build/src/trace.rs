//! OS process-trace report contracts.
//!
//! No kernel process provider is installed in this source package. Until a
//! platform-specific ETW/eBPF observer is compiled and qualified, `start` fails
//! closed with `UnsupportedPlatform`; callers must report NOT_RUN. This module
//! intentionally has no heuristic fallback that could turn an unobserved lane
//! into a false zero-compiler claim.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceStatus {
    NotRun,
    Violation,
    Pass,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZeroBuildTraceReport {
    pub status: TraceStatus,
    pub reason: Option<String>,
    pub compiler_invocations: Option<usize>,
    pub wrapper_compiler_invocations: Option<usize>,
    pub violating_images: Vec<String>,
    pub events_observed: usize,
    pub zero_build_guarantee: bool,
    pub recorded_at: String,
}

impl ZeroBuildTraceReport {
    pub fn not_run(reason: impl Into<String>, recorded_at: impl Into<String>) -> Self {
        Self {
            status: TraceStatus::NotRun,
            reason: Some(reason.into()),
            compiler_invocations: None,
            wrapper_compiler_invocations: None,
            violating_images: Vec::new(),
            events_observed: 0,
            zero_build_guarantee: false,
            recorded_at: recorded_at.into(),
        }
    }

    pub fn measured(trace: &KernelProcessTrace, recorded_at: impl Into<String>) -> Self {
        let violations = trace.compiler_images.clone();
        let status = if trace.compiler_invocations == 0 {
            TraceStatus::Pass
        } else {
            TraceStatus::Violation
        };
        Self {
            status,
            reason: if trace.compiler_invocations == 0 {
                None
            } else {
                Some("kernel process trace observed compiler processes".to_string())
            },
            compiler_invocations: Some(trace.compiler_invocations),
            wrapper_compiler_invocations: None,
            violating_images: violations,
            events_observed: trace.events_observed,
            zero_build_guarantee: false,
            recorded_at: recorded_at.into(),
        }
    }

    pub fn with_wrapper_layer(mut self, wrapper_count: usize) -> Self {
        self.wrapper_compiler_invocations = Some(wrapper_count);
        let kernel_count = self.compiler_invocations.unwrap_or(usize::MAX);
        if self.status == TraceStatus::NotRun {
            self.zero_build_guarantee = false;
            return self;
        }
        if kernel_count != wrapper_count {
            self.status = TraceStatus::Violation;
            self.zero_build_guarantee = false;
            self.reason = Some(format!(
                "kernel trace counted {kernel_count} compiler process(es), while RUSTC_WRAPPER counted {wrapper_count}; evidence layers disagree"
            ));
            if self.violating_images.is_empty() {
                self.violating_images
                    .push("measurement-layer-disagreement".to_string());
            }
            return self;
        }
        self.zero_build_guarantee = kernel_count == 0 && wrapper_count == 0;
        if !self.zero_build_guarantee && self.status == TraceStatus::Pass {
            self.status = TraceStatus::Violation;
            self.reason = Some("one or more compiler invocations were observed".to_string());
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TraceError {
    #[error("kernel process trace access denied: {message}")]
    AccessDenied { message: String },
    #[error("kernel process tracing is unavailable: {reason}")]
    UnsupportedPlatform { reason: String },
    #[error("kernel process trace failed: {message}")]
    ObserverFailure { message: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KernelProcessTrace {
    // Private construction boundary: callers can only obtain a trace from a
    // successful KernelProcessSession::stop. No Default or public constructor
    // exists, so a caller cannot fabricate a zero-event proof object.
    events_observed: usize,
    compiler_invocations: usize,
    compiler_images: Vec<String>,
}

impl KernelProcessTrace {
    pub fn events_observed(&self) -> usize {
        self.events_observed
    }

    pub fn compiler_invocations(&self) -> usize {
        self.compiler_invocations
    }

    pub fn compiler_images(&self) -> &[String] {
        &self.compiler_images
    }
}

pub struct KernelProcessSession;

impl KernelProcessSession {
    pub fn start(_name: &str, _directory: &std::path::Path) -> Result<Self, TraceError> {
        Err(TraceError::UnsupportedPlatform {
            reason: "this build does not include a qualified ETW/eBPF kernel process observer; a NOT_RUN result is required".to_string(),
        })
    }

    pub fn stop(self) -> Result<KernelProcessTrace, TraceError> {
        Err(TraceError::UnsupportedPlatform {
            reason: "no kernel process observer session was created".to_string(),
        })
    }
}

pub fn timestamp(epoch: Option<u64>) -> String {
    let time = match epoch {
        Some(value) => i64::try_from(value)
            .ok()
            .and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok())
            .unwrap_or_else(OffsetDateTime::now_utc),
        None => OffsetDateTime::now_utc(),
    };
    time.format(&Rfc3339)
        .unwrap_or_else(|_| format!("unix:{}", time.unix_timestamp()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_kernel_observer_never_claims_pass() {
        let error = KernelProcessSession::start("test", std::path::Path::new("."));
        assert!(matches!(error, Err(TraceError::UnsupportedPlatform { .. })));
        let report = ZeroBuildTraceReport::not_run("observer unavailable", "test-time");
        assert_eq!(report.status, TraceStatus::NotRun);
        assert!(!report.zero_build_guarantee);
    }

    #[test]
    fn evidence_layers_must_agree_at_zero() {
        let trace = KernelProcessTrace {
            events_observed: 4,
            compiler_invocations: 0,
            compiler_images: vec![],
        };
        let report = ZeroBuildTraceReport::measured(&trace, "test-time").with_wrapper_layer(0);
        assert_eq!(report.status, TraceStatus::Pass);
        assert!(report.zero_build_guarantee);
        let mismatch = ZeroBuildTraceReport::measured(&trace, "test-time").with_wrapper_layer(1);
        assert_eq!(mismatch.status, TraceStatus::Violation);
        assert!(!mismatch.zero_build_guarantee);
    }
}
