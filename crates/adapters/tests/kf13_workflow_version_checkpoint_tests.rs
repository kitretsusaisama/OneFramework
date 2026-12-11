//! KF13.05 durable workflow-definition pinning and checkpoint restart tests.
//!
//! Configure EGHIL_TEST_POSTGRES_PLATFORM_URL and/or EGHIL_TEST_MYSQL_PLATFORM_URL
//! against databases with the complete KF06/KF13 migration set applied. Each test
//! deliberately creates a new adapter after completion to prove that the pinned
//! version and checkpoint are persisted rather than retained in process memory.

use platform_services::workflows::{
    AttemptId, CreateWorkflowInstance, DefinitionCompatibility, DefinitionVersion,
    DurableWorkflowExecutionLeaseStore, EffectId, EffectKind, EffectRequestDigest, HandlerKey,
    OutcomeCertainty, RetryPolicy, RunGeneration, StepAttemptIntent, StepAttemptState,
    StepAttemptStore, StepCompletionCommit, StepId, WorkerId, WorkflowCheckpointStore,
    WorkflowDefinitionManifest, WorkflowDefinitionRegistry, WorkflowEventType,
    WorkflowExecutionLeaseStore, WorkflowId, WorkflowInstanceId, WorkflowRepository, WorkflowScope,
    WorkflowState, WorkflowStepManifest, WorkflowTransitionCommit,
};
use serde_json::json;
use uuid::Uuid;

fn manifest(
    workflow_id: WorkflowId,
    version: u64,
    max_runtime_ms: u64,
) -> WorkflowDefinitionManifest {
    WorkflowDefinitionManifest {
        workflow_id,
        version: DefinitionVersion::new(version).unwrap(),
        schema_version: 1,
        canonicalization_version: 1,
        compatibility: DefinitionCompatibility::Isolated,
        max_runtime_ms,
        max_parallel_steps: 1,
        input_schema: None,
        output_schema: None,
        steps: vec![WorkflowStepManifest {
            step_id: StepId::parse("step.one").unwrap(),
            ordinal: 0,
            handler_key: HandlerKey::parse("test.handler.v1").unwrap(),
            compensation_handler_key: None,
            dependencies: vec![],
            timeout_ms: 5_000,
            retry_policy: RetryPolicy::default(),
        }],
    }
}

async fn verify_pinning_and_checkpoint<S>(first: &S, reopened: &S)
where
    S: WorkflowDefinitionRegistry
        + WorkflowRepository
        + DurableWorkflowExecutionLeaseStore
        + WorkflowExecutionLeaseStore
        + StepAttemptStore
        + WorkflowCheckpointStore
        + Send
        + Sync,
{
    let scope = WorkflowScope::Platform;
    let workflow_id =
        WorkflowId::parse(format!("kf13.version.{}", Uuid::now_v7().simple())).unwrap();
    let v1 = manifest(workflow_id.clone(), 1, 120_000);
    let v1_registration = first.register(scope.clone(), v1.clone()).await.unwrap();
    assert!(v1_registration.inserted);
    assert_eq!(
        WorkflowDefinitionRegistry::get(first, &v1_registration.reference)
            .await
            .unwrap(),
        Some(v1.clone())
    );

    // Immutable revision: same key/version with changed content is a conflict.
    let altered_v1 = manifest(workflow_id.clone(), 1, 180_000);
    assert!(matches!(
        first.register(scope.clone(), altered_v1).await,
        Err(platform_services::workflows::WorkflowPortError::DefinitionVersionConflict)
    ));

    let v2 = manifest(workflow_id.clone(), 2, 180_000);
    let v2_registration = first.register(scope.clone(), v2.clone()).await.unwrap();
    assert!(v2_registration.inserted);
    assert_ne!(
        v1_registration.reference.digest,
        v2_registration.reference.digest
    );

    let instance_id = WorkflowInstanceId::new();
    let step_id = StepId::parse("step.one").unwrap();
    let created = first
        .create(CreateWorkflowInstance {
            scope: scope.clone(),
            id: instance_id,
            definition: v1_registration.reference.clone(),
            input: json!({"case":"version-pin"}),
            created_event_id: Uuid::now_v7(),
            created_event_type: WorkflowEventType::parse("workflow.created").unwrap(),
            created_event_payload: json!({"source":"kf13.05-test"}),
            actor: None,
            correlation_id: None,
            wakeup: None,
            scheduled_timer: None,
        })
        .await
        .unwrap();
    assert_eq!(created.definition, v1_registration.reference);
    assert_eq!(created.state, WorkflowState::Created);

    // Walk the complete legal lifecycle; Created -> Running is deliberately
    // not a legal shortcut in the KF06 state machine.
    macro_rules! advance {
        ($prior:expr, $expected:expr, $next:expr, $event:literal, $current_step:expr) => {{
            first.commit_transition(WorkflowTransitionCommit {
                scope: scope.clone(),
                instance_id,
                event_id: Uuid::now_v7(),
                expected_version: $prior.version,
                expected_state: $expected,
                new_state: $next,
                new_current_step: $current_step,
                new_output: None,
                event_type: WorkflowEventType::parse($event).unwrap(),
                event_payload: json!({"state": stringify!($next)}),
                actor: None,
                correlation_id: None,
                causation_id: None,
                wakeup: None,
                approval_gate: None,
                scheduled_timer: None,
            }).await.unwrap()
        }};
    }
    let validating = advance!(
        created,
        WorkflowState::Created,
        WorkflowState::Validating,
        "workflow.validating",
        None
    );
    let authorized = advance!(
        validating,
        WorkflowState::Validating,
        WorkflowState::Authorized,
        "workflow.authorized",
        None
    );
    let scheduled = advance!(
        authorized,
        WorkflowState::Authorized,
        WorkflowState::Scheduled,
        "workflow.scheduled",
        None
    );
    let running = advance!(
        scheduled,
        WorkflowState::Scheduled,
        WorkflowState::Running,
        "workflow.started",
        Some(step_id.clone())
    );
    assert_eq!(running.state, WorkflowState::Running);

    let worker = WorkerId::parse("kf13-checkpoint-worker").unwrap();
    let lease = first
        .acquire(&scope, instance_id, worker, 60_000)
        .await
        .unwrap();
    let step_input = json!({"account":"acct-01","amount":12});
    let run_generation = RunGeneration::new(1).unwrap();
    let effect_id = EffectId::derive(
        &scope,
        instance_id,
        run_generation,
        &step_id,
        EffectKind::Forward,
        "primary",
    )
    .unwrap();
    let attempt = StepAttemptIntent {
        scope: scope.clone(),
        instance_id,
        run_generation,
        step_id: step_id.clone(),
        attempt_id: AttemptId::new(),
        attempt_number: 1,
        effect_id,
        request_digest: EffectRequestDigest::for_payload(&step_input).unwrap(),
        input: step_input,
    };
    let intent_record = first.begin(attempt.clone()).await.unwrap();
    assert_eq!(intent_record.state, StepAttemptState::Intent);
    assert!(first
        .mark_running(&scope, instance_id, attempt.attempt_id, lease.clone())
        .await
        .unwrap());

    let output = json!({"accepted":true,"receipt":"receipt-001"});
    let completed = first
        .commit_step_completion(StepCompletionCommit {
            scope: scope.clone(),
            instance_id,
            event_id: Uuid::now_v7(),
            expected_instance_version: running.version,
            run_generation,
            lease_id: lease.lease_id,
            lease_owner_id: lease.owner_id.clone(),
            fence_generation: lease.fence_generation,
            attempt_id: attempt.attempt_id,
            expected_state: WorkflowState::Running,
            step_id: step_id.clone(),
            effect_id,
            outcome: StepAttemptState::Succeeded,
            certainty: OutcomeCertainty::Accepted,
            failure_class: None,
            output: Some(output.clone()),
            next_state: WorkflowState::Completed,
            next_step: None,
            event_type: WorkflowEventType::parse("workflow.step.completed").unwrap(),
            event_payload: json!({"step":"step.one","result":"accepted"}),
            wakeup: None,
            approval_gate: None,
            scheduled_timer: None,
        })
        .await
        .unwrap();
    assert_eq!(completed.state, WorkflowState::Completed);
    assert_eq!(completed.definition, v1_registration.reference);
    first.release(lease).await.unwrap();

    // Reconstructing the adapter simulates a process restart. Both the
    // immutable V1 pin and the step checkpoint must survive that boundary.
    let persisted = WorkflowRepository::get(reopened, &scope, instance_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(persisted.definition, v1_registration.reference);
    assert_ne!(persisted.definition, v2_registration.reference);
    assert_eq!(
        WorkflowDefinitionRegistry::get(reopened, &v1_registration.reference)
            .await
            .unwrap(),
        Some(v1)
    );

    assert_eq!(
        WorkflowDefinitionRegistry::get(reopened, &v2_registration.reference)
            .await
            .unwrap(),
        Some(v2)
    );

    let checkpoints = reopened
        .list_for_instance(&scope, instance_id, None, 16)
        .await
        .unwrap();
    assert_eq!(checkpoints.len(), 1);
    assert_eq!(checkpoints[0].step_id, step_id);
    assert_eq!(checkpoints[0].attempt_id, attempt.attempt_id);
    assert_eq!(checkpoints[0].effect_id, effect_id);
    assert_eq!(checkpoints[0].output, output);
    assert_eq!(
        checkpoints[0].output_sha256,
        EffectRequestDigest::for_payload(&checkpoints[0].output)
            .unwrap()
            .as_str()
    );
}

#[cfg(feature = "postgres")]
mod postgres {
    use super::*;
    use adapters::database::postgres::{PgPoolOptions, PgWorkflowStorage};

    #[tokio::test]
    async fn postgres_pins_workflow_definition_and_restores_checkpoint_after_adapter_reopen() {
        let Ok(url) = std::env::var("EGHIL_TEST_POSTGRES_PLATFORM_URL") else {
            return;
        };
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect(&url)
            .await
            .unwrap();
        sqlx::query(
            "SELECT instance_id, definition_version FROM platform_workflow_instances LIMIT 0",
        )
        .execute(&pool)
        .await
        .expect("apply KF06 workflow and KF13 recovery migrations first");
        let first = PgWorkflowStorage::new(
            pool.clone(),
            adapters::database::WorkflowAccessScope::Platform,
        )
        .unwrap();
        let reopened = PgWorkflowStorage::new(
            pool.clone(),
            adapters::database::WorkflowAccessScope::Platform,
        )
        .unwrap();
        verify_pinning_and_checkpoint(&first, &reopened).await;
        pool.close().await;
    }
}

#[cfg(feature = "mysql")]
mod mysql {
    use super::*;
    use adapters::database::mysql::{MySqlPoolOptions, MySqlWorkflowStorage};

    #[tokio::test]
    async fn mysql_pins_workflow_definition_and_restores_checkpoint_after_adapter_reopen() {
        let Ok(url) = std::env::var("EGHIL_TEST_MYSQL_PLATFORM_URL") else {
            return;
        };
        let pool = MySqlPoolOptions::new()
            .max_connections(8)
            .connect(&url)
            .await
            .unwrap();
        sqlx::query(
            "SELECT instance_id, definition_version FROM platform_workflow_instances LIMIT 0",
        )
        .execute(&pool)
        .await
        .expect("apply KF06 workflow and KF13 recovery migrations first");
        let first = MySqlWorkflowStorage::new(
            pool.clone(),
            adapters::database::WorkflowAccessScope::Platform,
        )
        .unwrap();
        let reopened = MySqlWorkflowStorage::new(
            pool.clone(),
            adapters::database::WorkflowAccessScope::Platform,
        )
        .unwrap();
        verify_pinning_and_checkpoint(&first, &reopened).await;
        pool.close().await;
    }
}
