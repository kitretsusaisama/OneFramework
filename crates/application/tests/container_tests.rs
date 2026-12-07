//! The DI kernel's own contract. Everything else that used to live in this
//! crate (validation, manifests, module traits, plans) duplicated an
//! implementation that is already on the boot path — see
//! `docs/superpowers/plans/2026-12-07-l16-app-platform-gaps.md` Task A.

use application::container::{Container, InjectionError};

// 1. Container Services
trait PaymentGateway: Send + Sync {
    fn charge(&self, amount_cents: u64) -> bool;
}

struct StripeGateway {
    api_key: String,
}

impl PaymentGateway for StripeGateway {
    fn charge(&self, amount_cents: u64) -> bool {
        amount_cents > 0 && !self.api_key.is_empty()
    }
}

#[test]
fn test_ioc_container_resolution_and_missing_safety() {
    let container = Container::new();

    // Register a singleton
    let stripe = StripeGateway {
        api_key: "sk_test_123456789".into(),
    };
    container.singleton(stripe);

    assert!(container.has::<StripeGateway>());

    // Resolve successfully
    let resolved = container
        .resolve::<StripeGateway>()
        .expect("must resolve registered singleton");
    assert_eq!(resolved.api_key, "sk_test_123456789");
    assert!(resolved.charge(5000));

    // Resolve unregistered service
    #[derive(Debug)]
    struct MissingService;
    let missing_err = container
        .resolve::<MissingService>()
        .expect_err("unregistered service must fail");
    match missing_err {
        InjectionError::NotFound(name) => {
            assert!(name.contains("MissingService"));
        }
        _ => panic!("expected NotFound error"),
    }
}

// 2. Advanced IoC Lifetimes and Graph Validation Tests
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct RequestScopedDb {
    connection_id: usize,
}

struct TransientOperation {
    op_id: usize,
}

#[test]
fn test_scoped_and_transient_service_lifetimes() {
    let container = Arc::new(Container::new());

    static DB_COUNTER: AtomicUsize = AtomicUsize::new(1);
    static OP_COUNTER: AtomicUsize = AtomicUsize::new(100);

    // Register scoped DB connection
    container.scoped(|_scope| {
        Ok(RequestScopedDb {
            connection_id: DB_COUNTER.fetch_add(1, Ordering::SeqCst),
        })
    });

    // Register transient operation
    container.transient(|_scope| {
        Ok(TransientOperation {
            op_id: OP_COUNTER.fetch_add(1, Ordering::SeqCst),
        })
    });

    let scope1 = container.create_scope();
    let scope2 = container.create_scope();

    // In scope 1, repeated resolution yields the SAME scoped instance
    let db1_first = scope1.resolve::<RequestScopedDb>().expect("resolves");
    let db1_second = scope1.resolve::<RequestScopedDb>().expect("resolves");
    assert_eq!(db1_first.connection_id, db1_second.connection_id);

    // Across scopes, instances are DISJOINT
    let db2 = scope2.resolve::<RequestScopedDb>().expect("resolves");
    assert_ne!(db1_first.connection_id, db2.connection_id);

    // Transient service yields NEW instance every single call within the same scope
    let op1 = scope1.resolve::<TransientOperation>().expect("resolves");
    let op2 = scope1.resolve::<TransientOperation>().expect("resolves");
    assert_ne!(op1.op_id, op2.op_id);
}

#[test]
fn test_circular_dependency_graph_validation() {
    let container = Container::new();

    struct ServiceA;
    struct ServiceB;
    struct ServiceC;

    // A -> B -> C -> A (cycle!)
    container.declare_dependency::<ServiceA, ServiceB>();
    container.declare_dependency::<ServiceB, ServiceC>();
    container.declare_dependency::<ServiceC, ServiceA>();

    let validation_err = container
        .validate_graph()
        .expect_err("must catch cyclic dependency at boot");

    match validation_err {
        InjectionError::CircularDependency(cycle) => {
            assert!(cycle.contains("ServiceA"));
            assert!(cycle.contains("ServiceB"));
            assert!(cycle.contains("ServiceC"));
        }
        _ => panic!("expected CircularDependency error"),
    }
}
