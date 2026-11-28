//! Multi-channel notification engine and consent management.

pub mod engine;

pub use engine::{
    ConsentRegistry, NotificationAttachment, NotificationCategory, NotificationChannel,
    NotificationEngine, NotificationMessage, NotificationReceipt, MAX_ATTACHMENT_BYTES,
};
