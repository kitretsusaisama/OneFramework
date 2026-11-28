//! Application registry service contracts and in-memory implementation.

use super::aggregate::{Application, Environment, EnvironmentType};
use super::error::ApplicationRegistryError;
use kernel::identity::{ApplicationId, EnvironmentId, GenerationId, OrganizationId};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use time::OffsetDateTime;

/// Port for querying and managing registered applications and environments.
#[allow(async_fn_in_trait)]
pub trait ApplicationRegistryService: Send + Sync {
    async fn register_application(
        &self,
        id: ApplicationId,
        organization_id: OrganizationId,
        slug: String,
        name: String,
    ) -> Result<Application, ApplicationRegistryError>;

    async fn get_application(
        &self,
        id: &ApplicationId,
    ) -> Result<Application, ApplicationRegistryError>;

    async fn list_by_organization(
        &self,
        organization_id: &OrganizationId,
    ) -> Result<Vec<Application>, ApplicationRegistryError>;

    async fn add_environment(
        &self,
        application_id: &ApplicationId,
        environment_id: EnvironmentId,
        name: String,
        environment_type: EnvironmentType,
        region: String,
    ) -> Result<Environment, ApplicationRegistryError>;

    async fn promote_generation(
        &self,
        application_id: &ApplicationId,
        environment_id: &EnvironmentId,
        generation_id: GenerationId,
    ) -> Result<(), ApplicationRegistryError>;
}

/// Thread-safe in-memory application registry for standalone operation and testing.
#[derive(Debug, Default, Clone)]
pub struct InMemoryApplicationRegistry {
    apps: Arc<RwLock<HashMap<ApplicationId, Application>>>,
}

impl InMemoryApplicationRegistry {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ApplicationRegistryService for InMemoryApplicationRegistry {
    async fn register_application(
        &self,
        id: ApplicationId,
        organization_id: OrganizationId,
        slug: String,
        name: String,
    ) -> Result<Application, ApplicationRegistryError> {
        let mut apps = self
            .apps
            .write()
            .map_err(|e| ApplicationRegistryError::Storage(e.to_string()))?;

        // Slug collision check within the same organization
        if apps
            .values()
            .any(|a| a.organization_id == organization_id && a.slug == slug)
        {
            return Err(ApplicationRegistryError::SlugAlreadyExists(
                slug,
                organization_id,
            ));
        }

        let now = OffsetDateTime::now_utc();
        let app = Application::new(id, organization_id, slug, name, now);
        apps.insert(id, app.clone());
        Ok(app)
    }

    async fn get_application(
        &self,
        id: &ApplicationId,
    ) -> Result<Application, ApplicationRegistryError> {
        let apps = self
            .apps
            .read()
            .map_err(|e| ApplicationRegistryError::Storage(e.to_string()))?;
        apps.get(id)
            .cloned()
            .ok_or(ApplicationRegistryError::ApplicationNotFound(*id))
    }

    async fn list_by_organization(
        &self,
        organization_id: &OrganizationId,
    ) -> Result<Vec<Application>, ApplicationRegistryError> {
        let apps = self
            .apps
            .read()
            .map_err(|e| ApplicationRegistryError::Storage(e.to_string()))?;
        Ok(apps
            .values()
            .filter(|a| a.organization_id == *organization_id)
            .cloned()
            .collect())
    }

    async fn add_environment(
        &self,
        application_id: &ApplicationId,
        environment_id: EnvironmentId,
        name: String,
        environment_type: EnvironmentType,
        region: String,
    ) -> Result<Environment, ApplicationRegistryError> {
        let mut apps = self
            .apps
            .write()
            .map_err(|e| ApplicationRegistryError::Storage(e.to_string()))?;
        let app =
            apps.get_mut(application_id)
                .ok_or(ApplicationRegistryError::ApplicationNotFound(
                    *application_id,
                ))?;
        let now = OffsetDateTime::now_utc();
        app.add_environment(environment_id, name, environment_type, region, now)
            .cloned()
    }

    async fn promote_generation(
        &self,
        application_id: &ApplicationId,
        environment_id: &EnvironmentId,
        generation_id: GenerationId,
    ) -> Result<(), ApplicationRegistryError> {
        let mut apps = self
            .apps
            .write()
            .map_err(|e| ApplicationRegistryError::Storage(e.to_string()))?;
        let app =
            apps.get_mut(application_id)
                .ok_or(ApplicationRegistryError::ApplicationNotFound(
                    *application_id,
                ))?;
        let now = OffsetDateTime::now_utc();
        app.promote_generation(environment_id, generation_id, now)
    }
}
