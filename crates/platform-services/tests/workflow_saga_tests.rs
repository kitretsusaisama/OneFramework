//! Conformance tests for Durable Saga Workflows with Automated Compensation.

use kernel::error::AppError;
use platform_services::workflows::{WorkflowDefinition, WorkflowStep};
use serde_json::json;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[tokio::test]
async fn test_saga_workflow_successful_execution() {
    let mut workflow = WorkflowDefinition::new("book_trip");

    // Step 1: Reserve Flight
    workflow.add_step(
        WorkflowStep::new("reserve_flight", |input| {
            Box::pin(async move {
                let mut out = input;
                out["flight_reserved"] = json!(true);
                Ok(out)
            })
        })
        .with_compensation(|| Box::pin(async { Ok(()) })),
    );

    // Step 2: Reserve Hotel
    workflow.add_step(
        WorkflowStep::new("reserve_hotel", |input| {
            Box::pin(async move {
                let mut out = input;
                out["hotel_reserved"] = json!(true);
                Ok(out)
            })
        })
        .with_compensation(|| Box::pin(async { Ok(()) })),
    );

    let input = json!({"user_id": "u-42"});
    let result = workflow
        .execute(input)
        .await
        .expect("Workflow execution should succeed");

    assert_eq!(result["flight_reserved"], json!(true));
    assert_eq!(result["hotel_reserved"], json!(true));
}

#[tokio::test]
async fn test_saga_workflow_compensation_on_step_failure() {
    let mut workflow = WorkflowDefinition::new("order_fulfillment");

    let inventory_cancelled = Arc::new(AtomicBool::new(false));
    let inv_cancel_clone = Arc::clone(&inventory_cancelled);

    // Step 1: Reserve Inventory (with compensation)
    workflow.add_step(
        WorkflowStep::new("reserve_inventory", |input| {
            Box::pin(async move {
                let mut out = input;
                out["inventory_reserved"] = json!(true);
                Ok(out)
            })
        })
        .with_compensation(move || {
            let flag = Arc::clone(&inv_cancel_clone);
            Box::pin(async move {
                flag.store(true, Ordering::SeqCst);
                Ok(())
            })
        }),
    );

    // Step 2: Charge Payment (Fails)
    workflow.add_step(WorkflowStep::new("charge_payment", |_input| {
        Box::pin(async move {
            Err(AppError::validation("Card declined: Insufficient funds"))
        })
    }));

    let input = json!({"order_id": "ord-888"});
    let result = workflow.execute(input).await;

    assert!(result.is_err(), "Workflow must fail when a step fails");
    assert!(
        result
            .unwrap_err()
            .message
            .contains("Card declined: Insufficient funds")
    );

    // Verify compensation ran for Step 1
    assert!(
        inventory_cancelled.load(Ordering::SeqCst),
        "Compensation for step 1 must have run upon step 2 failure"
    );
}
