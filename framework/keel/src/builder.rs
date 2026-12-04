//! The fluent, public framework bootstrap builder for KELSON.
//!
//! Provides the canonical `Kelson::app("name")` and `Keel::application("name")` bootstrap facade
//! defined in Architecture Master Specification V2 §3.1 and Phase 8 Master Engineering Plan.

use std::path::PathBuf;

use axum::Router;
use keel_application_host::{ApplicationHost, Host};
use keel_config::{FrozenConfig, PlatformConfig};
use keel_lifecycle::Provider;
use keel_registry::{ApplicationPlan, MiddlewareCatalog, PlatformGraph};
use kernel::error::AppError;

/// The canonical KELSON application bootstrapper.
pub struct Keel {
    name: String,
    config_path: Option<PathBuf>,
    explicit_config: Option<PlatformConfig>,
    application_root: PathBuf,
    routes: Option<Router>,
    providers: Vec<Box<dyn Provider>>,
}

/// Primary framework facade alias.
pub type Kelson = Keel;

impl Keel {
    /// Establish application identity and create a new builder.
    pub fn application(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            config_path: Some(PathBuf::from("config")),
            explicit_config: None,
            application_root: PathBuf::from("."),
            routes: None,
            providers: Vec::new(),
        }
    }

    /// Ergonomic shorthand to initialize a KELSON application builder.
    pub fn app(name: impl Into<String>) -> Self {
        Self::application(name)
    }

    /// Configure the path to the configuration file or directory.
    pub fn configuration(mut self, path: impl Into<PathBuf>) -> Self {
        self.config_path = Some(path.into());
        self
    }

    /// Provide an in-memory or programmatic `PlatformConfig` directly.
    pub fn with_config(mut self, config: PlatformConfig) -> Self {
        self.explicit_config = Some(config);
        self
    }

    /// Set the application root used for fail-closed module discovery.
    ///
    /// The root may contain `modules/`, `applications/`, `packages.toml`, and
    /// `routes/`. The default is the current working directory. Passing the
    /// `modules/` subdirectory itself is not correct: discovery needs the app
    /// root so it can also resolve indexed packages and root route files.
    pub fn discover_modules(mut self, application_root: impl Into<PathBuf>) -> Self {
        self.application_root = application_root.into();
        self
    }

    /// HTTP ingress is enabled by the current application host by default.
    /// This compatibility method does not change host composition.
    #[deprecated(
        note = "HTTP ingress is already enabled by the current host; this method is a no-op"
    )]
    pub fn with_http(self) -> Self {
        self
    }

    /// This compatibility method does not register telemetry providers.
    /// Register concrete `Provider` implementations with `with_provider` instead.
    #[deprecated(
        note = "This method does not install observability providers; register providers explicitly"
    )]
    pub fn with_observability(self) -> Self {
        self
    }

    /// Register a lifecycle provider.
    pub fn with_provider<P: Provider + 'static>(mut self, provider: P) -> Self {
        self.providers.push(Box::new(provider));
        self
    }

    /// Register a boxed lifecycle provider.
    pub fn with_provider_boxed(mut self, provider: Box<dyn Provider>) -> Self {
        self.providers.push(provider);
        self
    }

    /// Configure application routes via a fluent closure.
    pub fn with_routes(mut self, configure: impl FnOnce(Router) -> Router) -> Self {
        let base = self.routes.take().unwrap_or_default();
        self.routes = Some(configure(base));
        self
    }

    /// Set or replace the application Axum router.
    pub fn with_router(mut self, router: Router) -> Self {
        self.routes = Some(router);
        self
    }

    /// Return the application name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Validate configuration, compile platform graphs and module plans,
    /// and prepare the host lifecycle for serving traffic.
    pub async fn prepare(self) -> Result<PreparedKeelApplication, AppError> {
        let cfg = if let Some(explicit) = self.explicit_config {
            explicit.freeze()
        } else if let Some(ref path) = self.config_path {
            if path.exists() {
                PlatformConfig::load(Some(path))
                    .map_err(|e| {
                        AppError::internal(format!(
                            "failed to load config at {}: {e}",
                            path.display()
                        ))
                    })?
                    .freeze()
            } else {
                PlatformConfig::load(None)
                    .map_err(|e| AppError::internal(format!("failed to load default config: {e}")))?
                    .freeze()
            }
        } else {
            PlatformConfig::load(None)
                .map_err(|e| AppError::internal(format!("failed to load default config: {e}")))?
                .freeze()
        };

        // Discover the application graph from the configured project root.
        // Never substitute an empty graph when discovery or validation fails:
        // doing so would boot a healthy-looking host with silently missing modules.
        if !self.application_root.is_dir() {
            return Err(AppError::validation(format!(
                "application root does not exist or is not a directory: {}",
                self.application_root.display()
            )));
        }
        let manifests =
            keel_registry::discover_manifests(&self.application_root).map_err(|error| {
                AppError::validation(format!(
                    "application module discovery failed at {}: {error}",
                    self.application_root.display()
                ))
            })?;
        let graph = PlatformGraph::compile(manifests).map_err(|violations| {
            let details = violations
                .iter()
                .map(|violation| format!("{}: {}", violation.code, violation.message))
                .collect::<Vec<_>>()
                .join("; ");
            AppError::validation(format!("application module graph rejected: {details}"))
        })?;
        let plan =
            ApplicationPlan::from_graph(&graph, &MiddlewareCatalog::builtin()).map_err(|e| {
                AppError::internal(format!("failed to generate application plan: {e:?}"))
            })?;

        let declared_operations: Vec<keel_command::DeclaredService> = plan
            .services_with_versions()
            .into_iter()
            .map(|(service, version)| keel_command::DeclaredService {
                qualified: service.qualified.clone(),
                profile: service.profile,
                version: version.map(str::to_string),
            })
            .collect();

        let mut host_builder = ApplicationHost::builder();
        host_builder.with_plan(plan);
        for provider in self.providers {
            host_builder.add_adapter(provider);
        }

        let host = host_builder
            .boot()
            .await
            .map_err(|e| AppError::internal(format!("application host boot failed: {e}")))?;

        // RF11: close the compiled plan against the executable handler table
        // before this application is handed back for serving. The demos do
        // this by hand; the facade is the one place every application boots
        // through, so a missing or undeclared handler must refuse here. An
        // operation the plan declares but no booted bus can dispatch is just
        // as unavailable as one whose handler was never registered.
        match host.registry().get::<keel_command::CommandBus>() {
            Ok(bus) => bus
                .validate_declared_operations(&declared_operations)
                .map_err(|error| {
                    AppError::validation(format!(
                        "application plan/handler closure rejected: {error}"
                    ))
                })?,
            Err(_) if declared_operations.is_empty() => {}
            Err(error) => {
                return Err(AppError::validation(format!(
                    "the application plan declares {} operation(s) but no CommandBus is \
                     registered in the host: {error}",
                    declared_operations.len()
                )))
            }
        }

        Ok(PreparedKeelApplication {
            name: self.name,
            host,
            cfg,
            routes: self.routes,
        })
    }

    /// One-shot execution: prepare the application and serve HTTP requests until SIGINT/Ctrl+C.
    pub async fn run(self) -> Result<(), AppError> {
        let app = self.prepare().await?;
        app.serve().await
    }

    /// One-shot execution with custom shutdown signal: prepare and serve until the signal resolves.
    pub async fn run_until(
        self,
        shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> Result<(), AppError> {
        let app = self.prepare().await?;
        app.serve_until_shutdown(shutdown).await
    }
}

/// A validated, booted KELSON application ready to serve traffic.
pub struct PreparedKeelApplication {
    name: String,
    host: Host,
    cfg: FrozenConfig,
    routes: Option<Router>,
}

impl PreparedKeelApplication {
    /// Return the application name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Return a reference to the active configuration.
    pub fn config(&self) -> &FrozenConfig {
        &self.cfg
    }

    /// Return a reference to the booted application host.
    pub fn host(&self) -> &Host {
        &self.host
    }

    /// Return a reference to the booted lifecycle service registry.
    pub fn registry(&self) -> &keel_lifecycle::ServiceRegistry {
        self.host.registry()
    }

    /// Build the combined router while retaining this application as the
    /// lifecycle owner. After the external server stops, call `shutdown()`.
    pub fn router(&self) -> Router {
        self.host
            .router_with(self.routes.clone().unwrap_or_default())
    }

    /// Transfer the composed router and the lifecycle owner together. The
    /// caller must retain the host and invoke `shutdown()` after ingress drains.
    pub fn into_router_with_host(self) -> (Router, Host) {
        let app_router = self.routes.unwrap_or_default();
        self.host.into_router_with_host(app_router)
    }

    /// Build the combined router and drop the lifecycle owner.
    /// This compatibility method cannot run asynchronous provider teardown;
    /// prefer `router()` followed by `shutdown()`, or `into_router_with_host()`.
    pub fn into_router(self) -> Router {
        let app_router = self.routes.unwrap_or_default();
        self.host.into_router(app_router)
    }

    /// Stop all providers in reverse startup order when an external server has
    /// finished using the router returned by `router()`.
    pub async fn shutdown(mut self) -> Result<(), AppError> {
        self.host.shutdown().await.map_err(|error| {
            AppError::internal(format!("application host shutdown failed: {error}"))
        })
    }

    /// Mount an application router and start accepting HTTP requests.
    pub async fn serve_with(self, app_router: Router) -> Result<(), AppError> {
        let shutdown = async {
            let _ = tokio::signal::ctrl_c().await;
        };
        self.serve_with_shutdown(app_router, shutdown).await
    }

    /// Start serving HTTP requests with the configured or default host router.
    pub async fn serve(self) -> Result<(), AppError> {
        let app_router = self.routes.clone().unwrap_or_default();
        self.serve_with(app_router).await
    }

    /// Start serving HTTP requests until the provided shutdown signal fires.
    pub async fn serve_until_shutdown(
        self,
        shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> Result<(), AppError> {
        let app_router = self.routes.clone().unwrap_or_default();
        self.serve_with_shutdown(app_router, shutdown).await
    }

    /// Internal serve implementation accepting custom shutdown signal.
    pub async fn serve_with_shutdown(
        self,
        app_router: Router,
        shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    ) -> Result<(), AppError> {
        let listen_address = self.cfg.app().listen.clone();
        let mut host = self.host;
        let router = host.router_with(app_router);

        // Keep the lifecycle owner alive while Axum serves. Regardless of
        // whether address parsing, bind or serving fails, provider teardown is
        // attempted after ingress has stopped.
        let serve_result: Result<(), AppError> = async {
            let addr: std::net::SocketAddr = listen_address.parse().map_err(|error| {
                AppError::internal(format!(
                    "invalid listen address '{listen_address}' in config: {error}"
                ))
            })?;
            let listener = tokio::net::TcpListener::bind(&addr)
                .await
                .map_err(|error| {
                    AppError::internal(format!("failed to bind TCP listener on {addr}: {error}"))
                })?;
            axum::serve(listener, router)
                .with_graceful_shutdown(shutdown)
                .await
                .map_err(|error| {
                    AppError::internal(format!("HTTP server terminated with error: {error}"))
                })?;
            Ok(())
        }
        .await;

        let shutdown_result = host.shutdown().await.map_err(|error| {
            AppError::internal(format!("application host shutdown failed: {error}"))
        });
        match (serve_result, shutdown_result) {
            (Ok(()), Ok(())) => Ok(()),
            (Err(serve_error), Ok(())) => Err(serve_error),
            (Ok(()), Err(shutdown_error)) => Err(shutdown_error),
            (Err(serve_error), Err(shutdown_error)) => Err(AppError::internal(format!(
                "{serve_error}; additionally, {shutdown_error}"
            ))),
        }
    }
}
