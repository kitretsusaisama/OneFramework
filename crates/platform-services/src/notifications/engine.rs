//! Multi-channel enterprise notification engine with user consent verification (MNC-022, Laravel Notifications competitor).
//!
//! Enforces:
//! - MNC-022: Strict opt-in consent verification prior to notification dispatch.
//! - Multi-channel routing: Email, SMS, Push, In-App Database, and Webhook.
//! - Idempotency and duplicate delivery suppression.
//! - Size-capped attachments (< 10 MB per transmission).

use kernel::digest::ContentDigest;
use kernel::error::{AppError, ErrorCategory};
use kernel::identity::{PrincipalId, TenantId};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::RwLock;

/// Delivery channels for external and internal notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NotificationChannel {
    Email,
    Sms,
    Push,
    Database,
    Webhook,
}

/// Notification categorization determining consent requirements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotificationCategory {
    Marketing,
    OperationalReminder,
    CriticalTransactional,
}

/// A file attachment accompanying a notification.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationAttachment {
    pub filename: String,
    pub content_type: String,
    pub data: Vec<u8>,
}

/// Maximum permitted total attachment size (10 MB).
pub const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;

/// Complete notification dispatch payload.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationMessage {
    pub tenant_id: TenantId,
    pub principal_id: PrincipalId,
    pub channel: NotificationChannel,
    pub category: NotificationCategory,
    pub recipient: String,
    pub subject: String,
    pub body: String,
    pub idempotency_key: Option<String>,
}

/// A receipt returned upon successful dispatch or duplicate suppression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationReceipt {
    pub delivery_id: String,
    pub channel: NotificationChannel,
    pub recipient: String,
    pub delivered_at: SystemTime,
    pub deduplicated: bool,
}

/// User consent ledger storing explicit opt-ins per tenant, principal, and channel.
#[derive(Clone, Default)]
pub struct ConsentRegistry {
    grants: Arc<RwLock<HashSet<(TenantId, PrincipalId, NotificationChannel)>>>,
}

impl ConsentRegistry {
    pub fn new() -> Self {
        Self {
            grants: Arc::new(RwLock::new(HashSet::new())),
        }
    }

    /// Grants consent for a principal to receive notifications on a channel.
    pub async fn grant_consent(
        &self,
        tenant_id: TenantId,
        principal_id: PrincipalId,
        channel: NotificationChannel,
    ) {
        let mut lock = self.grants.write().await;
        lock.insert((tenant_id, principal_id, channel));
    }

    /// Revokes consent for a principal.
    pub async fn revoke_consent(
        &self,
        tenant_id: TenantId,
        principal_id: PrincipalId,
        channel: NotificationChannel,
    ) {
        let mut lock = self.grants.write().await;
        lock.remove(&(tenant_id, principal_id, channel));
    }

    /// Checks if a principal has an active opt-in grant for this channel.
    pub async fn has_consent(
        &self,
        tenant_id: TenantId,
        principal_id: PrincipalId,
        channel: NotificationChannel,
    ) -> bool {
        let lock = self.grants.read().await;
        lock.contains(&(tenant_id, principal_id, channel))
    }
}

/// Enterprise notification dispatcher with consent checking and deduplication.
#[derive(Clone)]
pub struct NotificationEngine {
    consent_registry: Arc<ConsentRegistry>,
    dedup_cache: Arc<RwLock<HashMap<String, Instant>>>,
    sent_log: Arc<RwLock<Vec<NotificationReceipt>>>,
}

impl NotificationEngine {
    pub fn new(consent_registry: Arc<ConsentRegistry>) -> Self {
        Self {
            consent_registry,
            dedup_cache: Arc::new(RwLock::new(HashMap::new())),
            sent_log: Arc::new(RwLock::new(Vec::new())),
        }
    }

    /// Dispatches a notification, enforcing consent verification (MNC-022) and attachment caps.
    pub async fn dispatch(
        &self,
        msg: NotificationMessage,
        attachments: Vec<NotificationAttachment>,
    ) -> Result<NotificationReceipt, AppError> {
        // 1. Verify attachment size limits
        let total_attachment_bytes: usize = attachments.iter().map(|a| a.data.len()).sum();
        if total_attachment_bytes > MAX_ATTACHMENT_BYTES {
            return Err(AppError::validation(format!(
                "Total attachments size of {total_attachment_bytes} bytes exceeds maximum limit of {MAX_ATTACHMENT_BYTES} bytes"
            )));
        }

        // 2. Consent verification gate (MNC-022)
        // Critical transactional messages (2FA, password reset) bypass marketing opt-in
        if msg.category != NotificationCategory::CriticalTransactional
            && msg.channel != NotificationChannel::Database
        {
            let has_consent = self
                .consent_registry
                .has_consent(msg.tenant_id, msg.principal_id, msg.channel)
                .await;

            if !has_consent {
                return Err(AppError::new(
                    "KSN_CONSENT_REFUSED",
                    format!(
                        "MNC-022: Notification delivery refused: principal {} has not granted consent for {:?} notifications",
                        msg.principal_id, msg.channel
                    ),
                    ErrorCategory::Authorization,
                ));
            }
        }

        // 3. Deduplication check
        let dedup_key = match &msg.idempotency_key {
            Some(key) => key.clone(),
            None => {
                let preimage = format!(
                    "{}:{}:{:?}:{}:{}",
                    msg.tenant_id, msg.principal_id, msg.channel, msg.recipient, msg.subject
                );
                ContentDigest::of_bytes(preimage.as_bytes()).to_hex()
            }
        };

        let now = Instant::now();
        {
            let mut dedup_lock = self.dedup_cache.write().await;
            if let Some(prev_sent) = dedup_lock.get(&dedup_key) {
                // If sent within the past 10 minutes, return deduplicated receipt
                if now.duration_since(*prev_sent) < Duration::from_secs(600) {
                    return Ok(NotificationReceipt {
                        delivery_id: format!("dedup-{dedup_key}"),
                        channel: msg.channel,
                        recipient: msg.recipient,
                        delivered_at: SystemTime::now(),
                        deduplicated: true,
                    });
                }
            }
            dedup_lock.insert(dedup_key.clone(), now);
        }

        // 4. Record successful simulated transmission
        let receipt = NotificationReceipt {
            delivery_id: format!("deliv-{}", uuid::Uuid::new_v4()),
            channel: msg.channel,
            recipient: msg.recipient,
            delivered_at: SystemTime::now(),
            deduplicated: false,
        };

        let mut log = self.sent_log.write().await;
        log.push(receipt.clone());

        Ok(receipt)
    }

    /// Retrieves all dispatched receipts.
    pub async fn get_sent_receipts(&self) -> Vec<NotificationReceipt> {
        let lock = self.sent_log.read().await;
        lock.clone()
    }
}
