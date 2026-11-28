use platform_services::metering::{InfrastructureCostEngine, InfrastructureCostRecord};

#[test]
fn test_infrastructure_cost_attribution_and_budget_caps() {
    let engine = InfrastructureCostEngine::new();
    let tenant_id = "tenant-fintech-01";

    // Set hard budget cap of $500.00 (500,000,000 micros)
    engine.set_tenant_budget_cap(tenant_id, 500_000_000);

    // 1. Record compute usage on AWS
    let spend1 = engine
        .record_usage(InfrastructureCostRecord {
            tenant_id: tenant_id.to_string(),
            provider_id: "aws".to_string(),
            resource_id: "ecs-task-01".to_string(),
            cpu_core_hours: 100.0,
            memory_gb_hours: 400.0,
            cost_micros: 150_000_000, // $150
        })
        .expect("Usage within budget should succeed");
    assert_eq!(spend1, 150_000_000);

    // 2. Record compute usage on BareMetal
    let spend2 = engine
        .record_usage(InfrastructureCostRecord {
            tenant_id: tenant_id.to_string(),
            provider_id: "bare-metal".to_string(),
            resource_id: "metal-proc-01".to_string(),
            cpu_core_hours: 200.0,
            memory_gb_hours: 800.0,
            cost_micros: 200_000_000, // $200
        })
        .expect("Usage within budget should succeed");
    assert_eq!(spend2, 350_000_000);

    // Assert provider attribution
    assert_eq!(engine.calculate_provider_spend_micros("aws"), 150_000_000);
    assert_eq!(
        engine.calculate_provider_spend_micros("bare-metal"),
        200_000_000
    );
    assert_eq!(engine.calculate_tenant_spend_micros(tenant_id), 350_000_000);

    // 3. Excessive usage that breaches the $500 cap
    let breach_res = engine.record_usage(InfrastructureCostRecord {
        tenant_id: tenant_id.to_string(),
        provider_id: "aws".to_string(),
        resource_id: "ecs-task-surge".to_string(),
        cpu_core_hours: 500.0,
        memory_gb_hours: 2000.0,
        cost_micros: 250_000_000, // $250 -> Total $600 > $500 cap
    });

    match breach_res {
        Err(err_msg) => {
            assert!(err_msg.contains("breached infrastructure budget hard cap"));
            assert!(err_msg.contains("600000000 micros > cap 500000000 micros"));
        }
        other => panic!("Expected budget breach error, got {:?}", other),
    }
}
