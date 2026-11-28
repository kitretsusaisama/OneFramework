//! Application aggregate root and environment topology.

use super::error::ApplicationRegistryError;
use kernel::identity::{ApplicationId, EnvironmentId, GenerationId, OrganizationId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use time::OffsetDateTime;

/// Environment deployment classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EnvironmentType {
    Development,
    Staging,
    Production,
}

/// An isolated deployment environment for an application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Environment {
    pub id: EnvironmentId,
    pub application_id: ApplicationId,
    pub name: String,
    pub environment_type: EnvironmentType,
    pub region: String,
    pub active_generation: Option<GenerationId>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// Application aggregate root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Application {
    pub id: ApplicationId,
    pub organization_id: OrganizationId,
    pub slug: String,
    pub name: String,
    pub environments: HashMap<EnvironmentId, Environment>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

impl Application {
    /// Creates a new registered application.
    pub fn new(
        id: ApplicationId,
        organization_id: OrganizationId,
        slug: String,
        name: String,
        now: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            organization_id,
            slug,
            name,
            environments: HashMap::new(),
            created_at: now,
            updated_at: now,
        }
    }

    /// Registers a new environment within this application.
    pub fn add_environment(
        &mut self,
        id: EnvironmentId,
        name: String,
        environment_type: EnvironmentType,
        region: String,
        now: OffsetDateTime,
    ) -> Result<&Environment, ApplicationRegistryError> {
        // Enforce unique environment names within the application
        if self.environments.values().any(|e| e.name == name) {
            return Err(ApplicationRegistryError::EnvironmentAlreadyExists(
                name, self.id,
            ));
        }

        let env = Environment {
            id,
            application_id: self.id,
            name,
            environment_type,
            region,
            active_generation: None,
            created_at: now,
            updated_at: now,
        };

        self.environments.insert(id, env);
        self.updated_at = now;
        Ok(self
            .environments
            .get(&id)
            .expect("inserted environment exists"))
    }

    /// Promotes a generation to active on a designated environment.
    pub fn promote_generation(
        &mut self,
        env_id: &EnvironmentId,
        generation_id: GenerationId,
        now: OffsetDateTime,
    ) -> Result<(), ApplicationRegistryError> {
        let env = self
            .environments
            .get_mut(env_id)
            .ok_or(ApplicationRegistryError::EnvironmentNotFound(*env_id))?;

        env.active_generation = Some(generation_id);
        env.updated_at = now;
        self.updated_at = now;
        Ok(())
    }
}
