//! Organization aggregate root and lifecycle state machine.

use super::error::OrganizationError;
use kernel::identity::{OrganizationId, PrincipalId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use time::OffsetDateTime;

/// Roles assignable within an organization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum OrganizationRole {
    Owner,
    Admin,
    Member,
    Viewer,
}

/// Lifecycle states of an organization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrganizationState {
    Active,
    Suspended { reason: String, at: OffsetDateTime },
    DeletionScheduled { purge_at: OffsetDateTime },
    Purged,
}

/// Organization aggregate root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Organization {
    pub id: OrganizationId,
    pub slug: String,
    pub name: String,
    pub state: OrganizationState,
    pub primary_owner: PrincipalId,
    pub members: HashMap<PrincipalId, OrganizationRole>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

impl Organization {
    /// Creates a new active organization with a designated primary owner.
    pub fn new(
        id: OrganizationId,
        slug: String,
        name: String,
        primary_owner: PrincipalId,
        now: OffsetDateTime,
    ) -> Self {
        let mut members = HashMap::new();
        members.insert(primary_owner, OrganizationRole::Owner);

        Self {
            id,
            slug,
            name,
            state: OrganizationState::Active,
            primary_owner,
            members,
            created_at: now,
            updated_at: now,
        }
    }

    /// Returns whether the organization is currently active and accepting operations.
    pub fn is_active(&self) -> bool {
        matches!(self.state, OrganizationState::Active)
    }

    /// Checks if a principal is an owner.
    pub fn is_owner(&self, principal: &PrincipalId) -> bool {
        self.members.get(principal) == Some(&OrganizationRole::Owner)
    }

    /// Returns the number of currently assigned owners.
    pub fn owners_count(&self) -> usize {
        self.members
            .values()
            .filter(|&&role| role == OrganizationRole::Owner)
            .count()
    }

    /// Adds or updates a member role.
    pub fn set_member_role(
        &mut self,
        principal: PrincipalId,
        role: OrganizationRole,
        now: OffsetDateTime,
    ) -> Result<(), OrganizationError> {
        if !self.is_active() {
            return Err(OrganizationError::Suspended(
                self.id,
                "Cannot mutate members of an inactive organization".into(),
            ));
        }

        // If demoting an owner, ensure at least one other owner remains
        if let Some(OrganizationRole::Owner) = self.members.get(&principal) {
            if role != OrganizationRole::Owner && self.owners_count() <= 1 {
                return Err(OrganizationError::LastOwnerRemovalDenied(self.id));
            }
        }

        self.members.insert(principal, role);
        self.updated_at = now;
        Ok(())
    }

    /// Removes a member from the organization, failing closed if removing the last owner.
    pub fn remove_member(
        &mut self,
        principal: &PrincipalId,
        now: OffsetDateTime,
    ) -> Result<(), OrganizationError> {
        if !self.is_active() {
            return Err(OrganizationError::Suspended(
                self.id,
                "Cannot mutate members of an inactive organization".into(),
            ));
        }

        if let Some(role) = self.members.get(principal) {
            if *role == OrganizationRole::Owner && self.owners_count() <= 1 {
                return Err(OrganizationError::LastOwnerRemovalDenied(self.id));
            }
            self.members.remove(principal);
            self.updated_at = now;
            Ok(())
        } else {
            Err(OrganizationError::MemberNotFound(*principal, self.id))
        }
    }

    /// Transfers primary ownership to an existing or new member.
    pub fn transfer_ownership(
        &mut self,
        actor: &PrincipalId,
        new_owner: PrincipalId,
        now: OffsetDateTime,
    ) -> Result<(), OrganizationError> {
        if !self.is_active() {
            return Err(OrganizationError::Suspended(
                self.id,
                "Cannot transfer ownership of an inactive organization".into(),
            ));
        }

        // Only the current primary owner or an owner can transfer ownership
        if !self.is_owner(actor) {
            return Err(OrganizationError::UnauthorizedOwnerTransfer(
                *actor, self.id,
            ));
        }

        self.members.insert(new_owner, OrganizationRole::Owner);
        self.primary_owner = new_owner;
        self.updated_at = now;
        Ok(())
    }

    /// Suspends the organization, freezing operational mutations.
    pub fn suspend(
        &mut self,
        reason: String,
        now: OffsetDateTime,
    ) -> Result<(), OrganizationError> {
        match self.state {
            OrganizationState::Active => {
                self.state = OrganizationState::Suspended { reason, at: now };
                self.updated_at = now;
                Ok(())
            }
            OrganizationState::Suspended { .. } => Err(OrganizationError::InvalidStateTransition(
                "Organization is already suspended".into(),
            )),
            OrganizationState::DeletionScheduled { .. } | OrganizationState::Purged => {
                Err(OrganizationError::InvalidStateTransition(
                    "Cannot suspend an organization scheduled for deletion or purged".into(),
                ))
            }
        }
    }

    /// Reactivates a suspended organization.
    pub fn reactivate(&mut self, now: OffsetDateTime) -> Result<(), OrganizationError> {
        match self.state {
            OrganizationState::Suspended { .. } => {
                self.state = OrganizationState::Active;
                self.updated_at = now;
                Ok(())
            }
            OrganizationState::Active => Err(OrganizationError::InvalidStateTransition(
                "Organization is already active".into(),
            )),
            OrganizationState::DeletionScheduled { .. } | OrganizationState::Purged => {
                Err(OrganizationError::InvalidStateTransition(
                    "Cannot reactivate an organization scheduled for deletion or purged".into(),
                ))
            }
        }
    }

    /// Schedules deletion with an immutable retention window.
    pub fn schedule_deletion(
        &mut self,
        purge_at: OffsetDateTime,
        now: OffsetDateTime,
    ) -> Result<(), OrganizationError> {
        if purge_at <= now {
            return Err(OrganizationError::InvalidStateTransition(
                "Deletion purge time must be in the future".into(),
            ));
        }
        match self.state {
            OrganizationState::Active | OrganizationState::Suspended { .. } => {
                self.state = OrganizationState::DeletionScheduled { purge_at };
                self.updated_at = now;
                Ok(())
            }
            OrganizationState::DeletionScheduled { .. } => Err(
                OrganizationError::InvalidStateTransition("Deletion is already scheduled".into()),
            ),
            OrganizationState::Purged => Err(OrganizationError::InvalidStateTransition(
                "Organization is already purged".into(),
            )),
        }
    }
}
