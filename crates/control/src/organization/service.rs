//! Organization service contracts and concurrent repository implementation.

use super::aggregate::{Organization, OrganizationRole};
use super::error::OrganizationError;
use kernel::identity::{OrganizationId, PrincipalId};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use time::OffsetDateTime;

/// Service port for managing organizations.
#[allow(async_fn_in_trait)]
pub trait OrganizationService: Send + Sync {
    async fn create_organization(
        &self,
        id: OrganizationId,
        slug: String,
        name: String,
        primary_owner: PrincipalId,
    ) -> Result<Organization, OrganizationError>;

    async fn get_organization(
        &self,
        id: &OrganizationId,
    ) -> Result<Organization, OrganizationError>;

    async fn get_by_slug(&self, slug: &str) -> Result<Organization, OrganizationError>;

    async fn update_member_role(
        &self,
        id: &OrganizationId,
        principal: PrincipalId,
        role: OrganizationRole,
    ) -> Result<(), OrganizationError>;

    async fn remove_member(
        &self,
        id: &OrganizationId,
        principal: &PrincipalId,
    ) -> Result<(), OrganizationError>;

    async fn transfer_ownership(
        &self,
        id: &OrganizationId,
        actor: &PrincipalId,
        new_owner: PrincipalId,
    ) -> Result<(), OrganizationError>;

    async fn suspend(&self, id: &OrganizationId, reason: String) -> Result<(), OrganizationError>;

    async fn reactivate(&self, id: &OrganizationId) -> Result<(), OrganizationError>;
}

/// Thread-safe in-memory organization repository for testing and control plane routing.
#[derive(Debug, Default, Clone)]
pub struct InMemoryOrganizationRepository {
    by_id: Arc<RwLock<HashMap<OrganizationId, Organization>>>,
    by_slug: Arc<RwLock<HashMap<String, OrganizationId>>>,
}

impl InMemoryOrganizationRepository {
    pub fn new() -> Self {
        Self::default()
    }
}

impl OrganizationService for InMemoryOrganizationRepository {
    async fn create_organization(
        &self,
        id: OrganizationId,
        slug: String,
        name: String,
        primary_owner: PrincipalId,
    ) -> Result<Organization, OrganizationError> {
        let mut slugs = self
            .by_slug
            .write()
            .map_err(|e| OrganizationError::Storage(e.to_string()))?;
        if slugs.contains_key(&slug) {
            return Err(OrganizationError::SlugAlreadyExists(slug));
        }

        let now = OffsetDateTime::now_utc();
        let org = Organization::new(id, slug.clone(), name, primary_owner, now);

        let mut orgs = self
            .by_id
            .write()
            .map_err(|e| OrganizationError::Storage(e.to_string()))?;
        slugs.insert(slug, id);
        orgs.insert(id, org.clone());

        Ok(org)
    }

    async fn get_organization(
        &self,
        id: &OrganizationId,
    ) -> Result<Organization, OrganizationError> {
        let orgs = self
            .by_id
            .read()
            .map_err(|e| OrganizationError::Storage(e.to_string()))?;
        orgs.get(id)
            .cloned()
            .ok_or(OrganizationError::NotFound(*id))
    }

    async fn get_by_slug(&self, slug: &str) -> Result<Organization, OrganizationError> {
        // The read guard must be dropped before the `await`: it is not `Send`,
        // and holding it across a suspension point would make this future
        // non-Send and deadlock any writer waiting on the same lock.
        let id = {
            let slugs = self
                .by_slug
                .read()
                .map_err(|e| OrganizationError::Storage(e.to_string()))?;
            *slugs
                .get(slug)
                .ok_or_else(|| OrganizationError::NotFound(OrganizationId::root()))?
        };
        self.get_organization(&id).await
    }

    async fn update_member_role(
        &self,
        id: &OrganizationId,
        principal: PrincipalId,
        role: OrganizationRole,
    ) -> Result<(), OrganizationError> {
        let mut orgs = self
            .by_id
            .write()
            .map_err(|e| OrganizationError::Storage(e.to_string()))?;
        let org = orgs.get_mut(id).ok_or(OrganizationError::NotFound(*id))?;
        let now = OffsetDateTime::now_utc();
        org.set_member_role(principal, role, now)
    }

    async fn remove_member(
        &self,
        id: &OrganizationId,
        principal: &PrincipalId,
    ) -> Result<(), OrganizationError> {
        let mut orgs = self
            .by_id
            .write()
            .map_err(|e| OrganizationError::Storage(e.to_string()))?;
        let org = orgs.get_mut(id).ok_or(OrganizationError::NotFound(*id))?;
        let now = OffsetDateTime::now_utc();
        org.remove_member(principal, now)
    }

    async fn transfer_ownership(
        &self,
        id: &OrganizationId,
        actor: &PrincipalId,
        new_owner: PrincipalId,
    ) -> Result<(), OrganizationError> {
        let mut orgs = self
            .by_id
            .write()
            .map_err(|e| OrganizationError::Storage(e.to_string()))?;
        let org = orgs.get_mut(id).ok_or(OrganizationError::NotFound(*id))?;
        let now = OffsetDateTime::now_utc();
        org.transfer_ownership(actor, new_owner, now)
    }

    async fn suspend(&self, id: &OrganizationId, reason: String) -> Result<(), OrganizationError> {
        let mut orgs = self
            .by_id
            .write()
            .map_err(|e| OrganizationError::Storage(e.to_string()))?;
        let org = orgs.get_mut(id).ok_or(OrganizationError::NotFound(*id))?;
        let now = OffsetDateTime::now_utc();
        org.suspend(reason, now)
    }

    async fn reactivate(&self, id: &OrganizationId) -> Result<(), OrganizationError> {
        let mut orgs = self
            .by_id
            .write()
            .map_err(|e| OrganizationError::Storage(e.to_string()))?;
        let org = orgs.get_mut(id).ok_or(OrganizationError::NotFound(*id))?;
        let now = OffsetDateTime::now_utc();
        org.reactivate(now)
    }
}
