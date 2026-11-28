//! P6.2 Service Provider Lifecycle, Two-Phase Boot, and Anti-Duplication Tests.

use application::app::{ApplicationBuilder, ApplicationInstance};
use application::container::Container;
use application::outbox::{OutboxSink, TransactionalOutboxCoordinator, UnitOfWorkContext};
use application::provider::{ProviderRegistry, ServiceProvider};
use kernel::error::AppError;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use uuid::Uuid;

// --- Test Fixtures ---

struct DatabaseConnection {
    pub url: String,
}

struct AuthService {
    pub db: Arc<DatabaseConnection>,
}

struct DatabaseProvider {
    registered: Arc<AtomicBool>,
    booted: Arc<AtomicBool>,
}

impl ServiceProvider for DatabaseProvider {
    fn name(&self) -> &str {
        "database"
    }

    fn register(&self, container: &Container) -> Result<(), AppError> {
        self.registered.store(true, Ordering::SeqCst);
        container.singleton(DatabaseConnection {
            url: "postgres://clinic_admin:secret@localhost:5432/clinic".to_string(),
        });
        Ok(())
    }

    fn boot(&self, _app: &ApplicationInstance) -> Result<(), AppError> {
        self.booted.store(true, Ordering::SeqCst);
        Ok(())
    }
}

struct AuthProvider {
    registered: Arc<AtomicBool>,
    booted: Arc<AtomicBool>,
}

impl ServiceProvider for AuthProvider {
    fn name(&self) -> &str {
        "auth"
    }

    fn dependencies(&self) -> Vec<&str> {
        vec!["database"]
    }

    fn register(&self, container: &Container) -> Result<(), AppError> {
        self.registered.store(true, Ordering::SeqCst);
        let db = container
            .resolve::<DatabaseConnection>()
            .map_err(|e| AppError::internal(e.to_string()))?;
        container.singleton(AuthService { db });
        Ok(())
    }

    fn boot(&self, _app: &ApplicationInstance) -> Result<(), AppError> {
        self.booted.store(true, Ordering::SeqCst);
        Ok(())
    }
}

struct NotificationProvider {
    boot_order_observed: Arc<AtomicUsize>,
    global_counter: Arc<AtomicUsize>,
}

impl ServiceProvider for NotificationProvider {
    fn name(&self) -> &str {
        "notifications"
    }

    fn dependencies(&self) -> Vec<&str> {
        vec!["auth"]
    }

    fn register(&self, _container: &Container) -> Result<(), AppError> {
        Ok(())
    }

    fn boot(&self, app: &ApplicationInstance) -> Result<(), AppError> {
        let auth = app.resolve::<AuthService>();
        assert!(
            auth.is_ok(),
            "AuthService must be resolvable during notification boot"
        );
        let order = self.global_counter.fetch_add(1, Ordering::SeqCst);
        self.boot_order_observed.store(order, Ordering::SeqCst);
        Ok(())
    }
}

#[test]
fn test_provider_topological_sort_and_two_phase_lifecycle() {
    let db_reg = Arc::new(AtomicBool::new(false));
    let db_boot = Arc::new(AtomicBool::new(false));
    let auth_reg = Arc::new(AtomicBool::new(false));
    let auth_boot = Arc::new(AtomicBool::new(false));
    let counter = Arc::new(AtomicUsize::new(1));
    let notif_order = Arc::new(AtomicUsize::new(0));

    // Register in reverse order: notifications -> auth -> database
    let app = ApplicationBuilder::new("clinic-core")
        .with_provider(NotificationProvider {
            boot_order_observed: notif_order.clone(),
            global_counter: counter.clone(),
        })
        .with_provider(AuthProvider {
            registered: auth_reg.clone(),
            booted: auth_boot.clone(),
        })
        .with_provider(DatabaseProvider {
            registered: db_reg.clone(),
            booted: db_boot.clone(),
        })
        .build()
        .expect("Application bootstrap with valid dependency topology must succeed");

    // Assert two-phase initialization executed in topological order
    assert!(db_reg.load(Ordering::SeqCst));
    assert!(db_boot.load(Ordering::SeqCst));
    assert!(auth_reg.load(Ordering::SeqCst));
    assert!(auth_boot.load(Ordering::SeqCst));
    assert_eq!(notif_order.load(Ordering::SeqCst), 1);

    // Verify services are resolvable from application instance
    let auth = app.resolve::<AuthService>().expect("AuthService resolved");
    assert_eq!(
        auth.db.url,
        "postgres://clinic_admin:secret@localhost:5432/clinic"
    );
}

// --- Circular Dependency Test Fixtures ---

struct CycleA;
impl ServiceProvider for CycleA {
    fn name(&self) -> &str {
        "cycle_a"
    }
    fn dependencies(&self) -> Vec<&str> {
        vec!["cycle_b"]
    }
}

struct CycleB;
impl ServiceProvider for CycleB {
    fn name(&self) -> &str {
        "cycle_b"
    }
    fn dependencies(&self) -> Vec<&str> {
        vec!["cycle_a"]
    }
}

#[test]
fn test_provider_circular_dependency_fails_closed() {
    let mut registry = ProviderRegistry::new();
    registry.add(Arc::new(CycleA));
    registry.add(Arc::new(CycleB));

    let res = registry.resolve_order();
    assert!(res.is_err(), "Circular dependency must be rejected");
    let err = res.err().unwrap().to_string();
    assert!(
        err.contains("ERR_CIRCULAR_PROVIDER_DEPENDENCY"),
        "Error message must indicate circular dependency: {err}"
    );
}

#[test]
fn test_provider_missing_dependency_fails_closed() {
    struct MissingDep;
    impl ServiceProvider for MissingDep {
        fn name(&self) -> &str {
            "service_x"
        }
        fn dependencies(&self) -> Vec<&str> {
            vec!["non_existent_redis"]
        }
    }

    let mut registry = ProviderRegistry::new();
    registry.add(Arc::new(MissingDep));

    let res = registry.resolve_order();
    assert!(res.is_err(), "Missing dependency must be rejected");
    let err = res.err().unwrap().to_string();
    assert!(err.contains("non_existent_redis"));
}

// --- Unit of Work Transaction Helper Fixtures ---

struct MockUow {
    committed: bool,
    rolled_back: bool,
}

impl OutboxSink for MockUow {
    fn append_outbox_event(
        &mut self,
        _event_id: Uuid,
        _event_type: &str,
        _tenant_id: Option<String>,
        _aggregate_type: Option<&str>,
        _aggregate_id: Option<&str>,
        _aggregate_version: Option<u64>,
        _payload: Vec<u8>,
    ) -> Result<(), AppError> {
        Ok(())
    }
}

impl UnitOfWorkContext for MockUow {
    fn commit_transaction(&mut self) -> Result<(), AppError> {
        self.committed = true;
        Ok(())
    }

    fn rollback_transaction(&mut self) -> Result<(), AppError> {
        self.rolled_back = true;
        Ok(())
    }
}

#[test]
fn test_first_party_transaction_helper_commit_and_rollback() {
    // 1. Success case commits
    let mut uow_success = MockUow {
        committed: false,
        rolled_back: false,
    };
    let res = TransactionalOutboxCoordinator::execute_transaction(&mut uow_success, |_uow| {
        Ok("result_value")
    });
    assert!(res.is_ok());
    assert_eq!(res.unwrap(), "result_value");
    assert!(uow_success.committed);
    assert!(!uow_success.rolled_back);

    // 2. Error case rolls back
    let mut uow_fail = MockUow {
        committed: false,
        rolled_back: false,
    };
    let err_res: Result<(), AppError> =
        TransactionalOutboxCoordinator::execute_transaction(&mut uow_fail, |_uow| {
            Err(AppError::conflict(
                "simulated database constraint violation",
            ))
        });
    assert!(err_res.is_err());
    assert!(!uow_fail.committed);
    assert!(uow_fail.rolled_back);
}
