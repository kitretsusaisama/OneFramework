use control::infrastructure::{
    DurableProvisioningEngine, ProvisioningPlan, ProvisioningStepKind, ProvisioningStepStatus,
};
use kernel::infra::InfrastructureError;

#[test]
fn test_provisioning_lifecycle_success_and_backward_compensation() {
    let steps = vec![
        ProvisioningStepKind::ReserveCapacity,
        ProvisioningStepKind::ConfigureNetwork,
        ProvisioningStepKind::AllocateStorage,
        ProvisioningStepKind::LaunchCompute,
    ];

    // 1. Successful execution of all steps
    let mut successful_plan = ProvisioningPlan::new("plan-full-success", steps.clone());
    let res_ok = DurableProvisioningEngine::execute_plan(&mut successful_plan, None);
    assert!(res_ok.is_ok());

    for step in &successful_plan.steps {
        assert_eq!(step.status, ProvisioningStepStatus::Completed);
    }

    // 2. Partial failure during AllocateStorage (step index 2)
    let mut failing_plan = ProvisioningPlan::new("plan-partial-failure", steps);
    let res_err = DurableProvisioningEngine::execute_plan(&mut failing_plan, Some(2));

    match res_err {
        Err(InfrastructureError::ProvisioningFailed { reason }) => {
            assert!(reason.contains("Provisioning failed at step 3"));
            assert!(reason.contains("compensated prior steps"));
        }
        other => panic!("Expected ProvisioningFailed, got {:?}", other),
    }

    // Step 1 and Step 2 must be COMPENSATED
    assert_eq!(
        failing_plan.steps[0].status,
        ProvisioningStepStatus::Compensated
    );
    assert_eq!(
        failing_plan.steps[1].status,
        ProvisioningStepStatus::Compensated
    );

    // Step 3 must be FAILED
    assert!(matches!(
        failing_plan.steps[2].status,
        ProvisioningStepStatus::Failed { .. }
    ));

    // Step 4 must remain PENDING (never executed)
    assert_eq!(
        failing_plan.steps[3].status,
        ProvisioningStepStatus::Pending
    );
}
