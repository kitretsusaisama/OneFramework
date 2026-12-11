//! Producer notification definitions for the Orders domain events. The guest
//! dispatches these through the routing channels (mail/SMS/push/database) via
//! `eghil_module_sdk::record_notification`; the host registers the defs so the
//! notification hub can render them. `type_key` matches the domain event name.
//!
//! Mail/SMS text resolves a `notifications.*` catalog key (interpolated by the
//! hub from the payload scalars); `template()` stays `None` until a view file
//! ships, so mail is text-only rather than failing closed on a missing view.
//! The database payload carries order scalars only — never the customer email
//! (minimum necessary: the recipient is resolved by the hub, not embedded here).

use eghil_notifications::{Mailable, NotificationDef};
use serde_json::{json, Value};

fn text_mailable(key: &str) -> Mailable {
    Mailable {
        to: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
        from: None,
        reply_to: None,
        subject: key.into(),
        text: Some(key.into()),
        html: None,
        headers: Vec::new(),
        attachments: Vec::new(),
    }
}

/// `order.placed` — raised when a draft order is placed.
#[derive(Debug, Clone)]
pub struct OrderPlacedNotification {
    pub order_id: String,
    pub total_amount: i64,
    pub currency: String,
    pub locale: Option<String>,
}

impl NotificationDef for OrderPlacedNotification {
    fn type_key(&self) -> &str {
        "order.placed"
    }
    fn to_mail(&self) -> Mailable {
        text_mailable("notifications.order_placed")
    }
    fn to_sms(&self) -> String {
        "notifications.order_placed".into()
    }
    fn to_push(&self) -> Value {
        json!({})
    }
    fn to_database(&self) -> Value {
        json!({
            "order_id": self.order_id,
            "total_amount": self.total_amount,
            "currency": self.currency,
            "locale": self.locale,
        })
    }
    fn template(&self) -> Option<String> {
        None
    }
}

/// `order.paid` — raised when a placed order is paid.
#[derive(Debug, Clone)]
pub struct OrderPaidNotification {
    pub order_id: String,
    pub total_amount: i64,
    pub currency: String,
    pub locale: Option<String>,
}

impl NotificationDef for OrderPaidNotification {
    fn type_key(&self) -> &str {
        "order.paid"
    }
    fn to_mail(&self) -> Mailable {
        text_mailable("notifications.order_paid")
    }
    fn to_sms(&self) -> String {
        "notifications.order_paid".into()
    }
    fn to_push(&self) -> Value {
        json!({})
    }
    fn to_database(&self) -> Value {
        json!({
            "order_id": self.order_id,
            "total_amount": self.total_amount,
            "currency": self.currency,
            "locale": self.locale,
        })
    }
    fn template(&self) -> Option<String> {
        None
    }
}

/// `invoice.issued` — raised when a paid order is invoiced.
#[derive(Debug, Clone)]
pub struct InvoiceIssuedNotification {
    pub order_id: String,
    pub invoice_id: String,
    pub total_amount: i64,
    pub currency: String,
    pub locale: Option<String>,
}

impl NotificationDef for InvoiceIssuedNotification {
    fn type_key(&self) -> &str {
        "invoice.issued"
    }
    fn to_mail(&self) -> Mailable {
        text_mailable("notifications.invoice_issued")
    }
    fn to_sms(&self) -> String {
        "notifications.invoice_issued".into()
    }
    fn to_push(&self) -> Value {
        json!({})
    }
    fn to_database(&self) -> Value {
        json!({
            "order_id": self.order_id,
            "invoice_id": self.invoice_id,
            "total_amount": self.total_amount,
            "currency": self.currency,
            "locale": self.locale,
        })
    }
    fn template(&self) -> Option<String> {
        None
    }
}
