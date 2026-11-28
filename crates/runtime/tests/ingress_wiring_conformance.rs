use application::plan::RouteTable;
use kernel::identity::GenerationId;
use runtime::generation::{ActivationSet, ActiveGeneration, Generation, GenerationLease};
use runtime::routing::RadixRouter;
use std::sync::Arc;

/// Compiles an Application Plan's RouteTable into a lock-free RadixRouter for the runtime.
fn compile_route_table(table: &RouteTable) -> RadixRouter {
    let mut router = RadixRouter::new();
    for route in &table.routes {
        router.insert(
            &route.method,
            &route.path,
            format!("{}.{}", route.module, route.method.to_lowercase()),
        );
    }
    router
}

#[test]
fn test_end_to_end_ingress_wiring_and_lease_drain() {
    // 1. Author an application route table
    let mut table_v0 = RouteTable::new();
    table_v0.add("GET", "/api/v1/health", "mod.health");
    table_v0.add(
        "GET",
        "/api/v1/tenants/:tenant_id/invoices/:invoice_id",
        "mod.invoices",
    );
    table_v0.add(
        "POST",
        "/api/v1/tenants/:tenant_id/invoices",
        "mod.invoices",
    );

    // 2. Compile to RadixRouter
    let router_v0 = Arc::new(compile_route_table(&table_v0));

    // 3. Assemble ActivationSet and Generation
    let gen_id_0 = GenerationId::new();
    let mut act_set_0 = ActivationSet::new(gen_id_0, 100);
    for r in &table_v0.routes {
        act_set_0.add_route(format!("{} {}", r.method, r.path));
    }
    let gen_v0 = Generation::new(100, "generation-v0").with_activation_set(act_set_0);
    let active_gen_0 = Arc::new(ActiveGeneration::new(gen_v0));

    // 4. Request Ingress on Generation 0
    assert_eq!(active_gen_0.in_flight_count(), 0);
    {
        // Thread 1 acquires lease on partition 3
        let lease = GenerationLease::with_partition(Arc::clone(&active_gen_0), 3);
        assert_eq!(active_gen_0.in_flight_count(), 1);

        // Perform lookup on router
        let req_path = "/api/v1/tenants/tenant-us-east/invoices/inv-90812";
        let route_match = router_v0
            .lookup("GET", req_path)
            .expect("must match parameterized route");

        assert_eq!(route_match.handler_id, "mod.invoices.get");
        assert_eq!(route_match.params.len(), 2);
        assert_eq!(route_match.params[0].key, "tenant_id");
        assert_eq!(route_match.params[0].value, "tenant-us-east");
        assert_eq!(route_match.params[1].key, "invoice_id");
        assert_eq!(route_match.params[1].value, "inv-90812");

        // While lease is held, prepare Generation 1 (Hot swap without rebuild)
        let mut table_v1 = RouteTable::new();
        table_v1.add("GET", "/api/v1/health", "mod.health");
        table_v1.add("GET", "/api/v2/settlement", "mod.settlement");
        let router_v1 = Arc::new(compile_route_table(&table_v1));

        let gen_id_1 = GenerationId::new();
        let mut act_set_1 = ActivationSet::new(gen_id_1, 101);
        for r in &table_v1.routes {
            act_set_1.add_route(format!("{} {}", r.method, r.path));
        }
        let gen_v1 = Generation::new(101, "generation-v1").with_activation_set(act_set_1);
        let active_gen_1 = Arc::new(ActiveGeneration::new(gen_v1));

        // Gen 0 still has 1 in-flight lease
        assert_eq!(active_gen_0.in_flight_count(), 1);
        assert_eq!(active_gen_1.in_flight_count(), 0);

        // New request arrives on Gen 1
        {
            let lease_1 = GenerationLease::with_partition(Arc::clone(&active_gen_1), 7);
            assert_eq!(active_gen_1.in_flight_count(), 1);

            let m1 = router_v1
                .lookup("GET", "/api/v2/settlement")
                .expect("v2 route must match on gen 1");
            assert_eq!(m1.handler_id, "mod.settlement.get");

            // Dropping lease 1
            drop(lease_1);
            assert_eq!(active_gen_1.in_flight_count(), 0);
        }

        // Gen 0 lease still active
        assert_eq!(active_gen_0.in_flight_count(), 1);
        drop(lease);
    }

    // After dropping lease on Gen 0, in-flight count drains to strictly 0!
    assert_eq!(active_gen_0.in_flight_count(), 0);
}
