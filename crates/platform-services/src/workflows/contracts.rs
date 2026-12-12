//! Canonical durable workflow contracts (KF06 CONT-02).
//!
//! These contracts deliberately separate immutable workflow metadata from executable
//! handler closures. A definition digest covers the canonical manifest, never a Rust
//! function pointer or deployment-local closure.

use std::future::Future;
use std::pin::Pin;

pub use kernel::identity::{CorrelationId, PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub use super::state_machine::WorkflowState;

pub const MAX_WORKFLOW_KEY_BYTES: usize = 128;
pub const MAX_STEPS_PER_WORKFLOW: usize = 1_024;
pub const MAX_STEP_FAN_OUT: usize = 256;
pub const MAX_RETRY_ATTEMPTS: u16 = 32;
pub const MAX_STEP_TIMEOUT_MS: u64 = 24 * 60 * 60 * 1_000;
pub const MAX_WORKFLOW_RUNTIME_MS: u64 = 30 * 24 * 60 * 60 * 1_000;
pub const MAX_EVENT_WAIT_TIMEOUT_MS: u64 = MAX_WORKFLOW_RUNTIME_MS;
pub const MAX_SIGNAL_RETENTION_MS: u64 = MAX_WORKFLOW_RUNTIME_MS;
pub const MAX_EVENT_CORRELATION_KEY_BYTES: usize = 256;
pub const MAX_WORKFLOW_SIGNAL_PAYLOAD_BYTES: usize = MAX_EVENT_PAYLOAD_BYTES - 4096;
pub const MAX_RETRY_DELAY_MS: u64 = 7 * 24 * 60 * 60 * 1_000;
pub const MAX_MANIFEST_BYTES: usize = 256 * 1024;
pub const MAX_WORKFLOW_PAYLOAD_BYTES: usize = 1024 * 1024;
pub const MAX_EVENT_PAYLOAD_BYTES: usize = 64 * 1024;
pub const MAX_EVENT_PAGE_SIZE: usize = 1_000;
pub const MIN_LEASE_TTL_MS: u64 = 1_000;
pub const MAX_LEASE_TTL_MS: u64 = 15 * 60 * 1_000;

/// Future type used by the async ports without requiring an async-trait macro.
pub type WorkflowPortFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, WorkflowPortError>> + Send + 'a>>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkflowContractError {
    #[error("{kind} must contain 1..={max} bytes and use a canonical identifier alphabet")]
    InvalidKey { kind: &'static str, max: usize },
    #[error("definition version must be greater than zero")]
    InvalidDefinitionVersion,
    #[error("definition digest must be 64 lowercase hexadecimal characters")]
    InvalidDigest,
    #[error("workflow definition has no steps or exceeds the step limit")]
    InvalidStepCount,
    #[error("step ordinal {found} is not the expected contiguous ordinal {expected}")]
    InvalidStepOrder { expected: usize, found: usize },
    #[error("duplicate step identifier '{0}'")]
    DuplicateStepId(String),
    #[error("step '{step_id}' refers to unknown dependency '{dependency}'")]
    UnknownDependency { step_id: String, dependency: String },
    #[error("step '{step_id}' has an invalid dependency '{dependency}'")]
    InvalidDependency { step_id: String, dependency: String },
    #[error("step '{0}' exceeds the dependency fan-out limit")]
    FanOutLimit(String),
    #[error("workflow step dependency graph contains a cycle")]
    DependencyCycle,
    #[error("retry policy exceeds configured bounds")]
    InvalidRetryPolicy,
    #[error("step timeout or workflow runtime is outside configured bounds")]
    InvalidTimeout,
    #[error("manifest exceeds the {limit}-byte canonical size limit (actual {actual})")]
    ManifestTooLarge { limit: usize, actual: usize },
    #[error("step outcome certainty does not match its terminal state")]
    InvalidOutcomeCertainty,
    #[error("workflow wake-up scope or instance does not match the commit")]
    InvalidWakeupScope,
    #[error("workflow scope contains an invalid or nil tenant identity")]
    InvalidScope,
    #[error("workflow state transition is invalid")]
    InvalidStateTransition,
    #[error("approval evidence reference is invalid or exceeds 512 bytes")]
    InvalidEvidenceReference,
    #[error("approval gate policy is invalid or exceeds configured bounds")]
    InvalidApprovalGate,
    #[error("approval decision or requested transition is invalid")]
    InvalidApprovalDecision,
    #[error("timer scope or instance does not match its atomic commit")]
    InvalidTimerScope,
    #[error("event-wait registration is invalid or exceeds configured bounds")]
    InvalidEventWait,
    #[error("signal identity, correlation key, payload or retention is invalid")]
    InvalidWorkflowSignal,
    #[error("compensation plan is empty, oversized, duplicated or out of scope")]
    InvalidCompensationPlan,
    #[error("payload exceeds the {limit}-byte size limit (actual {actual})")]
    PayloadTooLarge { limit: usize, actual: usize },
    #[error("manifest serialization failed: {0}")]
    Serialization(String),
}

macro_rules! validated_key {
    ($name:ident, $kind:literal) => {
        #[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            pub fn parse(value: impl Into<String>) -> Result<Self, WorkflowContractError> {
                let value = value.into();
                validate_key(&value, $kind)?;
                Ok(Self(value))
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = WorkflowContractError;

            fn try_from(value: String) -> Result<Self, Self::Error> {
                Self::parse(value)
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                self.as_str()
            }
        }
    };
}

fn validate_key(value: &str, kind: &'static str) -> Result<(), WorkflowContractError> {
    let valid = !value.is_empty()
        && value.len() <= MAX_WORKFLOW_KEY_BYTES
        && value.as_bytes()[0].is_ascii_lowercase()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
        })
        && !value.contains("..")
        && !value.ends_with('.')
        && !value.ends_with('-');
    if valid {
        Ok(())
    } else {
        Err(WorkflowContractError::InvalidKey {
            kind,
            max: MAX_WORKFLOW_KEY_BYTES,
        })
    }
}

validated_key!(WorkflowId, "workflow id");
validated_key!(StepId, "step id");
validated_key!(HandlerKey, "handler key");
validated_key!(WorkerId, "worker id");
validated_key!(PolicyVersion, "policy version");
validated_key!(WorkflowEventType, "workflow event type");
validated_key!(FailureClass, "failure class");
validated_key!(TimerKind, "timer kind");
validated_key!(WakeupReason, "wakeup reason");

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "tenant_id", rename_all = "snake_case")]
pub enum WorkflowScope {
    Platform,
    Tenant(TenantId),
}

impl WorkflowScope {
    /// Reject invalid tenant identities before they become persistence or isolation keys.
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        match self {
            Self::Platform => Ok(()),
            Self::Tenant(tenant_id) if !tenant_id.0.is_nil() => Ok(()),
            Self::Tenant(_) => Err(WorkflowContractError::InvalidScope),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct DefinitionVersion(u64);

impl DefinitionVersion {
    pub fn new(value: u64) -> Result<Self, WorkflowContractError> {
        if value == 0 {
            return Err(WorkflowContractError::InvalidDefinitionVersion);
        }
        Ok(Self(value))
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}

impl TryFrom<u64> for DefinitionVersion {
    type Error = WorkflowContractError;
    fn try_from(value: u64) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}
impl From<DefinitionVersion> for u64 {
    fn from(value: DefinitionVersion) -> Self {
        value.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DefinitionDigest(String);

impl DefinitionDigest {
    pub fn parse(value: impl Into<String>) -> Result<Self, WorkflowContractError> {
        let value = value.into();
        if value.len() != 64
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(WorkflowContractError::InvalidDigest);
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl TryFrom<String> for DefinitionDigest {
    type Error = WorkflowContractError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(value)
    }
}
impl From<DefinitionDigest> for String {
    fn from(value: DefinitionDigest) -> Self {
        value.0
    }
}

/// Digest of the normalized external request associated with a stable effect identity.
/// Reusing an `EffectId` with another request digest is an idempotency conflict.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct EffectRequestDigest(String);

impl EffectRequestDigest {
    pub fn parse(value: impl Into<String>) -> Result<Self, WorkflowContractError> {
        let value = value.into();
        if value.len() != 64
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(WorkflowContractError::InvalidDigest);
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Compute the request digest using the manifest's recursively sorted JSON object-key rule.
    pub fn for_payload(payload: &serde_json::Value) -> Result<Self, WorkflowContractError> {
        validate_payload(payload, MAX_WORKFLOW_PAYLOAD_BYTES)?;
        use sha2::Digest;
        let canonical = canonicalize_json(payload.clone());
        let bytes = serde_json::to_vec(&canonical)
            .map_err(|error| WorkflowContractError::Serialization(error.to_string()))?;
        let digest = sha2::Sha256::digest(bytes);
        let mut rendered = String::with_capacity(64);
        for byte in digest {
            use std::fmt::Write;
            write!(&mut rendered, "{byte:02x}")
                .map_err(|error| WorkflowContractError::Serialization(error.to_string()))?;
        }
        Self::parse(rendered)
    }
}
impl TryFrom<String> for EffectRequestDigest {
    type Error = WorkflowContractError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(value)
    }
}
impl From<EffectRequestDigest> for String {
    fn from(value: EffectRequestDigest) -> Self {
        value.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorkflowInstanceId(pub Uuid);

impl WorkflowInstanceId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
}

impl Default for WorkflowInstanceId {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AttemptId(pub Uuid);

impl Default for AttemptId {
    fn default() -> Self {
        Self::new()
    }
}

impl AttemptId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct RunGeneration(u64);

impl RunGeneration {
    pub fn new(value: u64) -> Result<Self, WorkflowPortError> {
        if value == 0 {
            return Err(WorkflowPortError::InvalidGeneration);
        }
        Ok(Self(value))
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}
impl TryFrom<u64> for RunGeneration {
    type Error = WorkflowPortError;
    fn try_from(value: u64) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}
impl From<RunGeneration> for u64 {
    fn from(value: RunGeneration) -> Self {
        value.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct InstanceVersion(u64);

impl InstanceVersion {
    pub fn new(value: u64) -> Result<Self, WorkflowPortError> {
        if value == 0 {
            return Err(WorkflowPortError::InvalidVersion);
        }
        Ok(Self(value))
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    pub const fn next(self) -> Option<Self> {
        match self.0.checked_add(1) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }
}
impl TryFrom<u64> for InstanceVersion {
    type Error = WorkflowPortError;
    fn try_from(value: u64) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}
impl From<InstanceVersion> for u64 {
    fn from(value: InstanceVersion) -> Self {
        value.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct EventSequence(u64);

impl EventSequence {
    pub fn new(value: u64) -> Result<Self, WorkflowPortError> {
        if value == 0 {
            return Err(WorkflowPortError::InvalidEventSequence);
        }
        Ok(Self(value))
    }

    pub const fn get(self) -> u64 {
        self.0
    }
}
impl TryFrom<u64> for EventSequence {
    type Error = WorkflowPortError;
    fn try_from(value: u64) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}
impl From<EventSequence> for u64 {
    fn from(value: EventSequence) -> Self {
        value.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u64", into = "u64")]
pub struct FenceGeneration(u64);

impl FenceGeneration {
    pub fn new(value: u64) -> Result<Self, WorkflowPortError> {
        if value == 0 {
            return Err(WorkflowPortError::InvalidGeneration);
        }
        Ok(Self(value))
    }
    pub const fn get(self) -> u64 {
        self.0
    }
}
impl TryFrom<u64> for FenceGeneration {
    type Error = WorkflowPortError;
    fn try_from(value: u64) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}
impl From<FenceGeneration> for u64 {
    fn from(value: FenceGeneration) -> Self {
        value.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DefinitionReference {
    pub scope: WorkflowScope,
    pub workflow_id: WorkflowId,
    pub version: DefinitionVersion,
    pub digest: DefinitionDigest,
}

impl DefinitionReference {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetryPolicy {
    /// Total execution attempts, including the first attempt.
    pub max_attempts: u16,
    pub initial_delay_ms: u64,
    pub max_delay_ms: u64,
    pub jitter_percent: u8,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 1,
            initial_delay_ms: 0,
            max_delay_ms: 0,
            jitter_percent: 0,
        }
    }
}

impl RetryPolicy {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        if self.max_attempts == 0
            || self.max_attempts > MAX_RETRY_ATTEMPTS
            || self.initial_delay_ms > self.max_delay_ms
            || self.max_delay_ms > MAX_RETRY_DELAY_MS
            || self.jitter_percent > 100
        {
            return Err(WorkflowContractError::InvalidRetryPolicy);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowStepManifest {
    pub step_id: StepId,
    pub ordinal: u16,
    pub handler_key: HandlerKey,
    pub compensation_handler_key: Option<HandlerKey>,
    pub dependencies: Vec<StepId>,
    pub timeout_ms: u64,
    pub retry_policy: RetryPolicy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefinitionCompatibility {
    Isolated,
    BackwardCompatible,
}

/// Immutable, executable-independent workflow contract.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowDefinitionManifest {
    pub workflow_id: WorkflowId,
    pub version: DefinitionVersion,
    pub schema_version: u16,
    /// Digest algorithm/canonicalization contract. Version 1 sorts object keys
    /// recursively, preserves array order and serializes JSON numbers through serde_json.
    pub canonicalization_version: u16,
    pub compatibility: DefinitionCompatibility,
    pub max_runtime_ms: u64,
    pub max_parallel_steps: u16,
    pub input_schema: Option<serde_json::Value>,
    pub output_schema: Option<serde_json::Value>,
    pub steps: Vec<WorkflowStepManifest>,
}

impl WorkflowDefinitionManifest {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        if self.steps.is_empty() || self.steps.len() > MAX_STEPS_PER_WORKFLOW {
            return Err(WorkflowContractError::InvalidStepCount);
        }
        if self.schema_version == 0
            || self.canonicalization_version != 1
            || self.max_runtime_ms == 0
            || self.max_runtime_ms > MAX_WORKFLOW_RUNTIME_MS
            || self.max_parallel_steps == 0
            || self.max_parallel_steps as usize > MAX_STEP_FAN_OUT
        {
            return Err(WorkflowContractError::InvalidTimeout);
        }

        let mut ids = std::collections::HashSet::with_capacity(self.steps.len());
        for (index, step) in self.steps.iter().enumerate() {
            if step.ordinal as usize != index {
                return Err(WorkflowContractError::InvalidStepOrder {
                    expected: index,
                    found: step.ordinal as usize,
                });
            }
            if !ids.insert(step.step_id.clone()) {
                return Err(WorkflowContractError::DuplicateStepId(
                    step.step_id.as_str().to_owned(),
                ));
            }
            if step.timeout_ms == 0 || step.timeout_ms > MAX_STEP_TIMEOUT_MS {
                return Err(WorkflowContractError::InvalidTimeout);
            }
            step.retry_policy.validate()?;
            if step.dependencies.len() > MAX_STEP_FAN_OUT {
                return Err(WorkflowContractError::FanOutLimit(
                    step.step_id.as_str().to_owned(),
                ));
            }
            let mut seen_dependencies = std::collections::HashSet::new();
            for dependency in &step.dependencies {
                if dependency == &step.step_id || !seen_dependencies.insert(dependency) {
                    return Err(WorkflowContractError::InvalidDependency {
                        step_id: step.step_id.as_str().to_owned(),
                        dependency: dependency.as_str().to_owned(),
                    });
                }
            }
        }

        let by_id: std::collections::HashMap<_, _> = self
            .steps
            .iter()
            .map(|step| (step.step_id.clone(), step.ordinal))
            .collect();
        let mut outgoing: std::collections::HashMap<StepId, Vec<StepId>> =
            std::collections::HashMap::with_capacity(self.steps.len());
        let mut indegree: std::collections::HashMap<StepId, usize> = self
            .steps
            .iter()
            .map(|step| (step.step_id.clone(), 0))
            .collect();

        for step in &self.steps {
            for dependency in &step.dependencies {
                let Some(dependency_ordinal) = by_id.get(dependency) else {
                    return Err(WorkflowContractError::UnknownDependency {
                        step_id: step.step_id.as_str().to_owned(),
                        dependency: dependency.as_str().to_owned(),
                    });
                };
                if *dependency_ordinal >= step.ordinal {
                    return Err(WorkflowContractError::InvalidDependency {
                        step_id: step.step_id.as_str().to_owned(),
                        dependency: dependency.as_str().to_owned(),
                    });
                }
                outgoing
                    .entry(dependency.clone())
                    .or_default()
                    .push(step.step_id.clone());
                *indegree.get_mut(&step.step_id).expect("step is indexed") += 1;
            }
        }
        if let Some((step_id, _)) = outgoing
            .iter()
            .find(|(_, children)| children.len() > MAX_STEP_FAN_OUT)
        {
            return Err(WorkflowContractError::FanOutLimit(
                step_id.as_str().to_owned(),
            ));
        }

        // Kahn's algorithm is retained even though ordinal dependencies are required
        // to point backward; it makes the DAG invariant explicit for future adapters.
        let mut ready: std::collections::VecDeque<StepId> = indegree
            .iter()
            .filter_map(|(id, degree)| (*degree == 0).then_some(id.clone()))
            .collect();
        let mut visited = 0usize;
        while let Some(id) = ready.pop_front() {
            visited += 1;
            if let Some(children) = outgoing.get(&id) {
                for child in children {
                    let degree = indegree.get_mut(child).expect("child is indexed");
                    *degree -= 1;
                    if *degree == 0 {
                        ready.push_back(child.clone());
                    }
                }
            }
        }
        if visited != self.steps.len() {
            return Err(WorkflowContractError::DependencyCycle);
        }
        Ok(())
    }

    /// Canonical JSON uses recursively sorted object keys while preserving array order.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, WorkflowContractError> {
        self.validate()?;
        let value = serde_json::to_value(self)
            .map_err(|error| WorkflowContractError::Serialization(error.to_string()))?;
        let canonical = canonicalize_json(value);
        let bytes = serde_json::to_vec(&canonical)
            .map_err(|error| WorkflowContractError::Serialization(error.to_string()))?;
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(WorkflowContractError::ManifestTooLarge {
                limit: MAX_MANIFEST_BYTES,
                actual: bytes.len(),
            });
        }
        Ok(bytes)
    }

    pub fn digest(&self) -> Result<DefinitionDigest, WorkflowContractError> {
        use sha2::Digest;
        let digest = sha2::Sha256::digest(self.canonical_bytes()?);
        let mut rendered = String::with_capacity(64);
        for byte in digest {
            use std::fmt::Write;
            write!(&mut rendered, "{byte:02x}")
                .map_err(|error| WorkflowContractError::Serialization(error.to_string()))?;
        }
        DefinitionDigest::parse(rendered)
    }

    pub fn reference(
        &self,
        scope: WorkflowScope,
    ) -> Result<DefinitionReference, WorkflowContractError> {
        scope.validate()?;
        Ok(DefinitionReference {
            scope,
            workflow_id: self.workflow_id.clone(),
            version: self.version,
            digest: self.digest()?,
        })
    }
}

fn canonicalize_json(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Array(values) => {
            serde_json::Value::Array(values.into_iter().map(canonicalize_json).collect())
        }
        serde_json::Value::Object(values) => {
            let sorted: std::collections::BTreeMap<_, _> = values.into_iter().collect();
            let mut output = serde_json::Map::new();
            for (key, value) in sorted {
                output.insert(key, canonicalize_json(value));
            }
            serde_json::Value::Object(output)
        }
        scalar => scalar,
    }
}

pub fn validate_payload(
    payload: &serde_json::Value,
    limit: usize,
) -> Result<(), WorkflowContractError> {
    let size = serde_json::to_vec(payload)
        .map_err(|error| WorkflowContractError::Serialization(error.to_string()))?
        .len();
    if size > limit {
        return Err(WorkflowContractError::PayloadTooLarge {
            limit,
            actual: size,
        });
    }
    Ok(())
}

/// Attempts share an effect identity across retries. An explicitly new run generation
/// or reviewed replay creates a new identity; attempt UUIDs are intentionally excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EffectId(pub Uuid);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
    Forward,
    Compensation,
}

impl EffectId {
    pub fn derive(
        scope: &WorkflowScope,
        instance_id: WorkflowInstanceId,
        generation: RunGeneration,
        step_id: &StepId,
        kind: EffectKind,
        effect_slot: &str,
    ) -> Result<Self, WorkflowContractError> {
        scope.validate()?;
        if instance_id.0.is_nil() {
            return Err(WorkflowContractError::InvalidWakeupScope);
        }
        validate_key(effect_slot, "effect slot")?;
        #[derive(Serialize)]
        struct Identity<'a> {
            contract: &'static str,
            scope: &'a WorkflowScope,
            instance_id: WorkflowInstanceId,
            generation: u64,
            step_id: &'a StepId,
            kind: EffectKind,
            effect_slot: &'a str,
        }
        let identity = Identity {
            contract: "eghil-workflow-effect-v1",
            scope,
            instance_id,
            generation: generation.get(),
            step_id,
            kind,
            effect_slot,
        };
        let bytes = serde_json::to_vec(&identity)
            .map_err(|error| WorkflowContractError::Serialization(error.to_string()))?;
        Ok(Self(Uuid::new_v5(&Uuid::NAMESPACE_OID, &bytes)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeCertainty {
    NotAccepted,
    Accepted,
    Indeterminate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepAttemptState {
    Intent,
    Running,
    Succeeded,
    RetryableFailure,
    PermanentFailure,
    Indeterminate,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DefinitionRegistration {
    pub reference: DefinitionReference,
    pub inserted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkflowPortError {
    #[error("workflow record was not found")]
    NotFound,
    #[error("immutable definition version already exists with a different digest")]
    DefinitionVersionConflict,
    #[error("optimistic workflow version conflict")]
    VersionConflict,
    #[error("workflow scope does not match the record scope")]
    ScopeMismatch,
    #[error("workflow transition is not allowed")]
    IllegalTransition,
    #[error("execution lease is held by another worker")]
    LeaseHeld,
    #[error("execution lease was lost or fenced by a newer generation")]
    LeaseLost,
    #[error("idempotency identity is already bound to a different request")]
    IdempotencyConflict,
    #[error("workflow payload exceeds its configured bound")]
    PayloadTooLarge,
    #[error("event page size is outside supported bounds")]
    InvalidPageSize,
    #[error("lease TTL is outside configured bounds")]
    InvalidLeaseTtl,
    #[error("run generation must be greater than zero")]
    InvalidGeneration,
    #[error("instance version must be greater than zero")]
    InvalidVersion,
    #[error("event sequence must be greater than zero")]
    InvalidEventSequence,
    #[error("database or adapter operation failed: {0}")]
    Adapter(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowLease {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub owner_id: WorkerId,
    pub lease_id: Uuid,
    pub fence_generation: FenceGeneration,
    /// Database-authoritative UTC epoch milliseconds, never caller wall-clock input.
    pub expires_at_epoch_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowInstanceRecord {
    pub scope: WorkflowScope,
    pub id: WorkflowInstanceId,
    pub definition: DefinitionReference,
    pub state: WorkflowState,
    pub input: serde_json::Value,
    pub current_output: serde_json::Value,
    pub current_step: Option<StepId>,
    pub run_generation: RunGeneration,
    pub version: InstanceVersion,
    pub created_at_epoch_ms: u64,
    pub updated_at_epoch_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CreateWorkflowInstance {
    pub scope: WorkflowScope,
    pub id: WorkflowInstanceId,
    pub definition: DefinitionReference,
    pub input: serde_json::Value,
    pub created_event_id: Uuid,
    pub created_event_type: WorkflowEventType,
    pub created_event_payload: serde_json::Value,
    pub actor: Option<PrincipalId>,
    pub correlation_id: Option<CorrelationId>,
    pub wakeup: Option<WorkflowWakeup>,
    pub scheduled_timer: Option<WorkflowTimer>,
}

impl CreateWorkflowInstance {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        self.definition.validate()?;
        if self.id.0.is_nil()
            || self.created_event_id.is_nil()
            || self.scope != self.definition.scope
        {
            return Err(WorkflowContractError::InvalidWakeupScope);
        }
        validate_payload(&self.input, MAX_WORKFLOW_PAYLOAD_BYTES)?;
        validate_payload(&self.created_event_payload, MAX_EVENT_PAYLOAD_BYTES)?;
        if let Some(wakeup) = &self.wakeup {
            if wakeup.scope != self.scope
                || wakeup.instance_id != self.id
                || wakeup.event_id != self.created_event_id
                || wakeup.not_before_delay_ms > MAX_RETRY_DELAY_MS
            {
                return Err(WorkflowContractError::InvalidWakeupScope);
            }
        }
        if let Some(timer) = &self.scheduled_timer {
            timer.validate()?;
            if timer.scope != self.scope
                || timer.instance_id != self.id
                || timer.generation.get() != 1
            {
                return Err(WorkflowContractError::InvalidTimerScope);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowEvent {
    pub event_id: Uuid,
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub sequence: EventSequence,
    pub instance_version: InstanceVersion,
    pub event_type: WorkflowEventType,
    pub actor: Option<PrincipalId>,
    pub correlation_id: Option<CorrelationId>,
    pub causation_id: Option<Uuid>,
    pub payload: serde_json::Value,
    pub occurred_at_epoch_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowWakeup {
    pub event_id: Uuid,
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub reason: WakeupReason,
    /// Database-relative delay before this wake-up becomes claimable. Durable
    /// adapters MUST add this to their own clock, never a caller timestamp.
    #[serde(default)]
    pub not_before_delay_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalGateIntent {
    pub gate_id: StepId,
    pub policy_version: PolicyVersion,
    pub required_approvals: u8,
    pub expires_after_ms: u64,
    pub require_distinct_approvers: bool,
    pub dual_control: bool,
}

impl ApprovalGateIntent {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        if self.required_approvals == 0
            || self.required_approvals > 8
            || self.expires_after_ms == 0
            || self.expires_after_ms > MAX_WORKFLOW_RUNTIME_MS
            || (self.dual_control
                && (self.required_approvals < 2 || !self.require_distinct_approvers))
        {
            return Err(WorkflowContractError::InvalidApprovalGate);
        }
        Ok(())
    }
}

/// State transition, event append and wake-up enqueue are one atomic repository commit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowTransitionCommit {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub event_id: Uuid,
    pub expected_version: InstanceVersion,
    pub expected_state: WorkflowState,
    pub new_state: WorkflowState,
    pub new_current_step: Option<StepId>,
    pub new_output: Option<serde_json::Value>,
    pub event_type: WorkflowEventType,
    pub event_payload: serde_json::Value,
    pub actor: Option<PrincipalId>,
    pub correlation_id: Option<CorrelationId>,
    pub causation_id: Option<Uuid>,
    pub wakeup: Option<WorkflowWakeup>,
    pub approval_gate: Option<ApprovalGateIntent>,
    pub scheduled_timer: Option<WorkflowTimer>,
}

impl WorkflowTransitionCommit {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        if self.event_id.is_nil() || self.instance_id.0.is_nil() {
            return Err(WorkflowContractError::InvalidWakeupScope);
        }
        if let Some(output) = &self.new_output {
            validate_payload(output, MAX_WORKFLOW_PAYLOAD_BYTES)?;
        }
        validate_payload(&self.event_payload, MAX_EVENT_PAYLOAD_BYTES)?;
        if !self.expected_state.can_transition_to(self.new_state) {
            return Err(WorkflowContractError::InvalidStateTransition);
        }
        if let Some(wakeup) = &self.wakeup {
            if wakeup.scope != self.scope
                || wakeup.instance_id != self.instance_id
                || wakeup.event_id != self.event_id
                || wakeup.not_before_delay_ms > MAX_RETRY_DELAY_MS
            {
                return Err(WorkflowContractError::InvalidWakeupScope);
            }
        }
        match (self.new_state, &self.approval_gate) {
            (WorkflowState::WaitingForApproval, Some(gate)) => gate.validate()?,
            (WorkflowState::WaitingForApproval, None) => {
                return Err(WorkflowContractError::InvalidApprovalGate)
            }
            (_, Some(_)) => return Err(WorkflowContractError::InvalidApprovalGate),
            _ => {}
        }
        if let Some(timer) = &self.scheduled_timer {
            timer.validate()?;
            if timer.scope != self.scope
                || timer.instance_id != self.instance_id
                || self.new_state.is_terminal()
            {
                return Err(WorkflowContractError::InvalidTimerScope);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowCheckpointRecord {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub run_generation: RunGeneration,
    pub step_id: StepId,
    pub attempt_id: AttemptId,
    pub effect_id: EffectId,
    pub output: serde_json::Value,
    pub output_sha256: String,
    pub completed_at_epoch_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepAttemptIntent {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub run_generation: RunGeneration,
    pub step_id: StepId,
    pub attempt_id: AttemptId,
    pub attempt_number: u16,
    pub effect_id: EffectId,
    /// SHA-256 of the normalized external request; stable across attempts for one effect.
    pub request_digest: EffectRequestDigest,
    pub input: serde_json::Value,
}

impl StepAttemptIntent {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        if self.instance_id.0.is_nil() || self.attempt_id.0.is_nil() || self.effect_id.0.is_nil() {
            return Err(WorkflowContractError::InvalidWakeupScope);
        }
        if self.attempt_number == 0 || self.attempt_number > MAX_RETRY_ATTEMPTS {
            return Err(WorkflowContractError::InvalidRetryPolicy);
        }
        validate_payload(&self.input, MAX_WORKFLOW_PAYLOAD_BYTES)?;
        if self.request_digest != EffectRequestDigest::for_payload(&self.input)? {
            return Err(WorkflowContractError::InvalidDigest);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepCompletionCommit {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub event_id: Uuid,
    pub expected_instance_version: InstanceVersion,
    pub run_generation: RunGeneration,
    pub lease_id: Uuid,
    pub lease_owner_id: WorkerId,
    pub fence_generation: FenceGeneration,
    pub attempt_id: AttemptId,
    pub expected_state: WorkflowState,
    pub step_id: StepId,
    pub effect_id: EffectId,
    pub outcome: StepAttemptState,
    pub certainty: OutcomeCertainty,
    pub failure_class: Option<FailureClass>,
    pub output: Option<serde_json::Value>,
    pub next_state: WorkflowState,
    pub next_step: Option<StepId>,
    pub event_type: WorkflowEventType,
    pub event_payload: serde_json::Value,
    pub wakeup: Option<WorkflowWakeup>,
    pub approval_gate: Option<ApprovalGateIntent>,
    pub scheduled_timer: Option<WorkflowTimer>,
}

impl StepCompletionCommit {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        if self.event_id.is_nil()
            || self.lease_id.is_nil()
            || self.instance_id.0.is_nil()
            || self.attempt_id.0.is_nil()
            || self.effect_id.0.is_nil()
        {
            return Err(WorkflowContractError::InvalidWakeupScope);
        }
        match (self.outcome, self.certainty) {
            (StepAttemptState::Succeeded, OutcomeCertainty::Accepted)
                if self.output.is_some() && self.failure_class.is_none() => {}
            (
                StepAttemptState::RetryableFailure | StepAttemptState::PermanentFailure,
                OutcomeCertainty::NotAccepted,
            ) if self.output.is_none() && self.failure_class.is_some() => {}
            (StepAttemptState::Indeterminate, OutcomeCertainty::Indeterminate)
                if self.output.is_none() && self.failure_class.is_some() => {}
            _ => return Err(WorkflowContractError::InvalidOutcomeCertainty),
        }
        if !self.expected_state.can_transition_to(self.next_state) {
            return Err(WorkflowContractError::InvalidStateTransition);
        }
        let outcome_target_is_valid = match self.outcome {
            StepAttemptState::Succeeded => matches!(
                self.next_state,
                WorkflowState::Running
                    | WorkflowState::Waiting
                    | WorkflowState::WaitingForApproval
                    | WorkflowState::Suspended
                    | WorkflowState::Compensating
                    | WorkflowState::Completed
            ),
            StepAttemptState::RetryableFailure => matches!(
                self.next_state,
                WorkflowState::Running | WorkflowState::Waiting
            ),
            StepAttemptState::PermanentFailure => matches!(
                self.next_state,
                WorkflowState::Failed | WorkflowState::Compensating | WorkflowState::Quarantined
            ),
            StepAttemptState::Indeterminate => self.next_state == WorkflowState::Quarantined,
            StepAttemptState::Intent | StepAttemptState::Running => false,
        };
        if !outcome_target_is_valid {
            return Err(WorkflowContractError::InvalidOutcomeCertainty);
        }
        if let Some(output) = &self.output {
            validate_payload(output, MAX_WORKFLOW_PAYLOAD_BYTES)?;
        }
        validate_payload(&self.event_payload, MAX_EVENT_PAYLOAD_BYTES)?;
        if let Some(wakeup) = &self.wakeup {
            if wakeup.scope != self.scope
                || wakeup.instance_id != self.instance_id
                || wakeup.event_id != self.event_id
                || wakeup.not_before_delay_ms > MAX_RETRY_DELAY_MS
            {
                return Err(WorkflowContractError::InvalidWakeupScope);
            }
        }
        if self.outcome == StepAttemptState::Indeterminate
            && self.next_state != WorkflowState::Quarantined
        {
            return Err(WorkflowContractError::InvalidOutcomeCertainty);
        }
        match (self.next_state, &self.approval_gate) {
            (WorkflowState::WaitingForApproval, Some(gate)) => gate.validate()?,
            (WorkflowState::WaitingForApproval, None) => {
                return Err(WorkflowContractError::InvalidApprovalGate)
            }
            (_, Some(_)) => return Err(WorkflowContractError::InvalidApprovalGate),
            _ => {}
        }
        if let Some(timer) = &self.scheduled_timer {
            timer.validate()?;
            if timer.scope != self.scope
                || timer.instance_id != self.instance_id
                || self.next_state.is_terminal()
            {
                return Err(WorkflowContractError::InvalidTimerScope);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepAttemptRecord {
    pub intent: StepAttemptIntent,
    pub state: StepAttemptState,
    pub certainty: Option<OutcomeCertainty>,
    pub output: Option<serde_json::Value>,
    pub failure_class: Option<FailureClass>,
    pub started_at_epoch_ms: u64,
    pub finished_at_epoch_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BeginCompensationCommit {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub expected_instance_version: InstanceVersion,
    pub expected_state: WorkflowState,
    pub run_generation: RunGeneration,
    pub lease_id: Uuid,
    pub lease_owner_id: WorkerId,
    pub fence_generation: FenceGeneration,
    pub event_id: Uuid,
    pub event_type: WorkflowEventType,
    pub event_payload: serde_json::Value,
    pub wakeup: Option<WorkflowWakeup>,
    pub plan: Vec<CompensationIntent>,
}

impl BeginCompensationCommit {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        if self.instance_id.0.is_nil()
            || self.lease_id.is_nil()
            || self.event_id.is_nil()
            || self.plan.is_empty()
            || self.plan.len() > MAX_STEPS_PER_WORKFLOW
            || !self
                .expected_state
                .can_transition_to(WorkflowState::Compensating)
        {
            return Err(WorkflowContractError::InvalidCompensationPlan);
        }
        validate_payload(&self.event_payload, MAX_EVENT_PAYLOAD_BYTES)?;
        let mut compensation_ids = std::collections::HashSet::new();
        let mut source_step_ids = std::collections::HashSet::new();
        let mut effect_ids = std::collections::HashSet::new();
        let mut reverse_ordinals = std::collections::HashSet::new();
        for (index, item) in self.plan.iter().enumerate() {
            item.validate()?;
            if item.scope != self.scope
                || item.instance_id != self.instance_id
                || item.run_generation != self.run_generation
            {
                return Err(WorkflowContractError::InvalidCompensationPlan);
            }
            if item.effect_id.0.is_nil()
                || item.reverse_ordinal as usize != index
                || !compensation_ids.insert(item.compensation_step_id.clone())
                || !source_step_ids.insert(item.source_step_id.clone())
                || !effect_ids.insert(item.effect_id)
                || !reverse_ordinals.insert(item.reverse_ordinal)
            {
                return Err(WorkflowContractError::InvalidCompensationPlan);
            }
        }
        if let Some(wakeup) = &self.wakeup {
            if wakeup.scope != self.scope
                || wakeup.instance_id != self.instance_id
                || wakeup.event_id != self.event_id
                || wakeup.not_before_delay_ms > MAX_RETRY_DELAY_MS
            {
                return Err(WorkflowContractError::InvalidWakeupScope);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompensationIntent {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub run_generation: RunGeneration,
    pub source_step_id: StepId,
    pub compensation_step_id: StepId,
    pub reverse_ordinal: u16,
    pub effect_id: EffectId,
    pub request_payload: serde_json::Value,
    pub request_digest: EffectRequestDigest,
}

impl CompensationIntent {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        if self.instance_id.0.is_nil() || self.effect_id.0.is_nil() {
            return Err(WorkflowContractError::InvalidCompensationPlan);
        }
        validate_payload(&self.request_payload, MAX_WORKFLOW_PAYLOAD_BYTES)?;
        if self.request_digest != EffectRequestDigest::for_payload(&self.request_payload)? {
            return Err(WorkflowContractError::InvalidDigest);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompensationRecord {
    pub intent: CompensationIntent,
    pub state: StepAttemptState,
    pub certainty: Option<OutcomeCertainty>,
    /// Number of times a worker durably crossed Intent -> Running.
    /// Incremented before an external compensation handler is invoked.
    pub attempts: u16,
    pub last_error_class: Option<FailureClass>,
    /// Idempotency key for the most recently committed lifecycle event.
    #[serde(default)]
    pub last_event_id: Option<Uuid>,
    /// Digest of the event type and semantic commit payload, binding an event ID to one outcome.
    #[serde(default)]
    pub last_event_payload_digest: Option<EffectRequestDigest>,
    pub updated_at_epoch_ms: u64,
}

/// Atomically records that one compensation intent has been claimed for execution.
/// The database verifies the current workflow lease, `Compensating` state, run generation,
/// and that every earlier reverse ordinal has already succeeded. A false result means
/// another worker or a prior attempt already owns/advanced this lifecycle; it MUST NOT
/// invoke the external compensation handler.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompensationStartCommit {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub run_generation: RunGeneration,
    pub compensation_step_id: StepId,
    pub effect_id: EffectId,
    pub lease: WorkflowLease,
    pub event_id: Uuid,
    pub event_type: WorkflowEventType,
    pub event_payload: serde_json::Value,
}

impl CompensationStartCommit {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        validate_payload(&self.event_payload, MAX_EVENT_PAYLOAD_BYTES)?;
        if self.instance_id.0.is_nil()
            || self.effect_id.0.is_nil()
            || self.event_id.is_nil()
            || self.lease.lease_id.is_nil()
            || self.lease.instance_id != self.instance_id
            || self.lease.scope != self.scope
        {
            return Err(WorkflowContractError::InvalidCompensationPlan);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompensationOutcomeCommit {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub run_generation: RunGeneration,
    pub compensation_step_id: StepId,
    pub effect_id: EffectId,
    pub lease_id: Uuid,
    pub lease_owner_id: WorkerId,
    pub fence_generation: FenceGeneration,
    pub outcome: StepAttemptState,
    pub certainty: OutcomeCertainty,
    pub failure_class: Option<FailureClass>,
    pub event_id: Uuid,
    pub event_type: WorkflowEventType,
    pub event_payload: serde_json::Value,
    pub wakeup: Option<WorkflowWakeup>,
}

impl CompensationOutcomeCommit {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        if self.instance_id.0.is_nil()
            || self.effect_id.0.is_nil()
            || self.lease_id.is_nil()
            || self.event_id.is_nil()
        {
            return Err(WorkflowContractError::InvalidCompensationPlan);
        }
        validate_payload(&self.event_payload, MAX_EVENT_PAYLOAD_BYTES)?;
        if let Some(wakeup) = &self.wakeup {
            if wakeup.scope != self.scope
                || wakeup.instance_id != self.instance_id
                || wakeup.event_id != self.event_id
                || wakeup.not_before_delay_ms > MAX_RETRY_DELAY_MS
            {
                return Err(WorkflowContractError::InvalidWakeupScope);
            }
        }
        let valid = matches!(
            (self.outcome, self.certainty),
            (StepAttemptState::Succeeded, OutcomeCertainty::Accepted)
                | (
                    StepAttemptState::RetryableFailure | StepAttemptState::PermanentFailure,
                    OutcomeCertainty::NotAccepted
                )
                | (
                    StepAttemptState::Indeterminate,
                    OutcomeCertainty::Indeterminate
                )
        );
        if !valid {
            return Err(WorkflowContractError::InvalidOutcomeCertainty);
        }
        let requires_failure_class = matches!(
            self.outcome,
            StepAttemptState::RetryableFailure
                | StepAttemptState::PermanentFailure
                | StepAttemptState::Indeterminate
        );
        if requires_failure_class != self.failure_class.is_some() {
            return Err(WorkflowContractError::InvalidCompensationPlan);
        }
        // A retryable outcome must atomically enqueue its delayed continuation. A successful
        // outcome may enqueue the next reverse-ordinal item. Permanent and indeterminate
        // outcomes require explicit reconciliation and may not auto-replay.
        if self.outcome == StepAttemptState::RetryableFailure && self.wakeup.is_none() {
            return Err(WorkflowContractError::InvalidCompensationPlan);
        }
        if self.wakeup.is_some()
            && !matches!(
                self.outcome,
                StepAttemptState::Succeeded | StepAttemptState::RetryableFailure
            )
        {
            return Err(WorkflowContractError::InvalidCompensationPlan);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalDecision {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub gate_id: StepId,
    pub idempotency_id: Uuid,
    pub principal: PrincipalId,
    pub policy_version: PolicyVersion,
    pub approved: bool,
    pub evidence_reference: Option<String>,
}

impl ApprovalDecision {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        if self.instance_id.0.is_nil() || self.idempotency_id.is_nil() || self.principal.0.is_nil()
        {
            return Err(WorkflowContractError::InvalidApprovalDecision);
        }
        if let Some(reference) = &self.evidence_reference {
            if reference.is_empty()
                || reference.len() > 512
                || reference.chars().any(char::is_control)
            {
                return Err(WorkflowContractError::InvalidEvidenceReference);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalDecisionRecord {
    pub decision: ApprovalDecision,
    /// Database-authoritative commit time.
    pub committed_at_epoch_ms: u64,
    pub expires_at_epoch_ms: Option<u64>,
}

/// Approval decision and resulting workflow transition are one idempotent database commit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApprovalDecisionCommit {
    pub decision: ApprovalDecision,
    pub expected_instance_version: InstanceVersion,
    pub next_state: WorkflowState,
    pub next_step: Option<StepId>,
    pub event_id: Uuid,
    pub event_type: WorkflowEventType,
    pub event_payload: serde_json::Value,
    pub wakeup: Option<WorkflowWakeup>,
}

impl ApprovalDecisionCommit {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.decision.validate()?;
        let target_is_valid = if self.decision.approved {
            matches!(
                self.next_state,
                WorkflowState::WaitingForApproval
                    | WorkflowState::Running
                    | WorkflowState::Resuming
            )
        } else {
            matches!(
                self.next_state,
                WorkflowState::WaitingForApproval
                    | WorkflowState::Failed
                    | WorkflowState::Cancelled
                    | WorkflowState::Quarantined
            )
        };
        if self.event_id.is_nil()
            || !WorkflowState::WaitingForApproval.can_transition_to(self.next_state)
            || !target_is_valid
        {
            return Err(WorkflowContractError::InvalidApprovalDecision);
        }
        validate_payload(&self.event_payload, MAX_EVENT_PAYLOAD_BYTES)?;
        if let Some(wakeup) = &self.wakeup {
            if wakeup.scope != self.decision.scope
                || wakeup.instance_id != self.decision.instance_id
                || wakeup.event_id != self.event_id
            {
                return Err(WorkflowContractError::InvalidWakeupScope);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApprovalDecisionCommitResult {
    pub decision: ApprovalDecisionRecord,
    pub instance: WorkflowInstanceRecord,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowTimer {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub timer_id: Uuid,
    pub due_at_epoch_ms: u64,
    pub generation: RunGeneration,
    pub kind: TimerKind,
}

impl WorkflowTimer {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        if self.instance_id.0.is_nil() || self.timer_id.is_nil() || self.due_at_epoch_ms == 0 {
            return Err(WorkflowContractError::InvalidTimerScope);
        }
        Ok(())
    }
}

/// A workflow whose immutable definition deadline was reached and atomically failed or
/// quarantined. The deadline is held in the database as an authoritative timestamp; this
/// record is returned as evidence and deliberately does not accept a caller clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowDeadlineExpiryRecord {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub run_generation: RunGeneration,
    pub deadline_at_epoch_ms: u64,
    /// Failed when no outcome is ambiguous; quarantined when a step/compensation may have
    /// crossed an external side-effect boundary when the deadline elapsed.
    pub terminal_state: WorkflowState,
    pub event_id: Uuid,
}

/// Durable state of a one-shot event wait. A workflow instance may have at most one
/// active wait in a run generation; after a match it transitions to Resuming.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowEventWaitStatus {
    Waiting,
    Matched,
    /// A signal matched while the workflow was suspended. The matched event is durable,
    /// but its wake-up is deferred until the workflow transitions back to Resuming.
    MatchedSuspended,
    TimedOut,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowEventWaitRecord {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub run_generation: RunGeneration,
    pub wait_id: Uuid,
    pub event_type: WorkflowEventType,
    pub correlation_key: String,
    pub timeout_after_ms: u64,
    pub expires_at_epoch_ms: u64,
    pub timeout_timer_id: Option<Uuid>,
    pub registered_by_lease_id: Uuid,
    pub registered_by_owner_id: WorkerId,
    pub registered_by_fence_generation: FenceGeneration,
    pub status: WorkflowEventWaitStatus,
    pub matched_signal_id: Option<Uuid>,
    pub matched_signal_digest: Option<String>,
    pub matched_at_epoch_ms: Option<u64>,
}

impl WorkflowEventWaitRecord {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        if self.instance_id.0.is_nil()
            || self.wait_id.is_nil()
            || self.registered_by_lease_id.is_nil()
            || self.registered_by_owner_id.as_str().is_empty()
            || self.registered_by_owner_id.as_str().len() > 128
            || WorkerId::parse(self.registered_by_owner_id.as_str().to_owned()).is_err()
            || self.expires_at_epoch_ms == 0
            || self.timeout_after_ms == 0
            || self.timeout_after_ms > MAX_EVENT_WAIT_TIMEOUT_MS
            || !valid_event_correlation_key(&self.correlation_key)
            || self.registered_by_fence_generation.get() == 0
        {
            return Err(WorkflowContractError::InvalidEventWait);
        }
        match self.status {
            WorkflowEventWaitStatus::Waiting => {
                if self
                    .timeout_timer_id
                    .is_none_or(|timer_id| timer_id.is_nil())
                    || self.matched_signal_id.is_some()
                    || self.matched_signal_digest.is_some()
                    || self.matched_at_epoch_ms.is_some()
                {
                    return Err(WorkflowContractError::InvalidEventWait);
                }
            }
            WorkflowEventWaitStatus::Matched | WorkflowEventWaitStatus::MatchedSuspended => {
                if self.matched_signal_id.is_none()
                    || self
                        .matched_signal_digest
                        .as_deref()
                        .is_none_or(|v| !valid_sha256(v))
                    || self.matched_at_epoch_ms.is_none()
                {
                    return Err(WorkflowContractError::InvalidEventWait);
                }
            }
            WorkflowEventWaitStatus::TimedOut | WorkflowEventWaitStatus::Cancelled => {
                if self.matched_signal_id.is_some()
                    || self.matched_signal_digest.is_some()
                    || self.matched_at_epoch_ms.is_some()
                {
                    return Err(WorkflowContractError::InvalidEventWait);
                }
            }
        }
        Ok(())
    }
}

/// An authenticated workflow execution lease is the only authority that may register a wait.
/// The timeout is relative; adapters derive `expires_at` from their database clock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventWaitRegistration {
    pub lease: WorkflowLease,
    pub wait_id: Uuid,
    pub event_type: WorkflowEventType,
    pub correlation_key: String,
    pub timeout_after_ms: u64,
}

impl EventWaitRegistration {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.lease.scope.validate()?;
        if self.lease.instance_id.0.is_nil()
            || self.lease.lease_id.is_nil()
            || self.lease.expires_at_epoch_ms == 0
            || self.lease.owner_id.as_str().is_empty()
            || self.lease.owner_id.as_str().len() > 128
            || WorkerId::parse(self.lease.owner_id.as_str().to_owned()).is_err()
            || self.lease.fence_generation.get() == 0
            || self.wait_id.is_nil()
            || self.timeout_after_ms == 0
            || self.timeout_after_ms > MAX_EVENT_WAIT_TIMEOUT_MS
            || !valid_event_correlation_key(&self.correlation_key)
        {
            return Err(WorkflowContractError::InvalidEventWait);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowEventWaitRegistrationResult {
    pub wait: WorkflowEventWaitRecord,
    pub already_registered: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowSignalStatus {
    Pending,
    Matched,
    Expired,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowSignalRecord {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub run_generation: RunGeneration,
    pub signal_id: Uuid,
    pub event_type: WorkflowEventType,
    pub correlation_key: String,
    pub producer_id: PrincipalId,
    pub payload: serde_json::Value,
    pub payload_digest: String,
    pub retention_ms: u64,
    pub received_at_epoch_ms: u64,
    pub expires_at_epoch_ms: u64,
    pub status: WorkflowSignalStatus,
    pub matched_wait_id: Option<Uuid>,
    pub matched_at_epoch_ms: Option<u64>,
}

impl WorkflowSignalRecord {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        validate_payload(&self.payload, MAX_WORKFLOW_SIGNAL_PAYLOAD_BYTES)?;
        if self.instance_id.0.is_nil()
            || self.signal_id.is_nil()
            || self.producer_id.0.is_nil()
            || self.received_at_epoch_ms == 0
            || self.expires_at_epoch_ms <= self.received_at_epoch_ms
            || self.received_at_epoch_ms.checked_add(self.retention_ms)
                != Some(self.expires_at_epoch_ms)
            || self.retention_ms == 0
            || self.retention_ms > MAX_SIGNAL_RETENTION_MS
            || !valid_event_correlation_key(&self.correlation_key)
            || !valid_sha256(&self.payload_digest)
            || EffectRequestDigest::for_payload(&self.payload)
                .map(|digest| digest.as_str().to_owned())
                .ok()
                .as_deref()
                != Some(self.payload_digest.as_str())
        {
            return Err(WorkflowContractError::InvalidWorkflowSignal);
        }
        match self.status {
            WorkflowSignalStatus::Pending | WorkflowSignalStatus::Expired => {
                if self.matched_wait_id.is_some() || self.matched_at_epoch_ms.is_some() {
                    return Err(WorkflowContractError::InvalidWorkflowSignal);
                }
            }
            WorkflowSignalStatus::Matched => {
                if self.matched_wait_id.is_none() || self.matched_at_epoch_ms.is_none() {
                    return Err(WorkflowContractError::InvalidWorkflowSignal);
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowSignalCommand {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub run_generation: RunGeneration,
    pub signal_id: Uuid,
    pub event_type: WorkflowEventType,
    pub correlation_key: String,
    pub producer_id: PrincipalId,
    pub payload: serde_json::Value,
    pub retention_ms: u64,
}

impl WorkflowSignalCommand {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        validate_payload(&self.payload, MAX_WORKFLOW_SIGNAL_PAYLOAD_BYTES)?;
        if self.instance_id.0.is_nil()
            || self.signal_id.is_nil()
            || self.producer_id.0.is_nil()
            || self.retention_ms == 0
            || self.retention_ms > MAX_SIGNAL_RETENTION_MS
            || !valid_event_correlation_key(&self.correlation_key)
        {
            return Err(WorkflowContractError::InvalidWorkflowSignal);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowSignalAcceptance {
    pub signal: WorkflowSignalRecord,
    pub matched_wait_id: Option<Uuid>,
    pub already_accepted: bool,
}

fn valid_event_correlation_key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_EVENT_CORRELATION_KEY_BYTES
        && !value.trim().is_empty()
        && !value.bytes().any(|byte| byte.is_ascii_control())
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowTimerClaim {
    pub timer: WorkflowTimer,
    pub lease_id: Uuid,
    pub owner_id: WorkerId,
    pub fence_generation: FenceGeneration,
    pub lease_expires_at_epoch_ms: u64,
}

impl WorkflowTimerClaim {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.timer.validate()?;
        if self.lease_id.is_nil()
            || self.lease_expires_at_epoch_ms == 0
            || self.lease_expires_at_epoch_ms <= self.timer.due_at_epoch_ms
        {
            return Err(WorkflowContractError::InvalidTimerScope);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimerClaimCompletion {
    pub claim: WorkflowTimerClaim,
    pub event_id: Uuid,
    pub event_type: WorkflowEventType,
    pub event_payload: serde_json::Value,
    pub wakeup: WorkflowWakeup,
}

impl TimerClaimCompletion {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.claim.validate()?;
        validate_payload(&self.event_payload, MAX_EVENT_PAYLOAD_BYTES)?;
        if self.event_id.is_nil()
            || self.wakeup.scope != self.claim.timer.scope
            || self.wakeup.instance_id != self.claim.timer.instance_id
            || self.wakeup.event_id != self.event_id
            || self.wakeup.not_before_delay_ms > MAX_RETRY_DELAY_MS
        {
            return Err(WorkflowContractError::InvalidWakeupScope);
        }
        Ok(())
    }
}

pub fn validate_page_size(limit: usize) -> Result<(), WorkflowPortError> {
    if limit == 0 || limit > MAX_EVENT_PAGE_SIZE {
        return Err(WorkflowPortError::InvalidPageSize);
    }
    Ok(())
}

pub fn validate_lease_ttl(ttl_ms: u64) -> Result<(), WorkflowPortError> {
    if !(MIN_LEASE_TTL_MS..=MAX_LEASE_TTL_MS).contains(&ttl_ms) {
        return Err(WorkflowPortError::InvalidLeaseTtl);
    }
    Ok(())
}

/// Definition versions are immutable within `(scope, workflow_id, version)`. Re-registering
/// the exact digest is idempotent; attempting to replace it with different content MUST fail.
pub trait WorkflowDefinitionRegistry: Send + Sync {
    fn register<'a>(
        &'a self,
        scope: WorkflowScope,
        manifest: WorkflowDefinitionManifest,
    ) -> WorkflowPortFuture<'a, DefinitionRegistration>;

    fn get<'a>(
        &'a self,
        reference: &'a DefinitionReference,
    ) -> WorkflowPortFuture<'a, Option<WorkflowDefinitionManifest>>;
}

/// Repository writes use optimistic `InstanceVersion` compare-and-swap semantics.
/// Every mutation is scope-qualified. Create appends the initial event and optional wake-up/timer
/// atomically; transition commits append event/outbox rows, approval-gate creation and timer
/// scheduling in the same database transaction. Step completion commits its checkpoint, attempt,
/// event, wake-up and timer in one transaction.
pub trait WorkflowRepository: Send + Sync {
    fn create<'a>(
        &'a self,
        command: CreateWorkflowInstance,
    ) -> WorkflowPortFuture<'a, WorkflowInstanceRecord>;

    fn get<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
    ) -> WorkflowPortFuture<'a, Option<WorkflowInstanceRecord>>;

    fn commit_transition<'a>(
        &'a self,
        command: WorkflowTransitionCommit,
    ) -> WorkflowPortFuture<'a, WorkflowInstanceRecord>;

    /// Must atomically finalize the attempt, advance the instance/checkpoint, append
    /// the event and enqueue the optional wake-up. Implementations must verify the
    /// current database-time lease and exact fencing generation in the same transaction.
    fn commit_step_completion<'a>(
        &'a self,
        command: StepCompletionCommit,
    ) -> WorkflowPortFuture<'a, WorkflowInstanceRecord>;

    /// Atomically transition into Compensating and persist the complete bounded plan,
    /// event and optional wake-up before any compensation side effect is dispatched.
    /// Implementations must enforce exact execution lease identity/fencing and optimistic version.
    fn begin_compensation<'a>(
        &'a self,
        command: BeginCompensationCommit,
    ) -> WorkflowPortFuture<'a, WorkflowInstanceRecord>;
}

/// Lease adapters use database time, exact `(lease_id, owner_id, fence_generation)` predicates,
/// bounded TTLs and monotonically increasing fencing generations. Caller clocks are not trusted.
pub trait WorkflowExecutionLeaseStore: Send + Sync {
    fn acquire<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        owner_id: WorkerId,
        ttl_ms: u64,
    ) -> WorkflowPortFuture<'a, WorkflowLease>;

    fn renew<'a>(
        &'a self,
        lease: WorkflowLease,
        ttl_ms: u64,
    ) -> WorkflowPortFuture<'a, WorkflowLease>;

    fn release<'a>(&'a self, lease: WorkflowLease) -> WorkflowPortFuture<'a, ()>;
}

/// Marker for database-authoritative lease stores suitable for clustered workflow
/// execution. Process-local queues and in-memory lease maps MUST NOT implement this
/// trait. The dispatcher requires this marker so a local fallback cannot be wired
/// accidentally into a multi-replica runtime.
pub trait DurableWorkflowExecutionLeaseStore: WorkflowExecutionLeaseStore {}

/// `begin` persists an immutable intent before dispatch. A repeated effect identity with a
/// different request digest is an idempotency conflict, not a second execution.
pub trait StepAttemptStore: Send + Sync {
    /// Persist the idempotent effect intent before any handler is invoked.
    fn begin<'a>(&'a self, intent: StepAttemptIntent) -> WorkflowPortFuture<'a, StepAttemptRecord>;

    /// Atomically transition Intent -> Running only while the exact workflow lease
    /// is current. Returns true only for the caller that performed the transition.
    /// A false result MUST NOT invoke the external handler again.
    fn mark_running<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        attempt_id: AttemptId,
        lease: WorkflowLease,
    ) -> WorkflowPortFuture<'a, bool>;

    fn get<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        attempt_id: AttemptId,
    ) -> WorkflowPortFuture<'a, Option<StepAttemptRecord>>;

    /// Returns the latest attempt for a stable effect identity. Implementations
    /// order by attempt_number and reject a request-digest mismatch.
    fn latest_for_effect<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        effect_id: EffectId,
    ) -> WorkflowPortFuture<'a, Option<StepAttemptRecord>>;
}

/// Checkpoints are append-only, ordered by canonical step ordinal and bounded by page size.
pub trait WorkflowCheckpointStore: Send + Sync {
    fn list_for_instance<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        after_step: Option<StepId>,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowCheckpointRecord>>;
}

/// Compensation intents are durable before external calls. Safe-to-attempt results are
/// returned in reverse dependency order; uncertain outcomes are exposed separately for
/// reconciliation and are never replayed blindly.
/// Platform worker discovery for durable saga compensation. This returns only
/// instance identities; the compensation ledger remains the authority for the
/// next reverse-ordinal action and its replay safety. Implementations must use
/// database time and scope predicates, and must never return terminal or expired
/// instances.
pub trait WorkflowCompensationWorkDiscovery: Send + Sync {
    /// Returns explicit scope + identity pairs. Platform worker adapters may scan
    /// platform and tenant namespaces only when constructed with platform authority;
    /// tenant adapters must return only their fixed tenant scope.
    fn list_compensating_work<'a>(
        &'a self,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<(WorkflowScope, WorkflowInstanceId)>>;
}

pub trait CompensationStore: Send + Sync {
    /// Atomically performs Intent/RetryableFailure -> Running under the current execution
    /// lease, enforces reverse-order dependencies, increments the attempt counter and appends
    /// a start event. A false result MUST NOT invoke the external handler.
    fn mark_running<'a>(&'a self, command: CompensationStartCommit)
        -> WorkflowPortFuture<'a, bool>;

    /// Commits outcome, append-only event and optional wake-up atomically after verifying
    /// the exact current worker lease/fence. Only a durably Running intent may be finalized.
    /// Repeating the identical event ID is idempotent; ambiguous outcomes remain quarantined.
    fn commit_outcome<'a>(
        &'a self,
        outcome: CompensationOutcomeCommit,
    ) -> WorkflowPortFuture<'a, ()>;

    /// Only safe-to-attempt records are returned. Running, permanent and indeterminate
    /// records are deliberately excluded and must be inspected through list_reconciliation.
    fn list_pending<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<CompensationRecord>>;

    /// Returns records that must never be blindly replayed: a worker may have died after
    /// the external side effect, or the handler proved a permanent/uncertain outcome.
    fn list_reconciliation<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<CompensationRecord>>;
}

/// Current durable approval-gate state used to make an optimistic service decision.
/// `observed_at_epoch_ms` and `expires_at_epoch_ms` are database-clock values; callers must
/// never substitute their local wall clock. The final decision transaction rechecks every field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalGateSnapshot {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub gate_id: StepId,
    pub policy_version: PolicyVersion,
    pub required_approvals: u8,
    pub approved_count: u8,
    pub require_distinct_approvers: bool,
    pub dual_control: bool,
    pub expires_at_epoch_ms: u64,
    pub resolved: bool,
    pub observed_at_epoch_ms: u64,
}

impl ApprovalGateSnapshot {
    pub fn validate(&self) -> Result<(), WorkflowContractError> {
        self.scope.validate()?;
        if self.instance_id.0.is_nil()
            || self.required_approvals == 0
            || self.required_approvals > 8
            || self.approved_count > self.required_approvals
            || self.expires_at_epoch_ms == 0
            || self.observed_at_epoch_ms == 0
            || (self.dual_control
                && (self.required_approvals < 2 || !self.require_distinct_approvers))
        {
            return Err(WorkflowContractError::InvalidApprovalGate);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalGateExpiryRecord {
    pub scope: WorkflowScope,
    pub instance_id: WorkflowInstanceId,
    pub gate_id: StepId,
    pub policy_version: PolicyVersion,
    pub expired_at_epoch_ms: u64,
    /// True only when this sweep changed a WaitingForApproval instance to Failed.
    pub workflow_failed: bool,
}

/// Decisions are authenticated/authorized by the service before this port is called. The adapter
/// enforces idempotency on `(scope, instance_id, gate_id, idempotency_id)` and commits the decision,
/// gate tally/resolution, instance transition, event and wake-up in one database transaction.
/// Distinct-approver and policy-version checks must be evaluated against the persisted gate.
pub trait ApprovalStore: Send + Sync {
    fn decide<'a>(
        &'a self,
        command: ApprovalDecisionCommit,
    ) -> WorkflowPortFuture<'a, ApprovalDecisionCommitResult>;
}

/// Operational approval port. Reads are explicitly scope-qualified and return database-clock
/// snapshots. `expire_due` must lock the workflow instance before its gate (the same lock order
/// as `decide`), update the instance/gate and append the expiry event in one transaction.
pub trait ApprovalOperationsStore: ApprovalStore {
    fn get_gate<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        gate_id: &'a StepId,
    ) -> WorkflowPortFuture<'a, ApprovalGateSnapshot>;

    fn get_decision<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        gate_id: &'a StepId,
        idempotency_id: Uuid,
    ) -> WorkflowPortFuture<'a, Option<ApprovalDecisionRecord>>;

    fn expire_due<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<ApprovalGateExpiryRecord>>;
}

/// Timer rows are scheduled only as part of a `WorkflowRepository` transaction. Timer claims
/// are database-time claims with exact lease/fence identity. Claim limits and TTLs must be bounded;
/// expired claims may be reclaimed only with a newer fence.
pub trait TimerStore: Send + Sync {
    /// Claim due timers using database time and fenced leases.
    fn claim_due<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        owner_id: WorkerId,
        limit: usize,
        lease_ttl_ms: u64,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowTimerClaim>>;
    fn renew_claim<'a>(
        &'a self,
        claim: WorkflowTimerClaim,
        lease_ttl_ms: u64,
    ) -> WorkflowPortFuture<'a, WorkflowTimerClaim>;
    /// Atomically mark the exact claim fired, append its timer event and enqueue its wake-up.
    fn complete_claim<'a>(&'a self, completion: TimerClaimCompletion)
        -> WorkflowPortFuture<'a, ()>;
    fn cancel<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        timer_id: Uuid,
    ) -> WorkflowPortFuture<'a, ()>;
}

/// Deadline expiry is decided by the database clock and committed with the terminal
/// transition, append-only event, timer cancellation and execution-lease revocation.
/// Durable event-wait inbox. Registration and signal acceptance are separate entry points,
/// but adapters serialize both on the workflow instance row so signal-before-wait and
/// wait-before-signal have identical exactly-once matching semantics.
pub trait WorkflowEventWaitStore: Send + Sync {
    fn register_wait<'a>(
        &'a self,
        registration: EventWaitRegistration,
    ) -> WorkflowPortFuture<'a, WorkflowEventWaitRegistrationResult>;

    fn accept_signal<'a>(
        &'a self,
        command: WorkflowSignalCommand,
    ) -> WorkflowPortFuture<'a, WorkflowSignalAcceptance>;

    /// Mark buffered signals whose matching-retention window elapsed as expired.
    /// Matched signal receipts remain immutable provenance and are not expired by this sweep.
    fn expire_due_signals<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        limit: usize,
    ) -> WorkflowPortFuture<'a, usize>;

    fn get_wait<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        wait_id: Uuid,
    ) -> WorkflowPortFuture<'a, Option<WorkflowEventWaitRecord>>;
}

pub trait WorkflowDeadlineStore: Send + Sync {
    fn expire_due<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowDeadlineExpiryRecord>>;
}

/// Event history is append-only, monotonically sequenced per workflow instance and read with
/// bounded pages. Callers cannot choose or rewrite the event sequence.
pub trait WorkflowEventStore: Send + Sync {
    fn read_after<'a>(
        &'a self,
        scope: &'a WorkflowScope,
        instance_id: WorkflowInstanceId,
        after: Option<EventSequence>,
        limit: usize,
    ) -> WorkflowPortFuture<'a, Vec<WorkflowEvent>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_wait_contract_requires_exact_wait_state_shape() {
        let scope = WorkflowScope::Tenant(TenantId::new());
        let mut wait = WorkflowEventWaitRecord {
            scope,
            instance_id: WorkflowInstanceId::new(),
            run_generation: RunGeneration::new(1).unwrap(),
            wait_id: Uuid::new_v4(),
            event_type: WorkflowEventType::parse("invoice.paid").unwrap(),
            correlation_key: "invoice:inv-42".into(),
            timeout_after_ms: 30_000,
            expires_at_epoch_ms: 50_000,
            timeout_timer_id: Some(Uuid::new_v4()),
            registered_by_lease_id: Uuid::new_v4(),
            registered_by_owner_id: WorkerId::parse("worker-a").unwrap(),
            registered_by_fence_generation: FenceGeneration::new(2).unwrap(),
            status: WorkflowEventWaitStatus::Waiting,
            matched_signal_id: None,
            matched_signal_digest: None,
            matched_at_epoch_ms: None,
        };
        assert!(wait.validate().is_ok());
        wait.timeout_timer_id = None;
        assert_eq!(
            wait.validate(),
            Err(WorkflowContractError::InvalidEventWait)
        );

        wait.status = WorkflowEventWaitStatus::Matched;
        wait.matched_signal_id = Some(Uuid::new_v4());
        wait.matched_signal_digest = Some("a".repeat(64));
        wait.matched_at_epoch_ms = Some(40_000);
        assert!(wait.validate().is_ok());
        wait.status = WorkflowEventWaitStatus::MatchedSuspended;
        assert!(wait.validate().is_ok());
        wait.matched_signal_digest = Some("A".repeat(64));
        assert_eq!(
            wait.validate(),
            Err(WorkflowContractError::InvalidEventWait)
        );
    }

    #[test]
    fn workflow_signal_digest_and_match_provenance_are_content_bound() {
        let scope = WorkflowScope::Platform;
        let payload = serde_json::json!({"invoice_id":"inv-42","amount":1250});
        let digest = EffectRequestDigest::for_payload(&payload)
            .unwrap()
            .as_str()
            .to_owned();
        let signal = WorkflowSignalRecord {
            scope,
            instance_id: WorkflowInstanceId::new(),
            run_generation: RunGeneration::new(3).unwrap(),
            signal_id: Uuid::new_v4(),
            event_type: WorkflowEventType::parse("invoice.paid").unwrap(),
            correlation_key: "invoice:inv-42".into(),
            producer_id: PrincipalId(Uuid::new_v4()),
            payload: payload.clone(),
            payload_digest: digest,
            retention_ms: 60_000,
            received_at_epoch_ms: 10_000,
            expires_at_epoch_ms: 70_000,
            status: WorkflowSignalStatus::Matched,
            matched_wait_id: Some(Uuid::new_v4()),
            matched_at_epoch_ms: Some(20_000),
        };
        assert!(signal.validate().is_ok());
        let mut wrong_expiry = signal.clone();
        wrong_expiry.expires_at_epoch_ms += 1;
        assert_eq!(
            wrong_expiry.validate(),
            Err(WorkflowContractError::InvalidWorkflowSignal)
        );
        let mut tampered = signal.clone();
        tampered.payload["amount"] = serde_json::json!(1251);
        assert_eq!(
            tampered.validate(),
            Err(WorkflowContractError::InvalidWorkflowSignal)
        );
        let mut missing_match = signal;
        missing_match.matched_wait_id = None;
        assert_eq!(
            missing_match.validate(),
            Err(WorkflowContractError::InvalidWorkflowSignal)
        );
    }

    #[test]
    fn signal_command_rejects_empty_or_unbounded_correlation_keys() {
        let mut command = WorkflowSignalCommand {
            scope: WorkflowScope::Platform,
            instance_id: WorkflowInstanceId::new(),
            run_generation: RunGeneration::new(1).unwrap(),
            signal_id: Uuid::new_v4(),
            event_type: WorkflowEventType::parse("invoice.paid").unwrap(),
            correlation_key: "invoice:42".into(),
            producer_id: PrincipalId(Uuid::new_v4()),
            payload: serde_json::json!({"ok":true}),
            retention_ms: 60_000,
        };
        assert!(command.validate().is_ok());
        command.correlation_key.clear();
        assert_eq!(
            command.validate(),
            Err(WorkflowContractError::InvalidWorkflowSignal)
        );
        command.correlation_key = "x".repeat(MAX_EVENT_CORRELATION_KEY_BYTES + 1);
        assert_eq!(
            command.validate(),
            Err(WorkflowContractError::InvalidWorkflowSignal)
        );
    }

    fn sample_manifest() -> WorkflowDefinitionManifest {
        WorkflowDefinitionManifest {
            workflow_id: WorkflowId::parse("billing.invoice").unwrap(),
            version: DefinitionVersion::new(1).unwrap(),
            schema_version: 1,
            canonicalization_version: 1,
            compatibility: DefinitionCompatibility::Isolated,
            max_runtime_ms: 60_000,
            max_parallel_steps: 4,
            input_schema: Some(serde_json::json!({"type": "object", "required": ["amount"]})),
            output_schema: None,
            steps: vec![
                WorkflowStepManifest {
                    step_id: StepId::parse("validate").unwrap(),
                    ordinal: 0,
                    handler_key: HandlerKey::parse("billing.validate.v1").unwrap(),
                    compensation_handler_key: None,
                    dependencies: vec![],
                    timeout_ms: 5_000,
                    retry_policy: RetryPolicy::default(),
                },
                WorkflowStepManifest {
                    step_id: StepId::parse("issue").unwrap(),
                    ordinal: 1,
                    handler_key: HandlerKey::parse("billing.issue.v1").unwrap(),
                    compensation_handler_key: Some(HandlerKey::parse("billing.void.v1").unwrap()),
                    dependencies: vec![StepId::parse("validate").unwrap()],
                    timeout_ms: 10_000,
                    retry_policy: RetryPolicy::default(),
                },
            ],
        }
    }

    #[test]
    fn stable_identifiers_reject_noncanonical_values() {
        assert!(WorkflowId::parse("billing.payment").is_ok());
        assert!(WorkflowId::parse("Billing.Payment").is_err());
        assert!(WorkflowId::parse("../billing").is_err());
        assert!(StepId::parse("authorize-payment").is_ok());
    }

    #[test]
    fn retry_policy_enforces_total_attempt_and_delay_bounds() {
        assert!(RetryPolicy::default().validate().is_ok());
        assert!(RetryPolicy {
            max_attempts: MAX_RETRY_ATTEMPTS + 1,
            ..RetryPolicy::default()
        }
        .validate()
        .is_err());
        assert!(RetryPolicy {
            initial_delay_ms: 100,
            max_delay_ms: 10,
            ..RetryPolicy::default()
        }
        .validate()
        .is_err());
    }

    #[test]
    fn generation_and_instance_versions_are_nonzero_and_checked() {
        assert!(RunGeneration::new(0).is_err());
        assert_eq!(RunGeneration::new(7).unwrap().get(), 7);
        let max = InstanceVersion::new(u64::MAX).unwrap();
        assert!(max.next().is_none());
    }

    #[test]
    fn payload_size_is_bounded_by_serialized_bytes() {
        let value = serde_json::json!({"value": "x".repeat(128)});
        assert!(validate_payload(&value, 256).is_ok());
        assert!(validate_payload(&value, 32).is_err());
    }

    #[test]
    fn serde_cannot_construct_zero_definition_or_generation_values() {
        assert!(serde_json::from_str::<DefinitionVersion>("0").is_err());
        assert!(serde_json::from_str::<RunGeneration>("0").is_err());
        assert!(serde_json::from_str::<InstanceVersion>("0").is_err());
        assert!(serde_json::from_str::<FenceGeneration>("0").is_err());
        assert!(serde_json::from_str::<EventSequence>("0").is_err());
    }

    #[test]
    fn step_attempt_intent_digest_must_match_normalized_input() {
        let scope = WorkflowScope::Tenant(TenantId::new());
        let input = serde_json::json!({"invoice_id":"inv-42", "amount": 900});
        let intent = StepAttemptIntent {
            scope: scope.clone(),
            instance_id: WorkflowInstanceId::new(),
            run_generation: RunGeneration::new(1).unwrap(),
            step_id: StepId::parse("capture").unwrap(),
            attempt_id: AttemptId::new(),
            attempt_number: 1,
            effect_id: EffectId(Uuid::new_v4()),
            request_digest: EffectRequestDigest::for_payload(&input).unwrap(),
            input: input.clone(),
        };
        assert!(intent.validate().is_ok());
        let invalid = StepAttemptIntent {
            request_digest: EffectRequestDigest::for_payload(&serde_json::json!({"amount": 901}))
                .unwrap(),
            ..intent
        };
        assert_eq!(
            invalid.validate(),
            Err(WorkflowContractError::InvalidDigest)
        );
    }

    #[test]
    fn effect_request_digest_is_strict_sha256_hex() {
        assert!(EffectRequestDigest::parse("a".repeat(64)).is_ok());
        assert!(EffectRequestDigest::parse("A".repeat(64)).is_err());
        assert!(EffectRequestDigest::parse("z".repeat(64)).is_err());
        assert!(EffectRequestDigest::parse("a".repeat(63)).is_err());
        let first =
            EffectRequestDigest::for_payload(&serde_json::json!({"amount": 10, "currency": "INR"}))
                .unwrap();
        let reordered =
            EffectRequestDigest::for_payload(&serde_json::json!({"currency": "INR", "amount": 10}))
                .unwrap();
        let changed =
            EffectRequestDigest::for_payload(&serde_json::json!({"amount": 11, "currency": "INR"}))
                .unwrap();
        assert_eq!(first, reordered);
        assert_ne!(first, changed);
    }

    #[test]
    fn attempt_identity_is_stable_across_retries_but_scoped_and_generation_bound() {
        let scope = WorkflowScope::Tenant(TenantId::new());
        let instance = WorkflowInstanceId::new();
        let step = StepId::parse("charge-card").unwrap();
        let generation = RunGeneration::new(1).unwrap();
        let first = EffectId::derive(
            &scope,
            instance,
            generation,
            &step,
            EffectKind::Forward,
            "capture",
        )
        .unwrap();
        let retry = EffectId::derive(
            &scope,
            instance,
            generation,
            &step,
            EffectKind::Forward,
            "capture",
        )
        .unwrap();
        let next_run = EffectId::derive(
            &scope,
            instance,
            RunGeneration::new(2).unwrap(),
            &step,
            EffectKind::Forward,
            "capture",
        )
        .unwrap();
        assert_eq!(first, retry);
        assert_ne!(first, next_run);
        let other_scope = WorkflowScope::Tenant(TenantId::new());
        let other_tenant = EffectId::derive(
            &other_scope,
            instance,
            generation,
            &step,
            EffectKind::Forward,
            "capture",
        )
        .unwrap();
        assert_ne!(first, other_tenant);
    }

    #[test]
    fn canonical_definition_digest_is_stable_and_content_sensitive() {
        let mut left = sample_manifest();
        let first = left.digest().unwrap();
        let same = left.digest().unwrap();
        assert_eq!(first, same);
        let mut reordered = sample_manifest();
        reordered.input_schema =
            Some(serde_json::from_str(r#"{"required":["amount"],"type":"object"}"#).unwrap());
        assert_eq!(first, reordered.digest().unwrap());
        left.steps[1].handler_key = HandlerKey::parse("invoice.issue.v2").unwrap();
        assert_ne!(first, left.digest().unwrap());
    }

    #[test]
    fn completion_rejects_uncertain_success_and_mismatched_wakeup() {
        let commit = StepCompletionCommit {
            scope: WorkflowScope::Platform,
            instance_id: WorkflowInstanceId::new(),
            event_id: Uuid::new_v4(),
            expected_instance_version: InstanceVersion::new(1).unwrap(),
            run_generation: RunGeneration::new(1).unwrap(),
            lease_id: Uuid::new_v4(),
            lease_owner_id: WorkerId::parse("worker-a").unwrap(),
            fence_generation: FenceGeneration::new(1).unwrap(),
            attempt_id: AttemptId::new(),
            expected_state: WorkflowState::Running,
            step_id: StepId::parse("charge").unwrap(),
            effect_id: EffectId(Uuid::new_v4()),
            outcome: StepAttemptState::Succeeded,
            certainty: OutcomeCertainty::Indeterminate,
            failure_class: None,
            output: Some(serde_json::json!({"ok":true})),
            next_state: WorkflowState::Running,
            next_step: None,
            event_type: WorkflowEventType::parse("step.completed").unwrap(),
            event_payload: serde_json::json!({}),
            wakeup: None,
            approval_gate: None,
            scheduled_timer: None,
        };
        assert_eq!(
            commit.validate(),
            Err(WorkflowContractError::InvalidOutcomeCertainty)
        );
    }

    #[test]
    fn wakeup_must_reference_the_same_event_and_instance_scope() {
        let scope = WorkflowScope::Platform;
        let instance_id = WorkflowInstanceId::new();
        let commit = StepCompletionCommit {
            scope: scope.clone(),
            instance_id,
            event_id: Uuid::new_v4(),
            expected_instance_version: InstanceVersion::new(1).unwrap(),
            run_generation: RunGeneration::new(1).unwrap(),
            lease_id: Uuid::new_v4(),
            lease_owner_id: WorkerId::parse("worker-a").unwrap(),
            fence_generation: FenceGeneration::new(1).unwrap(),
            attempt_id: AttemptId::new(),
            expected_state: WorkflowState::Running,
            step_id: StepId::parse("charge").unwrap(),
            effect_id: EffectId(Uuid::new_v4()),
            outcome: StepAttemptState::Succeeded,
            certainty: OutcomeCertainty::Accepted,
            failure_class: None,
            output: Some(serde_json::json!({"ok": true})),
            next_state: WorkflowState::Running,
            next_step: None,
            event_type: WorkflowEventType::parse("step.completed").unwrap(),
            event_payload: serde_json::json!({}),
            wakeup: Some(WorkflowWakeup {
                event_id: Uuid::new_v4(),
                scope,
                instance_id,
                reason: WakeupReason::parse("workflow.continue").unwrap(),
                not_before_delay_ms: 0,
            }),
            approval_gate: None,
            scheduled_timer: None,
        };
        assert_eq!(
            commit.validate(),
            Err(WorkflowContractError::InvalidWakeupScope)
        );
    }

    #[test]
    fn permanent_step_failure_cannot_mark_workflow_completed() {
        let commit = StepCompletionCommit {
            scope: WorkflowScope::Platform,
            instance_id: WorkflowInstanceId::new(),
            event_id: Uuid::new_v4(),
            expected_instance_version: InstanceVersion::new(1).unwrap(),
            run_generation: RunGeneration::new(1).unwrap(),
            lease_id: Uuid::new_v4(),
            lease_owner_id: WorkerId::parse("worker-a").unwrap(),
            fence_generation: FenceGeneration::new(1).unwrap(),
            attempt_id: AttemptId::new(),
            expected_state: WorkflowState::Running,
            step_id: StepId::parse("charge").unwrap(),
            effect_id: EffectId(Uuid::new_v4()),
            outcome: StepAttemptState::PermanentFailure,
            certainty: OutcomeCertainty::NotAccepted,
            failure_class: Some(FailureClass::parse("workflow.permanent").unwrap()),
            output: None,
            next_state: WorkflowState::Completed,
            next_step: None,
            event_type: WorkflowEventType::parse("step.failed").unwrap(),
            event_payload: serde_json::json!({}),
            wakeup: None,
            approval_gate: None,
            scheduled_timer: None,
        };
        assert_eq!(
            commit.validate(),
            Err(WorkflowContractError::InvalidOutcomeCertainty)
        );
    }

    #[test]
    fn failed_completion_requires_a_typed_failure_class() {
        let mut commit = StepCompletionCommit {
            scope: WorkflowScope::Platform,
            instance_id: WorkflowInstanceId::new(),
            event_id: Uuid::new_v4(),
            expected_instance_version: InstanceVersion::new(1).unwrap(),
            run_generation: RunGeneration::new(1).unwrap(),
            lease_id: Uuid::new_v4(),
            lease_owner_id: WorkerId::parse("worker-a").unwrap(),
            fence_generation: FenceGeneration::new(1).unwrap(),
            attempt_id: AttemptId::new(),
            expected_state: WorkflowState::Running,
            step_id: StepId::parse("charge").unwrap(),
            effect_id: EffectId(Uuid::new_v4()),
            outcome: StepAttemptState::Indeterminate,
            certainty: OutcomeCertainty::Indeterminate,
            failure_class: None,
            output: None,
            next_state: WorkflowState::Quarantined,
            next_step: None,
            event_type: WorkflowEventType::parse("workflow.step.indeterminate").unwrap(),
            event_payload: serde_json::json!({}),
            wakeup: None,
            approval_gate: None,
            scheduled_timer: None,
        };
        assert_eq!(
            commit.validate(),
            Err(WorkflowContractError::InvalidOutcomeCertainty)
        );
        commit.failure_class = Some(FailureClass::parse("workflow.uncertain").unwrap());
        assert!(commit.validate().is_ok());
    }

    #[test]
    fn indeterminate_completion_must_quarantine_the_workflow() {
        let mut commit = StepCompletionCommit {
            scope: WorkflowScope::Platform,
            instance_id: WorkflowInstanceId::new(),
            event_id: Uuid::new_v4(),
            expected_instance_version: InstanceVersion::new(1).unwrap(),
            run_generation: RunGeneration::new(1).unwrap(),
            lease_id: Uuid::new_v4(),
            lease_owner_id: WorkerId::parse("worker-a").unwrap(),
            fence_generation: FenceGeneration::new(1).unwrap(),
            attempt_id: AttemptId::new(),
            expected_state: WorkflowState::Running,
            step_id: StepId::parse("charge").unwrap(),
            effect_id: EffectId(Uuid::new_v4()),
            outcome: StepAttemptState::Indeterminate,
            certainty: OutcomeCertainty::Indeterminate,
            failure_class: Some(FailureClass::parse("workflow.uncertain").unwrap()),
            output: None,
            next_state: WorkflowState::Quarantined,
            next_step: None,
            event_type: WorkflowEventType::parse("step.indeterminate").unwrap(),
            event_payload: serde_json::json!({}),
            wakeup: None,
            approval_gate: None,
            scheduled_timer: None,
        };
        assert!(commit.validate().is_ok());
        commit.next_state = WorkflowState::Running;
        assert_eq!(
            commit.validate(),
            Err(WorkflowContractError::InvalidOutcomeCertainty)
        );
    }

    #[test]
    fn tenant_scope_rejects_nil_tenant_identity() {
        assert!(WorkflowScope::Platform.validate().is_ok());
        assert!(WorkflowScope::Tenant(TenantId::new()).validate().is_ok());
        assert_eq!(
            WorkflowScope::Tenant(TenantId(Uuid::nil())).validate(),
            Err(WorkflowContractError::InvalidScope)
        );
    }

    #[test]
    fn dual_control_approval_requires_two_distinct_approvers() {
        let valid = ApprovalGateIntent {
            gate_id: StepId::parse("finance.release").unwrap(),
            policy_version: PolicyVersion::parse("finance.policy.v2").unwrap(),
            required_approvals: 2,
            expires_after_ms: 60_000,
            require_distinct_approvers: true,
            dual_control: true,
        };
        assert!(valid.validate().is_ok());
        let invalid = ApprovalGateIntent {
            required_approvals: 1,
            ..valid
        };
        assert_eq!(
            invalid.validate(),
            Err(WorkflowContractError::InvalidApprovalGate)
        );
    }

    #[test]
    fn approval_decisions_require_authenticated_non_nil_identity() {
        let decision = ApprovalDecision {
            scope: WorkflowScope::Tenant(TenantId::new()),
            instance_id: WorkflowInstanceId::new(),
            gate_id: StepId::parse("release").unwrap(),
            idempotency_id: Uuid::new_v4(),
            principal: PrincipalId(Uuid::new_v4()),
            policy_version: PolicyVersion::parse("approval.v1").unwrap(),
            approved: true,
            evidence_reference: Some("evidence://ticket/123".into()),
        };
        assert!(decision.validate().is_ok());
        let invalid = ApprovalDecision {
            idempotency_id: Uuid::nil(),
            ..decision
        };
        assert_eq!(
            invalid.validate(),
            Err(WorkflowContractError::InvalidApprovalDecision)
        );
    }

    #[test]
    fn approval_decision_commit_requires_waiting_gate_transition_and_correlated_event() {
        let decision = ApprovalDecision {
            scope: WorkflowScope::Platform,
            instance_id: WorkflowInstanceId::new(),
            gate_id: StepId::parse("release").unwrap(),
            idempotency_id: Uuid::new_v4(),
            principal: PrincipalId(Uuid::new_v4()),
            policy_version: PolicyVersion::parse("release.policy.v1").unwrap(),
            approved: true,
            evidence_reference: None,
        };
        let event_id = Uuid::new_v4();
        let commit = ApprovalDecisionCommit {
            decision: decision.clone(),
            expected_instance_version: InstanceVersion::new(4).unwrap(),
            next_state: WorkflowState::Running,
            next_step: Some(StepId::parse("publish").unwrap()),
            event_id,
            event_type: WorkflowEventType::parse("workflow.approval.accepted").unwrap(),
            event_payload: serde_json::json!({"gate":"release"}),
            wakeup: Some(WorkflowWakeup {
                event_id,
                scope: WorkflowScope::Platform,
                instance_id: decision.instance_id,
                reason: WakeupReason::parse("approval.resolved").unwrap(),
                not_before_delay_ms: 0,
            }),
        };
        assert!(commit.validate().is_ok());
        let mut invalid = commit;
        invalid.next_state = WorkflowState::Completed;
        assert_eq!(
            invalid.validate(),
            Err(WorkflowContractError::InvalidApprovalDecision)
        );
    }

    #[test]
    fn compensation_outcome_requires_correlated_event_and_exact_identity() {
        let scope = WorkflowScope::Platform;
        let instance_id = WorkflowInstanceId::new();
        let event_id = Uuid::new_v4();
        let outcome = CompensationOutcomeCommit {
            scope: scope.clone(),
            instance_id,
            run_generation: RunGeneration::new(1).unwrap(),
            compensation_step_id: StepId::parse("refund").unwrap(),
            effect_id: EffectId(Uuid::new_v4()),
            lease_id: Uuid::new_v4(),
            lease_owner_id: WorkerId::parse("worker-a").unwrap(),
            fence_generation: FenceGeneration::new(2).unwrap(),
            outcome: StepAttemptState::Succeeded,
            certainty: OutcomeCertainty::Accepted,
            failure_class: None,
            event_id,
            event_type: WorkflowEventType::parse("workflow.compensation.completed").unwrap(),
            event_payload: serde_json::json!({"step":"refund"}),
            wakeup: None,
        };
        assert!(outcome.validate().is_ok());
        let mut invalid = outcome;
        invalid.wakeup = Some(WorkflowWakeup {
            event_id: Uuid::new_v4(),
            scope: scope.clone(),
            instance_id,
            reason: WakeupReason::parse("compensation.retry").unwrap(),
            not_before_delay_ms: 0,
        });
        assert_eq!(
            invalid.validate(),
            Err(WorkflowContractError::InvalidWakeupScope)
        );
    }

    #[test]
    fn compensation_start_requires_exact_matching_lease_and_scope() {
        let scope = WorkflowScope::Tenant(TenantId::new());
        let instance_id = WorkflowInstanceId::new();
        let lease = WorkflowLease {
            scope: scope.clone(),
            instance_id,
            owner_id: WorkerId::parse("comp-worker").unwrap(),
            lease_id: Uuid::new_v4(),
            fence_generation: FenceGeneration::new(9).unwrap(),
            expires_at_epoch_ms: 50_000,
        };
        let command = CompensationStartCommit {
            scope: scope.clone(),
            instance_id,
            run_generation: RunGeneration::new(1).unwrap(),
            compensation_step_id: StepId::parse("refund").unwrap(),
            effect_id: EffectId(Uuid::new_v4()),
            lease: lease.clone(),
            event_id: Uuid::new_v4(),
            event_type: WorkflowEventType::parse("workflow.compensation.started").unwrap(),
            event_payload: serde_json::json!({"ordinal": 0}),
        };
        assert!(command.validate().is_ok());
        let mismatched = CompensationStartCommit {
            lease: WorkflowLease {
                scope: WorkflowScope::Platform,
                ..lease
            },
            ..command.clone()
        };
        assert_eq!(
            mismatched.validate(),
            Err(WorkflowContractError::InvalidCompensationPlan)
        );
        let nil_event = CompensationStartCommit {
            event_id: Uuid::nil(),
            ..command
        };
        assert_eq!(
            nil_event.validate(),
            Err(WorkflowContractError::InvalidCompensationPlan)
        );
    }

    #[test]
    fn compensation_wakeup_is_only_valid_for_retryable_not_accepted_outcome() {
        let scope = WorkflowScope::Platform;
        let instance_id = WorkflowInstanceId::new();
        let event_id = Uuid::new_v4();
        let wakeup = WorkflowWakeup {
            event_id,
            scope: scope.clone(),
            instance_id,
            reason: WakeupReason::parse("compensation.retry").unwrap(),
            not_before_delay_ms: 1_000,
        };
        let retryable = CompensationOutcomeCommit {
            scope: scope.clone(),
            instance_id,
            run_generation: RunGeneration::new(1).unwrap(),
            compensation_step_id: StepId::parse("refund").unwrap(),
            effect_id: EffectId(Uuid::new_v4()),
            lease_id: Uuid::new_v4(),
            lease_owner_id: WorkerId::parse("worker-a").unwrap(),
            fence_generation: FenceGeneration::new(1).unwrap(),
            outcome: StepAttemptState::RetryableFailure,
            certainty: OutcomeCertainty::NotAccepted,
            failure_class: Some(FailureClass::parse("provider.unavailable").unwrap()),
            event_id,
            event_type: WorkflowEventType::parse("workflow.compensation.retryable_failure")
                .unwrap(),
            event_payload: serde_json::json!({}),
            wakeup: Some(wakeup.clone()),
        };
        assert!(retryable.validate().is_ok());
        let invalid = CompensationOutcomeCommit {
            outcome: StepAttemptState::Indeterminate,
            certainty: OutcomeCertainty::Indeterminate,
            ..retryable
        };
        assert_eq!(
            invalid.validate(),
            Err(WorkflowContractError::InvalidCompensationPlan)
        );
    }

    #[test]
    fn timer_claim_completion_requires_exact_valid_claim_and_wakeup() {
        let timer = WorkflowTimer {
            scope: WorkflowScope::Platform,
            instance_id: WorkflowInstanceId::new(),
            timer_id: Uuid::new_v4(),
            due_at_epoch_ms: 10_000,
            generation: RunGeneration::new(1).unwrap(),
            kind: TimerKind::parse("retry.delay").unwrap(),
        };
        let event_id = Uuid::new_v4();
        let completion = TimerClaimCompletion {
            claim: WorkflowTimerClaim {
                timer: timer.clone(),
                lease_id: Uuid::new_v4(),
                owner_id: WorkerId::parse("timer-worker").unwrap(),
                fence_generation: FenceGeneration::new(1).unwrap(),
                lease_expires_at_epoch_ms: 20_000,
            },
            event_id,
            event_type: WorkflowEventType::parse("workflow.timer.fired").unwrap(),
            event_payload: serde_json::json!({"timer_id": timer.timer_id}),
            wakeup: WorkflowWakeup {
                event_id,
                scope: WorkflowScope::Platform,
                instance_id: timer.instance_id,
                reason: WakeupReason::parse("timer.elapsed").unwrap(),
                not_before_delay_ms: 0,
            },
        };
        assert!(completion.validate().is_ok());
        let invalid = TimerClaimCompletion {
            event_id: Uuid::nil(),
            ..completion
        };
        assert_eq!(
            invalid.validate(),
            Err(WorkflowContractError::InvalidWakeupScope)
        );
    }

    #[test]
    fn compensation_plan_rejects_cross_scope_and_duplicate_effects() {
        let scope = WorkflowScope::Platform;
        let instance_id = WorkflowInstanceId::new();
        let generation = RunGeneration::new(1).unwrap();
        let plan = vec![
            CompensationIntent {
                scope: scope.clone(),
                instance_id,
                run_generation: generation,
                source_step_id: StepId::parse("charge").unwrap(),
                compensation_step_id: StepId::parse("refund.charge").unwrap(),
                reverse_ordinal: 0,
                effect_id: EffectId(Uuid::new_v4()),
                request_payload: serde_json::json!({"action":"refund","amount":10}),
                request_digest: EffectRequestDigest::for_payload(
                    &serde_json::json!({"action":"refund","amount":10}),
                )
                .unwrap(),
            },
            CompensationIntent {
                scope: scope.clone(),
                instance_id,
                run_generation: generation,
                source_step_id: StepId::parse("reserve").unwrap(),
                compensation_step_id: StepId::parse("release.reserve").unwrap(),
                reverse_ordinal: 1,
                effect_id: EffectId(Uuid::new_v4()),
                request_payload: serde_json::json!({"action":"release","reservation":"r-1"}),
                request_digest: EffectRequestDigest::for_payload(
                    &serde_json::json!({"action":"release","reservation":"r-1"}),
                )
                .unwrap(),
            },
        ];
        let commit = BeginCompensationCommit {
            scope: scope.clone(),
            instance_id,
            expected_instance_version: InstanceVersion::new(2).unwrap(),
            expected_state: WorkflowState::Running,
            run_generation: generation,
            lease_id: Uuid::new_v4(),
            lease_owner_id: WorkerId::parse("worker-a").unwrap(),
            fence_generation: FenceGeneration::new(3).unwrap(),
            event_id: Uuid::new_v4(),
            event_type: WorkflowEventType::parse("workflow.compensation.started").unwrap(),
            event_payload: serde_json::json!({}),
            wakeup: None,
            plan: plan.clone(),
        };
        assert!(commit.validate().is_ok());
        let mut sparse = commit.clone();
        sparse.plan[1].reverse_ordinal = 2;
        assert_eq!(
            sparse.validate(),
            Err(WorkflowContractError::InvalidCompensationPlan)
        );
        let mut duplicate = commit;
        duplicate.plan[1].effect_id = duplicate.plan[0].effect_id;
        assert_eq!(
            duplicate.validate(),
            Err(WorkflowContractError::InvalidCompensationPlan)
        );
    }

    #[test]
    fn state_machine_terminal_states_have_no_exit_edges() {
        let states = [
            WorkflowState::Created,
            WorkflowState::Validating,
            WorkflowState::Authorized,
            WorkflowState::Scheduled,
            WorkflowState::Running,
            WorkflowState::Waiting,
            WorkflowState::WaitingForApproval,
            WorkflowState::Compensating,
            WorkflowState::Suspended,
            WorkflowState::Resuming,
            WorkflowState::Completed,
            WorkflowState::Failed,
            WorkflowState::Cancelled,
            WorkflowState::Quarantined,
        ];
        for state in states {
            assert!(state.can_transition_to(state));
            if state.is_terminal() {
                for target in states {
                    if target != state {
                        assert!(
                            !state.can_transition_to(target),
                            "terminal state {state:?} transitioned to {target:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn lease_and_page_bounds_are_explicit() {
        assert!(validate_lease_ttl(MIN_LEASE_TTL_MS).is_ok());
        assert!(validate_lease_ttl(0).is_err());
        assert!(validate_lease_ttl(MAX_LEASE_TTL_MS + 1).is_err());
        assert!(validate_page_size(1).is_ok());
        assert!(validate_page_size(0).is_err());
        assert!(validate_page_size(MAX_EVENT_PAGE_SIZE + 1).is_err());
    }
}
