//! Boundary failure taxonomy (D24).
//!
//! "Exception proof" is a claim about boundaries: every place the platform
//! meets the outside world must fail with a typed [`AppError`] — stable code,
//! fixed public template, category/severity/retryability chosen for that
//! boundary — and must keep the diagnosis server-side. This module is the
//! single table behind that claim; the executable evidence is
//! `cargo xtask fault --class all` (see
//! `harness-tester/FAILURE-TAXONOMY-CONTRACT.md`).
//!
//! A boundary's template is the *fallback*: a more specific diagnosis (a WASM
//! fuel burn, a stale compare-and-swap) keeps its own code. What a template
//! guarantees is that no boundary ever renders an untyped error or leaks a
//! panic payload into a public envelope.

use crate::error::{codes, AppError, ErrorCategory, Retryability, Severity};

/// Where the platform meets something it cannot control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// Process start: configuration, storage, migrations, activation.
    Boot,
    /// An inbound request at the HTTP edge.
    Request,
    /// Routing a request to a module that is not (or no longer) serving.
    Dispatch,
    /// A database driver or transaction.
    Persistence,
    /// A required file, directory or artifact is unavailable.
    Filesystem,
    /// The transport itself: body limits, deadlines, draining, upgrades.
    Transport,
    /// Preparing or claiming scheduled work.
    Scheduler,
    /// Executing a claimed job.
    Worker,
    /// A WASM guest call across the host/guest ABI.
    WasmGuest,
    /// An upstream HTTP or other external service.
    External,
}

impl Boundary {
    /// Every boundary the contract names. Kept exhaustive by `ALL` and the
    /// `xtask fault` registry, which both fail the build when a boundary is
    /// added without evidence.
    pub const ALL: &'static [Boundary] = &[
        Boundary::Boot,
        Boundary::Request,
        Boundary::Dispatch,
        Boundary::Persistence,
        Boundary::Filesystem,
        Boundary::Transport,
        Boundary::Scheduler,
        Boundary::Worker,
        Boundary::WasmGuest,
        Boundary::External,
    ];

    /// Stable label used by logs, metrics and the fault registry.
    pub fn as_str(self) -> &'static str {
        match self {
            Boundary::Boot => "boot",
            Boundary::Request => "request",
            Boundary::Dispatch => "dispatch",
            Boundary::Persistence => "persistence",
            Boundary::Filesystem => "filesystem",
            Boundary::Transport => "transport",
            Boundary::Scheduler => "scheduler",
            Boundary::Worker => "worker",
            Boundary::WasmGuest => "wasm-guest",
            Boundary::External => "external",
        }
    }

    /// The boundary's fixed fallback template. Public messages are static:
    /// they cannot interpolate a path, a query, a panic payload or any other
    /// value that might carry data.
    pub fn template(self) -> Template {
        match self {
            Boundary::Boot => Template {
                code: codes::BOOT,
                category: ErrorCategory::Internal,
                severity: Severity::Critical,
                retryable: Retryability::NotRetryable,
                public_message: "the service could not start safely",
            },
            Boundary::Request => Template {
                code: codes::INTERNAL,
                category: ErrorCategory::Internal,
                severity: Severity::High,
                retryable: Retryability::Retryable,
                public_message: "internal error",
            },
            Boundary::Dispatch => Template {
                code: codes::MODULE_NOT_SERVING,
                category: ErrorCategory::ResourceExhausted,
                severity: Severity::High,
                retryable: Retryability::Retryable,
                public_message: "the requested module is not serving right now",
            },
            Boundary::Persistence => Template {
                code: codes::PERSISTENCE,
                category: ErrorCategory::Persistence,
                severity: Severity::High,
                retryable: Retryability::Retryable,
                public_message: "a database error occurred",
            },
            Boundary::Filesystem => Template {
                code: codes::INTERNAL,
                category: ErrorCategory::Internal,
                severity: Severity::High,
                retryable: Retryability::NotRetryable,
                public_message: "a required file is unavailable",
            },
            Boundary::Transport => Template {
                code: codes::INTERNAL,
                category: ErrorCategory::Internal,
                severity: Severity::Medium,
                retryable: Retryability::NotRetryable,
                public_message: "the request could not be served",
            },
            Boundary::Scheduler => Template {
                code: codes::WORKFLOW,
                category: ErrorCategory::Workflow,
                severity: Severity::Medium,
                retryable: Retryability::Retryable,
                public_message: "the scheduled job could not be prepared",
            },
            Boundary::Worker => Template {
                code: codes::INTERNAL,
                category: ErrorCategory::Internal,
                severity: Severity::Medium,
                retryable: Retryability::Retryable,
                public_message: "the job could not be completed",
            },
            Boundary::WasmGuest => Template {
                code: codes::INTERNAL,
                category: ErrorCategory::Internal,
                severity: Severity::High,
                retryable: Retryability::NotRetryable,
                public_message: "the plugin could not complete the call",
            },
            Boundary::External => Template {
                code: codes::EXTERNAL,
                category: ErrorCategory::External,
                severity: Severity::Medium,
                retryable: Retryability::Retryable,
                public_message: "an upstream service failed",
            },
        }
    }

    /// The fallback error for this boundary. `internal` is the server-side
    /// diagnosis (logged, or kept for the operator surface); it is never
    /// part of the public message this method builds.
    pub fn error(self, internal: impl Into<String>) -> AppError {
        self.template().into_error().with_internal(internal)
    }
}

/// One row of the boundary table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Template {
    pub code: &'static str,
    pub category: ErrorCategory,
    pub severity: Severity,
    pub retryable: Retryability,
    pub public_message: &'static str,
}

impl Template {
    pub fn into_error(self) -> AppError {
        AppError::new(
            self.code,
            self.category,
            self.severity,
            self.retryable,
            self.public_message,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The contract table, written once more so a silent edit to either side
    /// fails this lane. `xtask fault --class taxonomy` runs this file.
    const CONTRACT: &[(Boundary, &str, ErrorCategory, Severity, Retryability, &str)] = &[
        (
            Boundary::Boot,
            "KSN_BOOT",
            ErrorCategory::Internal,
            Severity::Critical,
            Retryability::NotRetryable,
            "the service could not start safely",
        ),
        (
            Boundary::Request,
            "KSN_INTERNAL",
            ErrorCategory::Internal,
            Severity::High,
            Retryability::Retryable,
            "internal error",
        ),
        (
            Boundary::Dispatch,
            "KSN_MODULE_NOT_SERVING",
            ErrorCategory::ResourceExhausted,
            Severity::High,
            Retryability::Retryable,
            "the requested module is not serving right now",
        ),
        (
            Boundary::Persistence,
            "DB_ERROR",
            ErrorCategory::Persistence,
            Severity::High,
            Retryability::Retryable,
            "a database error occurred",
        ),
        (
            Boundary::Filesystem,
            "KSN_INTERNAL",
            ErrorCategory::Internal,
            Severity::High,
            Retryability::NotRetryable,
            "a required file is unavailable",
        ),
        (
            Boundary::Transport,
            "KSN_INTERNAL",
            ErrorCategory::Internal,
            Severity::Medium,
            Retryability::NotRetryable,
            "the request could not be served",
        ),
        (
            Boundary::Scheduler,
            "KSN_WORKFLOW",
            ErrorCategory::Workflow,
            Severity::Medium,
            Retryability::Retryable,
            "the scheduled job could not be prepared",
        ),
        (
            Boundary::Worker,
            "KSN_INTERNAL",
            ErrorCategory::Internal,
            Severity::Medium,
            Retryability::Retryable,
            "the job could not be completed",
        ),
        (
            Boundary::WasmGuest,
            "KSN_INTERNAL",
            ErrorCategory::Internal,
            Severity::High,
            Retryability::NotRetryable,
            "the plugin could not complete the call",
        ),
        (
            Boundary::External,
            "EXT_ERROR",
            ErrorCategory::External,
            Severity::Medium,
            Retryability::Retryable,
            "an upstream service failed",
        ),
    ];

    #[test]
    fn every_boundary_matches_the_contract_table() {
        assert_eq!(Boundary::ALL.len(), CONTRACT.len());
        for (boundary, code, category, severity, retryable, message) in CONTRACT {
            let template = boundary.template();
            assert_eq!(&template.code, code, "{} code", boundary.as_str());
            assert_eq!(
                &template.category,
                category,
                "{} category",
                boundary.as_str()
            );
            assert_eq!(
                &template.severity,
                severity,
                "{} severity",
                boundary.as_str()
            );
            assert_eq!(
                &template.retryable,
                retryable,
                "{} retryability",
                boundary.as_str()
            );
            assert_eq!(
                template.public_message,
                *message,
                "{} public template",
                boundary.as_str()
            );
        }
    }

    #[test]
    fn boundary_labels_are_unique_and_stable() {
        let labels: std::collections::BTreeSet<&str> =
            Boundary::ALL.iter().map(|b| b.as_str()).collect();
        assert_eq!(labels.len(), Boundary::ALL.len());
        for label in labels {
            assert!(
                label
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '-' || c == '_'),
                "label {label} is not a stable machine token"
            );
        }
    }

    #[test]
    fn templates_do_not_interpolate() {
        for boundary in Boundary::ALL {
            let template = boundary.template();
            assert!(
                !template.public_message.contains('{') && !template.public_message.contains('}'),
                "{} template looks like it interpolates",
                boundary.as_str()
            );
        }
    }

    #[test]
    fn the_diagnosis_stays_server_side() {
        let error = Boundary::Request.error("/srv/secret/path.rs:42: leaked-token");
        assert_eq!(error.code, codes::INTERNAL);
        assert_eq!(error.public_message, "internal error");
        assert_eq!(
            error.internal.as_deref(),
            Some("/srv/secret/path.rs:42: leaked-token"),
            "the diagnosis is available to the operator surface"
        );
        assert!(
            !error.public_message.contains("secret"),
            "the public message is the static template"
        );
    }

    #[test]
    fn a_specific_diagnosis_keeps_its_own_code() {
        let fuel = AppError::new(
            codes::WASM_FUEL,
            ErrorCategory::ResourceExhausted,
            Severity::High,
            Retryability::Retryable,
            "the plugin exhausted its instruction budget",
        );
        assert_ne!(fuel.code, Boundary::WasmGuest.template().code);
        assert_eq!(fuel.category, ErrorCategory::ResourceExhausted);
    }
}
