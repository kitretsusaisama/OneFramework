//! Marketplace publisher registration, verification, and revocation (P10.6).

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use std::time::SystemTime;
use uuid::Uuid;

/// Strongly typed publisher identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PublisherId(Uuid);

impl PublisherId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
    pub const fn from_uuid(u: Uuid) -> Self {
        Self(u)
    }
    pub fn as_uuid(&self) -> &Uuid {
        &self.0
    }
}

impl Default for PublisherId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for PublisherId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "pub_{}", self.0)
    }
}

impl FromStr for PublisherId {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let stripped = s.strip_prefix("pub_").unwrap_or(s);
        Uuid::parse_str(stripped).map(Self)
    }
}

/// Verification lifecycle of a marketplace publisher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PublisherState {
    PendingVerification,
    Verified,
    Suspended,
    Revoked,
}

impl fmt::Display for PublisherState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PendingVerification => write!(f, "PendingVerification"),
            Self::Verified => write!(f, "Verified"),
            Self::Suspended => write!(f, "Suspended"),
            Self::Revoked => write!(f, "Revoked"),
        }
    }
}

/// Immutable record of a verified or revoked publisher.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublisherRecord {
    pub publisher_id: PublisherId,
    pub name: String,
    pub verification_status: PublisherState,
    pub public_key: String,
    pub contact_email: String,
    pub registered_at: SystemTime,
    pub revoked_at: Option<SystemTime>,
    pub revocation_reason: Option<String>,
}

impl PublisherRecord {
    pub fn new(
        publisher_id: PublisherId,
        name: String,
        public_key: String,
        contact_email: String,
        registered_at: SystemTime,
    ) -> Self {
        Self {
            publisher_id,
            name,
            verification_status: PublisherState::PendingVerification,
            public_key,
            contact_email,
            registered_at,
            revoked_at: None,
            revocation_reason: None,
        }
    }

    pub fn verify(&mut self) {
        if self.verification_status != PublisherState::Revoked {
            self.verification_status = PublisherState::Verified;
        }
    }

    pub fn revoke(&mut self, reason: String, now: SystemTime) {
        self.verification_status = PublisherState::Revoked;
        self.revoked_at = Some(now);
        self.revocation_reason = Some(reason);
    }
}
