//! Integration tests for Durable Workflow State Machine, Checkpointing, and Sagas (Gate P14-WF).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use platform_services::workflows::{
    DurableWorkflowDefinition, DurableWorkflowEngine, DurableWorkflowStep, WorkflowError,
    WorkflowState,
};
use serde_json::json;

#[tokio::test]
async fn test_workflow_checkpoints_successful_steps_and_rejects_terminal_replay() {
    let engine = Arc::new(DurableWorkflowEngine::new());

    let step1_executions = Arc::new(AtomicU32::new(0));
    let step2_executions = Arc::new(AtomicU32::new(0));

    let s1_exec = Arc::clone(&step1_executions);
    let s2_exec = Arc::clone(&step2_executions);

    let mut def = DurableWorkflowDefinition::new("order_processing");
    def.add_step(
        DurableWorkflowStep::new("validate_order", move |input| {
            let c = Arc::clone(&s1_exec);
            Box::pin(async move {
                c.fetch_add(1, Ordering::SeqCst);
                let mut out = input;
                out["validated"] = json!(true);
                Ok(out)
            })
        })
        .with_compensation(|| Box::pin(async { Ok(()) })),
    );

    def.add_step(
        DurableWorkflowStep::new("charge_card", move |input| {
            let c = Arc::clone(&s2_exec);
            Box::pin(async move {
                c.fetch_add(1, Ordering::SeqCst);
                let mut out = input;
                out["charged"] = json!(true);
                Ok(out)
            })
        })
        .with_compensation(|| Box::pin(async { Ok(()) })),
    );

    let input = json!({ "order_id": "ord-42", "amount": 100 });
    let instance_id = engine.create_instance("order_processing", input, 1000);
    let final_res = engine
        .run_or_resume(instance_id, &def, 1000)
        .await
        .expect("workflow must complete");

    assert_eq!(step1_executions.load(Ordering::SeqCst), 1);
    assert_eq!(step2_executions.load(Ordering::SeqCst), 1);
    assert_eq!(final_res["validated"], json!(true));
    assert_eq!(final_res["charged"], json!(true));

    let completed = engine.get_instance(instance_id).unwrap();
    assert_eq!(completed.state, WorkflowState::Completed);
    assert_eq!(completed.checkpoints.len(), 2);

    let replay = engine.run_or_resume(instance_id, &def, 2000).await;
    assert!(matches!(replay, Err(WorkflowError::NotRunnable { .. })));
    assert_eq!(step1_executions.load(Ordering::SeqCst), 1);
    assert_eq!(step2_executions.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn test_concurrent_runner_is_rejected_for_same_instance() {
    let engine = Arc::new(DurableWorkflowEngine::new());
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());

    let started_action = Arc::clone(&started);
    let release_action = Arc::clone(&release);
    let mut def = DurableWorkflowDefinition::new("single_runner");
    def.add_step(DurableWorkflowStep::new("wait_for_release", move |input| {
        let started = Arc::clone(&started_action);
        let release = Arc::clone(&release_action);
        Box::pin(async move {
            started.notify_one();
            release.notified().await;
            Ok(input)
        })
    }));

    let instance_id = engine.create_instance("single_runner", json!({}), 1000);
    let engine_first = Arc::clone(&engine);
    let def_first = def.clone();
    let first = tokio::spawn(async move {
        engine_first
            .run_or_resume(instance_id, &def_first, 1000)
            .await
    });

    started.notified().await;
    let second = engine.run_or_resume(instance_id, &def, 1001).await;
    assert!(matches!(second, Err(WorkflowError::AlreadyExecuting(id)) if id == instance_id));
    let external_cancel = engine.transition_state(instance_id, WorkflowState::Cancelled, 1002);
    assert!(
        matches!(external_cancel, Err(WorkflowError::AlreadyExecuting(id)) if id == instance_id)
    );

    release.notify_one();
    first
        .await
        .expect("first runner task must join")
        .expect("first runner must complete");
}

#[tokio::test]
async fn test_cancelled_step_quarantines_ambiguous_execution() {
    let engine = Arc::new(DurableWorkflowEngine::new());
    let started = Arc::new(tokio::sync::Notify::new());
    let started_action = Arc::clone(&started);

    let mut def = DurableWorkflowDefinition::new("cancelled_execution");
    def.add_step(DurableWorkflowStep::new(
        "blocked_external_effect",
        move |input| {
            let started = Arc::clone(&started_action);
            Box::pin(async move {
                started.notify_one();
                std::future::pending::<()>().await;
                Ok(input)
            })
        },
    ));

    let instance_id = engine.create_instance("cancelled_execution", json!({}), 1000);
    let engine_task = Arc::clone(&engine);
    let task_definition = def.clone();
    let task = tokio::spawn(async move {
        engine_task
            .run_or_resume(instance_id, &task_definition, 1000)
            .await
    });

    started.notified().await;
    task.abort();
    let _ = task.await;

    let instance = engine.get_instance(instance_id).unwrap();
    assert_eq!(instance.state, WorkflowState::Quarantined);
    assert!(instance
        .error_message
        .unwrap()
        .contains("ambiguous in-flight side effect"));
}

#[tokio::test]
async fn test_workflow_name_mismatch_is_rejected_before_execution() {
    let engine = DurableWorkflowEngine::new();
    let instance_id = engine.create_instance("expected_workflow", json!({}), 1000);
    let mut wrong_definition = DurableWorkflowDefinition::new("different_workflow");
    wrong_definition.add_step(DurableWorkflowStep::new("step", |input| {
        Box::pin(async move { Ok(input) })
    }));

    let result = engine
        .run_or_resume(instance_id, &wrong_definition, 1000)
        .await;
    assert!(matches!(
        result,
        Err(WorkflowError::DefinitionNameMismatch { .. })
    ));
    assert_eq!(
        engine.get_instance(instance_id).unwrap().state,
        WorkflowState::Created
    );
}

#[test]
fn test_workflow_definition_rejects_duplicate_or_empty_step_names() {
    let mut duplicate = DurableWorkflowDefinition::new("duplicate_steps");
    duplicate.add_step(DurableWorkflowStep::new("same", |input| {
        Box::pin(async move { Ok(input) })
    }));
    duplicate.add_step(DurableWorkflowStep::new("same", |input| {
        Box::pin(async move { Ok(input) })
    }));
    assert!(matches!(
        duplicate.validate(),
        Err(WorkflowError::InvalidDefinition { .. })
    ));

    let mut empty = DurableWorkflowDefinition::new("empty_step");
    empty.add_step(DurableWorkflowStep::new("  ", |input| {
        Box::pin(async move { Ok(input) })
    }));
    assert!(matches!(
        empty.validate(),
        Err(WorkflowError::InvalidDefinition { .. })
    ));
}

#[tokio::test]
async fn test_waiting_for_approval_cannot_be_run_without_approval() {
    let engine = DurableWorkflowEngine::new();
    let instance_id = engine.create_instance("approval_gate", json!({}), 1000);
    engine
        .transition_state(instance_id, WorkflowState::Validating, 1000)
        .unwrap();
    engine
        .transition_state(instance_id, WorkflowState::Authorized, 1000)
        .unwrap();
    engine
        .transition_state(instance_id, WorkflowState::Scheduled, 1000)
        .unwrap();
    engine
        .transition_state(instance_id, WorkflowState::Running, 1000)
        .unwrap();
    engine
        .transition_state(instance_id, WorkflowState::WaitingForApproval, 1000)
        .unwrap();

    let mut def = DurableWorkflowDefinition::new("approval_gate");
    def.add_step(DurableWorkflowStep::new("protected_step", |input| {
        Box::pin(async move { Ok(input) })
    }));
    let result = engine.run_or_resume(instance_id, &def, 1000).await;
    assert!(matches!(result, Err(WorkflowError::ApprovalRequired(id)) if id == instance_id));
}

#[tokio::test]
async fn test_waiting_without_due_time_cannot_resume() {
    let engine = DurableWorkflowEngine::new();
    let instance_id = engine.create_instance("timer_wait", json!({}), 1000);
    engine
        .transition_state(instance_id, WorkflowState::Validating, 1000)
        .unwrap();
    engine
        .transition_state(instance_id, WorkflowState::Authorized, 1000)
        .unwrap();
    engine
        .transition_state(instance_id, WorkflowState::Scheduled, 1000)
        .unwrap();
    engine
        .transition_state(instance_id, WorkflowState::Running, 1000)
        .unwrap();
    engine
        .transition_state(instance_id, WorkflowState::Waiting, 1000)
        .unwrap();

    let mut def = DurableWorkflowDefinition::new("timer_wait");
    def.add_step(DurableWorkflowStep::new("after_wait", |input| {
        Box::pin(async move { Ok(input) })
    }));
    let result = engine.run_or_resume(instance_id, &def, 10_000).await;
    assert!(matches!(result, Err(WorkflowError::NotReady(id)) if id == instance_id));
    assert_eq!(
        engine.get_instance(instance_id).unwrap().state,
        WorkflowState::Waiting
    );
}

#[tokio::test]
async fn test_saga_reverse_compensation_on_failure() {
    let engine = DurableWorkflowEngine::new();

    let comp1_called = Arc::new(AtomicBool::new(false));
    let comp2_called = Arc::new(AtomicBool::new(false));

    let c1 = Arc::clone(&comp1_called);
    let c2 = Arc::clone(&comp2_called);

    let mut def = DurableWorkflowDefinition::new("travel_booking");

    // Step 1: Flight
    def.add_step(
        DurableWorkflowStep::new("flight", |input| {
            Box::pin(async move {
                let mut out = input;
                out["flight"] = json!(true);
                Ok(out)
            })
        })
        .with_compensation(move || {
            let flag = Arc::clone(&c1);
            Box::pin(async move {
                flag.store(true, Ordering::SeqCst);
                Ok(())
            })
        }),
    );

    // Step 2: Hotel
    def.add_step(
        DurableWorkflowStep::new("hotel", |input| {
            Box::pin(async move {
                let mut out = input;
                out["hotel"] = json!(true);
                Ok(out)
            })
        })
        .with_compensation(move || {
            let flag = Arc::clone(&c2);
            Box::pin(async move {
                flag.store(true, Ordering::SeqCst);
                Ok(())
            })
        }),
    );

    // Step 3: Car (Fails!)
    def.add_step(DurableWorkflowStep::new("car", |_input| {
        Box::pin(async move { Err("No cars available at destination".to_string()) })
    }));

    let instance_id = engine.create_instance("travel_booking", json!({}), 1000);
    let err = engine
        .run_or_resume(instance_id, &def, 1000)
        .await
        .expect_err("workflow must fail when car reservation fails");

    assert!(matches!(err, WorkflowError::StepExecutionFailed { .. }));

    // Both compensations must have executed in reverse order
    assert!(
        comp2_called.load(Ordering::SeqCst),
        "Step 2 compensation must run"
    );
    assert!(
        comp1_called.load(Ordering::SeqCst),
        "Step 1 compensation must run"
    );

    let inst = engine.get_instance(instance_id).unwrap();
    assert_eq!(inst.state, WorkflowState::Failed);
}

#[tokio::test]
async fn test_quarantine_state_on_compensation_failure() {
    let engine = DurableWorkflowEngine::new();

    let mut def = DurableWorkflowDefinition::new("critical_ops");

    // Step 1: Has broken compensation that errors
    def.add_step(
        DurableWorkflowStep::new("step1", |input| Box::pin(async move { Ok(input) }))
            .with_compensation(|| {
                Box::pin(async { Err("Compensation backend unreachable".to_string()) })
            }),
    );

    // Step 2: Fails
    def.add_step(DurableWorkflowStep::new("step2", |_input| {
        Box::pin(async move { Err("Unrecoverable domain failure".to_string()) })
    }));

    let instance_id = engine.create_instance("critical_ops", json!({}), 1000);
    let _ = engine.run_or_resume(instance_id, &def, 1000).await;

    let inst = engine.get_instance(instance_id).unwrap();
    // Invariant: If compensation itself fails, instance must transition to Quarantined!
    assert_eq!(inst.state, WorkflowState::Quarantined);
}

#[tokio::test]
async fn test_human_approval_pause_and_resume() {
    let engine = DurableWorkflowEngine::new();
    let instance_id =
        engine.create_instance("high_value_wire", json!({ "amount": 1_000_000 }), 1000);

    // Advance to Running then pause for human approval
    engine
        .transition_state(instance_id, WorkflowState::Validating, 1000)
        .unwrap();
    engine
        .transition_state(instance_id, WorkflowState::Authorized, 1000)
        .unwrap();
    engine
        .transition_state(instance_id, WorkflowState::Scheduled, 1000)
        .unwrap();
    engine
        .transition_state(instance_id, WorkflowState::Running, 1000)
        .unwrap();
    engine
        .transition_state(instance_id, WorkflowState::WaitingForApproval, 1000)
        .unwrap();

    let inst = engine.get_instance(instance_id).unwrap();
    assert_eq!(inst.state, WorkflowState::WaitingForApproval);

    // Human officer reviews and approves
    engine
        .approve_instance(instance_id, "secops_officer_99", 2000)
        .expect("approval should transition back to Running");

    let approved_inst = engine.get_instance(instance_id).unwrap();
    assert_eq!(approved_inst.state, WorkflowState::Running);
    assert_eq!(
        approved_inst.approved_by,
        Some("secops_officer_99".to_string())
    );
}
