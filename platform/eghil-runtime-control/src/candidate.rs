//! Candidate preparation and validation reports (ADR 0028 §2, §5).
//!
//! A [`Candidate`] is a generation the control plane *wants*, plus the evidence
//! that it may be published. Preparation is deliberately side-effect-free
//! (`harness-tester/ARCHITECTURE-CONTRACT.md` §2: "candidate preparation ->
//! externally visible side effects or irreversible operations" is a forbidden
//! edge): nothing here writes a file, mutates a registry, runs a migration or
//! publishes state. Only [`crate::activation::Activator::activate`] does.
//!
//! A candidate whose report does not cover every check §3.4 names is refused.
//! A missing check is not a pass — the same lesson D-85 recorded for unmapped
//! crates, applied to validation coverage.

use std::fmt;

use eghil_runtime_data_plane::{Generation, RuntimeSnapshot, SnapshotError, SnapshotHash};
use serde::{Deserialize, Serialize};

/// The operator's intent counter. A candidate carrying a lower epoch than the
/// process is rejected even when its generation advances (RUN-003), so raising
/// the epoch freezes every candidate prepared before the raise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ControlEpoch(u64);

impl ControlEpoch {
    /// The epoch of a process that has never been given an operator intent.
    pub const ZERO: Self = Self(0);
    /// The epoch a cold boot starts at.
    pub const FIRST: Self = Self(1);

    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
        self.0
    }

    pub const fn next(self) -> Self {
        Self(self.0 + 1)
    }

    pub const fn checked_next(self) -> Option<Self> {
        match self.0.checked_add(1) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    /// True when `self` predates `current`.
    pub fn is_stale(self, current: Self) -> bool {
        self.0 < current.0
    }
}

impl fmt::Display for ControlEpoch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// One preparation-time check (`harness-tester` §3.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckKind {
    /// The route table resolves and every route reaches a handler identity.
    Routes,
    /// Each operation's handler identity matches the catalog.
    HandlerIdentities,
    /// Policy references resolve to revisions the candidate can serve.
    PolicyReferences,
    /// Module artifact digests match what the package index pins.
    ModuleDigests,
    /// Guest ABI/API versions are compatible with the host contract.
    AbiCompatibility,
    /// The schema capabilities the candidate needs are present.
    SchemaCapabilities,
}

impl CheckKind {
    pub const fn token(self) -> &'static str {
        match self {
            CheckKind::Routes => "routes",
            CheckKind::HandlerIdentities => "handler_identities",
            CheckKind::PolicyReferences => "policy_references",
            CheckKind::ModuleDigests => "module_digests",
            CheckKind::AbiCompatibility => "abi_compatibility",
            CheckKind::SchemaCapabilities => "schema_capabilities",
        }
    }
}

/// Every check a candidate must report on. Coverage, not pass/fail, is the
/// gate: an unreported check tells the activator nothing.
pub const REQUIRED_CHECKS: [CheckKind; 6] = [
    CheckKind::Routes,
    CheckKind::HandlerIdentities,
    CheckKind::PolicyReferences,
    CheckKind::ModuleDigests,
    CheckKind::AbiCompatibility,
    CheckKind::SchemaCapabilities,
];

/// One reported check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationCheck {
    pub kind: CheckKind,
    pub passed: bool,
    /// Why it passed or failed, for the operator. Never a path or a secret:
    /// this lands in journal records and status reports.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The evidence a candidate ships with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationReport {
    pub checks: Vec<ValidationCheck>,
}

impl ValidationReport {
    pub fn new(checks: Vec<ValidationCheck>) -> Self {
        Self { checks }
    }

    /// A report that passes every required check, for the honest case where the
    /// preparer has run them all.
    pub fn all_passing() -> Self {
        Self::new(
            REQUIRED_CHECKS
                .iter()
                .map(|kind| ValidationCheck {
                    kind: *kind,
                    passed: true,
                    detail: None,
                })
                .collect(),
        )
    }

    /// Each required check reported exactly once. A missing or duplicated kind
    /// is a coverage failure, not a pass.
    pub fn coverage(&self) -> Result<(), CandidateError> {
        for kind in REQUIRED_CHECKS {
            let reported = self
                .checks
                .iter()
                .filter(|check| check.kind == kind)
                .count();
            match reported {
                0 => return Err(CandidateError::MissingCheck(kind)),
                1 => {}
                _ => return Err(CandidateError::DuplicateCheck(kind)),
            }
        }
        Ok(())
    }

    pub fn failures(&self) -> Vec<&ValidationCheck> {
        self.checks.iter().filter(|check| !check.passed).collect()
    }

    pub fn passed(&self) -> bool {
        self.coverage().is_ok() && self.failures().is_empty()
    }
}

/// How much operator consent a candidate needs before it may publish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    Standard,
    /// Requires at least one recorded approval (ADR 0028 §5).
    High,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CandidateError {
    MissingCheck(CheckKind),
    DuplicateCheck(CheckKind),
    Failed { kind: CheckKind, detail: String },
    Snapshot(SnapshotError),
}

impl fmt::Display for CandidateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CandidateError::MissingCheck(kind) => {
                write!(
                    f,
                    "candidate report never ran the {kind} check",
                    kind = kind.token()
                )
            }
            CandidateError::DuplicateCheck(kind) => {
                write!(f, "candidate report runs the {} check twice", kind.token())
            }
            CandidateError::Failed { kind, detail } => write!(
                f,
                "candidate failed the {} check: {}",
                kind.token(),
                detail.as_str()
            ),
            CandidateError::Snapshot(error) => write!(f, "candidate snapshot invalid: {error}"),
        }
    }
}

impl std::error::Error for CandidateError {}

impl From<SnapshotError> for CandidateError {
    fn from(error: SnapshotError) -> Self {
        CandidateError::Snapshot(error)
    }
}

/// A generation the control plane wants published.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub snapshot: RuntimeSnapshot,
    pub epoch: ControlEpoch,
    pub risk: RiskLevel,
    pub approvals: Vec<String>,
    pub report: ValidationReport,
    /// Wall-clock milliseconds since the epoch after which the pinned high-risk
    /// policy must fail closed (`RUN-006`). `None` means the caller's policy
    /// source pins no deadline — the platform does not invent one.
    ///
    /// It lives on the candidate rather than in [`RuntimeSnapshot`] so the
    /// generation digest stays free of wall-clock input while the deadline is
    /// still pinned per activation (ADR 0028 §1, §8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy_deadline_ms: Option<u64>,
}

impl Candidate {
    /// Prepare a candidate. Side-effect-free by construction: it validates the
    /// generation and its report, and publishes nothing.
    pub fn prepare(
        snapshot: RuntimeSnapshot,
        epoch: ControlEpoch,
        risk: RiskLevel,
        report: ValidationReport,
        policy_deadline_ms: Option<u64>,
    ) -> Result<Self, CandidateError> {
        snapshot.validate()?;
        report.coverage()?;
        if let Some(failure) = report.failures().first() {
            return Err(CandidateError::Failed {
                kind: failure.kind,
                detail: failure
                    .detail
                    .clone()
                    .unwrap_or_else(|| "no detail recorded".to_string()),
            });
        }
        Ok(Self {
            snapshot,
            epoch,
            risk,
            approvals: Vec::new(),
            report,
            policy_deadline_ms,
        })
    }

    /// Record an operator approval (control-plane consent, not a credential).
    pub fn with_approval(mut self, principal: impl Into<String>) -> Self {
        self.approvals.push(principal.into());
        self
    }

    pub fn is_approved(&self) -> bool {
        !matches!(self.risk, RiskLevel::High) || !self.approvals.is_empty()
    }

    pub fn generation(&self) -> Generation {
        self.snapshot.generation
    }

    pub fn hash(&self) -> SnapshotHash {
        self.snapshot.hash()
    }
}

#[cfg(test)]
mod tests {
    use eghil_foundation::{AuthorizationRevision, FeatureRevision};
    use eghil_runtime_data_plane::{ConfigRevision, RouteRevision};

    use super::*;

    fn snapshot(generation: u64) -> RuntimeSnapshot {
        RuntimeSnapshot::new(
            Generation::new(generation),
            RouteRevision {
                manifests_hash: "a".repeat(64),
                artifact_digest: "b".repeat(64),
            },
            ConfigRevision {
                version: 1,
                hash: "c".repeat(64),
            },
            FeatureRevision(generation),
            AuthorizationRevision(generation),
            eghil_runtime_data_plane::ModulePins::default(),
        )
    }

    fn report(overrides: Vec<ValidationCheck>) -> ValidationReport {
        ValidationReport::new(overrides)
    }

    #[test]
    fn a_candidate_that_covers_every_check_prepares() {
        let candidate = Candidate::prepare(
            snapshot(2),
            ControlEpoch::FIRST,
            RiskLevel::Standard,
            ValidationReport::all_passing(),
            None,
        )
        .expect("prepared");
        assert!(candidate.is_approved());
        assert_eq!(candidate.generation(), Generation::new(2));
        assert_eq!(candidate.hash().as_hex().len(), 64);
    }

    #[test]
    fn an_unreported_check_is_a_coverage_failure_not_a_pass() {
        let partial = report(vec![
            ValidationCheck {
                kind: CheckKind::Routes,
                passed: true,
                detail: None,
            },
            ValidationCheck {
                kind: CheckKind::ModuleDigests,
                passed: true,
                detail: None,
            },
        ]);
        // Passing checks that do not cover the required set are refused, too.
        assert!(matches!(
            Candidate::prepare(
                snapshot(2),
                ControlEpoch::FIRST,
                RiskLevel::Standard,
                partial,
                None
            ),
            Err(CandidateError::MissingCheck(CheckKind::HandlerIdentities))
        ));

        let duplicated = {
            let mut checks = ValidationReport::all_passing().checks;
            checks.push(ValidationCheck {
                kind: CheckKind::Routes,
                passed: true,
                detail: None,
            });
            report(checks)
        };
        assert!(matches!(
            Candidate::prepare(
                snapshot(2),
                ControlEpoch::FIRST,
                RiskLevel::Standard,
                duplicated,
                None
            ),
            Err(CandidateError::DuplicateCheck(CheckKind::Routes))
        ));
    }

    #[test]
    fn a_failed_check_refuses_the_candidate_with_its_detail() {
        let mut checks = ValidationReport::all_passing().checks;
        for check in &mut checks {
            if check.kind == CheckKind::ModuleDigests {
                check.passed = false;
                check.detail = Some("pin ff..fe does not match the index".to_string());
            }
        }
        let error = Candidate::prepare(
            snapshot(2),
            ControlEpoch::FIRST,
            RiskLevel::Standard,
            report(checks),
            None,
        )
        .expect_err("a failed check refuses the candidate");
        assert!(matches!(
            error,
            CandidateError::Failed {
                kind: CheckKind::ModuleDigests,
                ..
            }
        ));
        assert!(error.to_string().contains("does not match"));
    }

    #[test]
    fn preparation_refuses_an_unpublishable_generation() {
        assert!(matches!(
            Candidate::prepare(
                snapshot(0),
                ControlEpoch::FIRST,
                RiskLevel::Standard,
                ValidationReport::all_passing(),
                None
            ),
            Err(CandidateError::Snapshot(_))
        ));
    }

    #[test]
    fn high_risk_needs_an_approval_and_standard_does_not() {
        let unsigned = Candidate::prepare(
            snapshot(3),
            ControlEpoch::FIRST,
            RiskLevel::High,
            ValidationReport::all_passing(),
            Some(1_700_000_000_000),
        )
        .expect("prepared");
        assert!(!unsigned.is_approved());
        assert!(unsigned.clone().with_approval("ops-lead").is_approved());

        let standard = Candidate::prepare(
            snapshot(3),
            ControlEpoch::FIRST,
            RiskLevel::Standard,
            ValidationReport::all_passing(),
            None,
        )
        .expect("prepared");
        assert!(standard.is_approved());
    }

    #[test]
    fn epochs_never_travel_backwards() {
        let current = ControlEpoch::new(4);
        assert!(ControlEpoch::new(3).is_stale(current));
        assert!(!current.is_stale(current));
        assert_eq!(current.next(), ControlEpoch::new(5));
        assert_eq!(current.to_string(), "4");
    }

    #[test]
    fn candidates_round_trip_through_their_canonical_shape() {
        let candidate = Candidate::prepare(
            snapshot(4),
            ControlEpoch::new(2),
            RiskLevel::High,
            ValidationReport::all_passing(),
            Some(9),
        )
        .expect("prepared")
        .with_approval("ops-lead");
        let bytes = serde_json::to_vec(&candidate).expect("serializable");
        let parsed: Candidate = serde_json::from_slice(&bytes).expect("round trip");
        assert_eq!(parsed, candidate);

        let mut value: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        value["surprise"] = serde_json::Value::Bool(true);
        assert!(serde_json::from_value::<Candidate>(value).is_err());
    }
}
