use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use application::app::ApplicationBuilder;
use application::container::{Container, InjectionError, ScopeGuard};
use application::lifecycle::{validate_transition, ApplicationState, TransactionalBootCoordinator};
use application::provider::ServiceProvider;
use kernel::error::AppError;
use kernel::TenantId;
use uuid::Uuid;

// Test 1: Full legal lifecycle progression through TransactionalBootCoordinator
#[tokio::test]
async fn test_valid_boot_lifecycle_progression() {
    let coordinator = TransactionalBootCoordinator::new();
    assert_eq!(coordinator.state().await, ApplicationState::Created);

    // Created -> Configuring
    coordinator
        .transition_to(ApplicationState::Configuring)
        .await
        .expect("Created -> Configuring must succeed");
    assert_eq!(coordinator.state().await, ApplicationState::Configuring);

    // Configuring -> Validating
    coordinator
        .transition_to(ApplicationState::Validating)
        .await
        .expect("Configuring -> Validating must succeed");
    assert_eq!(coordinator.state().await, ApplicationState::Validating);

    // Validating -> Booting
    coordinator
        .transition_to(ApplicationState::Booting)
        .await
        .expect("Validating -> Booting must succeed");
    assert_eq!(coordinator.state().await, ApplicationState::Booting);

    // Booting -> Ready
    coordinator
        .transition_to(ApplicationState::Ready)
        .await
        .expect("Booting -> Ready must succeed");
    assert_eq!(coordinator.state().await, ApplicationState::Ready);

    // Ready -> Draining
    coordinator
        .transition_to(ApplicationState::Draining)
        .await
        .expect("Ready -> Draining must succeed");
    assert_eq!(coordinator.state().await, ApplicationState::Draining);

    // Draining -> Stopping
    coordinator
        .transition_to(ApplicationState::Stopping)
        .await
        .expect("Draining -> Stopping must succeed");
    assert_eq!(coordinator.state().await, ApplicationState::Stopping);

    // Stopping -> Stopped
    coordinator
        .transition_to(ApplicationState::Stopped)
        .await
        .expect("Stopping -> Stopped must succeed");
    assert_eq!(coordinator.state().await, ApplicationState::Stopped);
}

// Test 2: Validation refusal on illegal lifecycle jumps
#[test]
fn test_invalid_transition_refusal() {
    // Skipping states is illegal
    assert!(validate_transition(ApplicationState::Created, ApplicationState::Ready).is_err());
    assert!(validate_transition(ApplicationState::Created, ApplicationState::Booting).is_err());

    // Backwards transitions are illegal
    assert!(validate_transition(ApplicationState::Ready, ApplicationState::Configuring).is_err());
    assert!(validate_transition(ApplicationState::Booting, ApplicationState::Created).is_err());

    // Terminal state cannot transition anywhere
    assert!(validate_transition(ApplicationState::Stopped, ApplicationState::Created).is_err());
    assert!(validate_transition(ApplicationState::Stopped, ApplicationState::Ready).is_err());

    // Self transitions are illegal
    assert!(validate_transition(ApplicationState::Ready, ApplicationState::Ready).is_err());
    assert!(
        validate_transition(ApplicationState::Configuring, ApplicationState::Configuring).is_err()
    );

    // Explicit error check
    let err = validate_transition(ApplicationState::Created, ApplicationState::Ready).unwrap_err();
    assert_eq!(err.from, ApplicationState::Created);
    assert_eq!(err.to, ApplicationState::Ready);
}

// Dummy provider for testing compensating rollback
struct TrackingProvider {
    name: &'static str,
    deps: Vec<&'static str>,
    fail_on_boot: bool,
    booted: Arc<AtomicBool>,
    shutdown_order: Arc<Mutex<Vec<&'static str>>>,
}

impl ServiceProvider for TrackingProvider {
    fn name(&self) -> &str {
        self.name
    }

    fn dependencies(&self) -> Vec<&str> {
        self.deps.clone()
    }

    fn register(&self, _container: &Container) -> Result<(), AppError> {
        Ok(())
    }

    fn boot(&self, _app: &application::app::ApplicationInstance) -> Result<(), AppError> {
        if self.fail_on_boot {
            return Err(AppError::internal(format!("Boot failed in {}", self.name)));
        }
        self.booted.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn shutdown(&self, _app: &application::app::ApplicationInstance) -> Result<(), AppError> {
        let mut list = self.shutdown_order.lock().unwrap();
        list.push(self.name);
        Ok(())
    }
}

// Test 3: Compensating rollback on partial boot failure executes in reverse order
#[tokio::test]
async fn test_compensating_rollback_on_partial_boot_failure() {
    let p1_booted = Arc::new(AtomicBool::new(false));
    let p2_booted = Arc::new(AtomicBool::new(false));
    let shutdown_log = Arc::new(Mutex::new(Vec::new()));

    let builder = ApplicationBuilder::new("test-rollback-app")
        .with_provider(TrackingProvider {
            name: "provider-1",
            deps: vec![],
            fail_on_boot: false,
            booted: p1_booted.clone(),
            shutdown_order: shutdown_log.clone(),
        })
        .with_provider(TrackingProvider {
            name: "provider-2",
            deps: vec!["provider-1"],
            fail_on_boot: false,
            booted: p2_booted.clone(),
            shutdown_order: shutdown_log.clone(),
        })
        .with_provider(TrackingProvider {
            name: "provider-3-fails",
            deps: vec!["provider-2"],
            fail_on_boot: true,
            booted: Arc::new(AtomicBool::new(false)),
            shutdown_order: shutdown_log.clone(),
        });

    let result = builder.build();
    assert!(result.is_err(), "Boot must fail when provider 3 fails");

    // Both p1 and p2 booted before p3 failed
    assert!(p1_booted.load(Ordering::SeqCst));
    assert!(p2_booted.load(Ordering::SeqCst));

    // Reverse order rollback must shut down provider-2 then provider-1
    let log = shutdown_log.lock().unwrap();
    assert_eq!(*log, vec!["provider-2", "provider-1"]);
}

// Test 4: Container freezing prevents mutation after boot
#[test]
fn test_container_freezing_prevents_runtime_mutation() {
    let container = Container::new();
    assert!(!container.is_frozen());

    // Before freeze, try_singleton succeeds
    container
        .try_singleton("initial_service".to_string())
        .expect("try_singleton should succeed before freeze");

    container.freeze();
    assert!(container.is_frozen());

    // After freeze, try_singleton must return ContainerFrozen
    let err = container
        .try_singleton("new_service".to_string())
        .expect_err("try_singleton must fail after freeze");

    assert!(
        matches!(err, InjectionError::ContainerFrozen),
        "Expected InjectionError::ContainerFrozen, got: {:?}",
        err
    );
}

// Test 5: Scoped DI and RAII ScopeGuard cleanup
#[test]
fn test_scoped_di_and_raii_guard() {
    let container = Arc::new(Container::new());
    let instance_counter = Arc::new(AtomicUsize::new(0));

    let counter_clone = instance_counter.clone();
    container.scoped(move |_scope| {
        counter_clone.fetch_add(1, Ordering::SeqCst);
        Ok("scoped_resource".to_string())
    });

    let scope1 = container.create_scope();
    {
        let guard = ScopeGuard::new(scope1);
        let res1 = guard.resolve::<String>().unwrap();
        let res2 = guard.resolve::<String>().unwrap();

        assert_eq!(*res1, "scoped_resource");
        assert_eq!(*res2, "scoped_resource");
        // Within same scope, resolver should cache the instance
        assert_eq!(instance_counter.load(Ordering::SeqCst), 1);
        // Guard drops here and triggers clear()
    }

    // New scope generates a new instance
    let scope2 = container.create_scope();
    {
        let guard = ScopeGuard::new(scope2);
        let _res3 = guard.resolve::<String>().unwrap();
        assert_eq!(instance_counter.load(Ordering::SeqCst), 2);
    }
}

// Test 6: Tenant isolation in RequestScope
#[test]
fn test_tenant_binding_on_scope() {
    let container = Arc::new(Container::new());
    let tenant_id = TenantId(Uuid::new_v4());

    let scope = container.create_tenant_scope(tenant_id.clone());
    assert_eq!(scope.tenant_id(), Some(&tenant_id));

    let default_scope = container.create_scope();
    assert_eq!(default_scope.tenant_id(), None);
}
