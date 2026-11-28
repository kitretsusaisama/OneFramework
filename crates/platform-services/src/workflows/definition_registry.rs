//! Immutable in-memory definition registry used as a CONT-02 reference adapter.
//!
//! This adapter is process-local and is not an implementation of the durable CONT-03
//! registry. CONT-03 supplies durable PostgreSQL/MySQL storage; this implementation
//! exists for deterministic tests and contract conformance only.

use std::collections::HashMap;
use std::sync::RwLock;

use super::contracts::{
    DefinitionReference, DefinitionRegistration, WorkflowDefinitionManifest,
    WorkflowDefinitionRegistry, WorkflowPortError, WorkflowPortFuture, WorkflowScope,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct DefinitionKey {
    scope: WorkflowScope,
    workflow_id: super::contracts::WorkflowId,
    version: super::contracts::DefinitionVersion,
}

#[derive(Default)]
pub struct InMemoryWorkflowDefinitionRegistry {
    definitions: RwLock<HashMap<DefinitionKey, (DefinitionReference, WorkflowDefinitionManifest)>>,
}

impl InMemoryWorkflowDefinitionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.definitions
            .read()
            .map(|items| items.len())
            .unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl WorkflowDefinitionRegistry for InMemoryWorkflowDefinitionRegistry {
    fn register<'a>(
        &'a self,
        scope: WorkflowScope,
        manifest: WorkflowDefinitionManifest,
    ) -> WorkflowPortFuture<'a, DefinitionRegistration> {
        Box::pin(async move {
            manifest
                .validate()
                .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?;
            let reference = manifest
                .reference(scope.clone())
                .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?;
            let key = DefinitionKey {
                scope,
                workflow_id: manifest.workflow_id.clone(),
                version: manifest.version,
            };
            let mut definitions = self.definitions.write().map_err(|_| {
                WorkflowPortError::Adapter("definition registry lock poisoned".into())
            })?;

            match definitions.get(&key) {
                Some((existing_reference, _)) if existing_reference.digest == reference.digest => {
                    Ok(DefinitionRegistration {
                        reference,
                        inserted: false,
                    })
                }
                Some(_) => Err(WorkflowPortError::DefinitionVersionConflict),
                None => {
                    definitions.insert(key, (reference.clone(), manifest));
                    Ok(DefinitionRegistration {
                        reference,
                        inserted: true,
                    })
                }
            }
        })
    }

    fn get<'a>(
        &'a self,
        reference: &'a DefinitionReference,
    ) -> WorkflowPortFuture<'a, Option<WorkflowDefinitionManifest>> {
        Box::pin(async move {
            reference
                .validate()
                .map_err(|error| WorkflowPortError::Adapter(error.to_string()))?;
            let key = DefinitionKey {
                scope: reference.scope.clone(),
                workflow_id: reference.workflow_id.clone(),
                version: reference.version,
            };
            let definitions = self.definitions.read().map_err(|_| {
                WorkflowPortError::Adapter("definition registry lock poisoned".into())
            })?;
            match definitions.get(&key) {
                Some((stored_reference, manifest)) if stored_reference == reference => {
                    Ok(Some(manifest.clone()))
                }
                Some(_) => Err(WorkflowPortError::DefinitionVersionConflict),
                None => Ok(None),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflows::contracts::{
        DefinitionCompatibility, DefinitionVersion, HandlerKey, RetryPolicy, StepId, WorkflowId,
        WorkflowStepManifest,
    };

    fn manifest() -> WorkflowDefinitionManifest {
        WorkflowDefinitionManifest {
            workflow_id: WorkflowId::parse("invoice.issue").unwrap(),
            version: DefinitionVersion::new(1).unwrap(),
            schema_version: 1,
            canonicalization_version: 1,
            compatibility: DefinitionCompatibility::Isolated,
            max_runtime_ms: 60_000,
            max_parallel_steps: 4,
            input_schema: Some(
                serde_json::json!({"type":"object", "properties":{"a":{"type":"string"}}}),
            ),
            output_schema: None,
            steps: vec![
                WorkflowStepManifest {
                    step_id: StepId::parse("validate").unwrap(),
                    ordinal: 0,
                    handler_key: HandlerKey::parse("invoice.validate.v1").unwrap(),
                    compensation_handler_key: None,
                    dependencies: vec![],
                    timeout_ms: 10_000,
                    retry_policy: RetryPolicy::default(),
                },
                WorkflowStepManifest {
                    step_id: StepId::parse("issue").unwrap(),
                    ordinal: 1,
                    handler_key: HandlerKey::parse("invoice.issue.v1").unwrap(),
                    compensation_handler_key: Some(HandlerKey::parse("invoice.void.v1").unwrap()),
                    dependencies: vec![StepId::parse("validate").unwrap()],
                    timeout_ms: 20_000,
                    retry_policy: RetryPolicy {
                        max_attempts: 3,
                        initial_delay_ms: 100,
                        max_delay_ms: 5_000,
                        jitter_percent: 20,
                    },
                },
            ],
        }
    }

    #[tokio::test]
    async fn same_immutable_version_is_idempotent_but_changed_content_is_rejected() {
        let registry = InMemoryWorkflowDefinitionRegistry::new();
        let scope = WorkflowScope::Platform;
        let first = registry.register(scope.clone(), manifest()).await.unwrap();
        assert!(first.inserted);
        let repeated = registry.register(scope.clone(), manifest()).await.unwrap();
        assert!(!repeated.inserted);
        assert_eq!(first.reference, repeated.reference);

        let mut changed = manifest();
        changed.steps[1].handler_key = HandlerKey::parse("invoice.issue.v2").unwrap();
        let error = registry.register(scope, changed).await.unwrap_err();
        assert_eq!(error, WorkflowPortError::DefinitionVersionConflict);
    }

    #[tokio::test]
    async fn same_definition_version_isolated_by_scope() {
        let registry = InMemoryWorkflowDefinitionRegistry::new();
        let platform = registry
            .register(WorkflowScope::Platform, manifest())
            .await
            .unwrap();
        let tenant = registry
            .register(
                WorkflowScope::Tenant(crate::workflows::contracts::TenantId::new()),
                manifest(),
            )
            .await
            .unwrap();
        assert_ne!(platform.reference.scope, tenant.reference.scope);
        assert_eq!(registry.len(), 2);
    }

    #[tokio::test]
    async fn definition_lookup_requires_exact_digest() {
        let registry = InMemoryWorkflowDefinitionRegistry::new();
        let registration = registry
            .register(WorkflowScope::Platform, manifest())
            .await
            .unwrap();
        assert!(registry
            .get(&registration.reference)
            .await
            .unwrap()
            .is_some());
        let mut tampered = registration.reference.clone();
        tampered.digest =
            crate::workflows::contracts::DefinitionDigest::parse("0".repeat(64)).unwrap();
        assert_eq!(
            registry.get(&tampered).await.unwrap_err(),
            WorkflowPortError::DefinitionVersionConflict
        );
    }
}
