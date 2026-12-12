//! Row 19 (auth mail): the edge's `[mail]` failover chain behind the
//! notifications `MailPort` trait.

use eghil_foundation::{codes, AppError, ErrorCategory, Retryability, Severity};
use eghil_notifications::{MailPort, Mailable, NotifyMessage, ResolvedMailAttachment};
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportKind {
    Log,
    Smtp,
}

/// A demo mailer profile.
///
/// The SMTP fields are populated from the demo's config and surfaced by the
/// profile's own accessors; the health check reads only the transport and host,
/// so clippy reports the rest as unread. They are the documented shape of the
/// profile, so they stay.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct MailerSpec {
    pub name: String,
    pub transport: TransportKind,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub from: String,
    pub timeout_ms: u64,
}

impl MailerSpec {
    fn healthy(&self) -> bool {
        match self.transport {
            TransportKind::Log => true,
            TransportKind::Smtp => !self.host.is_empty(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedMail {
    pub to: Vec<String>,
    pub subject: String,
    pub text: Option<String>,
}

#[derive(Debug, Default)]
pub struct SmtpSandbox {
    pub mailables: Mutex<Vec<RecordedMail>>,
}

impl SmtpSandbox {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn send_mailable(
        &self,
        mail: &Mailable,
        _attachments: &[ResolvedMailAttachment],
    ) -> Result<(), AppError> {
        let recorded = RecordedMail {
            to: mail.to.clone(),
            subject: mail.subject.clone(),
            text: mail.text.clone(),
        };
        self.mailables.lock().unwrap().push(recorded);
        Ok(())
    }
}

enum BuiltMailer {
    Log(SmtpSandbox),
    Smtp,
}

struct ChainEntry {
    spec: MailerSpec,
    mailer: BuiltMailer,
}

pub struct MailChain {
    chain: Vec<String>,
    entries: BTreeMap<String, ChainEntry>,
}

impl std::fmt::Debug for MailChain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MailChain")
            .field("chain", &self.chain)
            .finish_non_exhaustive()
    }
}

impl MailChain {
    pub fn new(chain: &str, specs: Vec<MailerSpec>) -> Result<Self, AppError> {
        let names: Vec<String> = chain
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if names.is_empty() {
            return Err(AppError::validation(
                "mail: mail.default is empty (set it to a comma-separated mailer list)",
            ));
        }
        let mut declared: BTreeMap<String, MailerSpec> = BTreeMap::new();
        for spec in specs {
            declared.insert(spec.name.clone(), spec);
        }

        let mut entries: BTreeMap<String, ChainEntry> = BTreeMap::new();
        for name in &names {
            if entries.contains_key(name) {
                return Err(AppError::validation(format!(
                    "mail: mail.default repeats mailer {name:?}"
                )));
            }
            let spec = match declared.get(name) {
                Some(spec) => spec.clone(),
                None if name == "log" => MailChain::builtin_log(name),
                None => {
                    let mut known: Vec<&str> =
                        declared.keys().map(|s| s.as_str()).collect::<Vec<_>>();
                    known.push("log");
                    known.sort_unstable();
                    return Err(AppError::validation(format!(
                        "mail: unknown mailer {name:?} in mail.default (known: {})",
                        known.join(", ")
                    )));
                }
            };
            if spec.transport == TransportKind::Smtp && spec.host.is_empty() {
                return Err(AppError::validation(format!(
                    "mail: mailer {name:?} is smtp but has no host"
                )));
            }
            let mailer = match spec.transport {
                TransportKind::Log => BuiltMailer::Log(SmtpSandbox::new()),
                TransportKind::Smtp => BuiltMailer::Smtp,
            };
            entries.insert(name.clone(), ChainEntry { spec, mailer });
        }
        Ok(Self {
            chain: names,
            entries,
        })
    }

    fn builtin_log(name: &str) -> MailerSpec {
        MailerSpec {
            name: name.to_string(),
            transport: TransportKind::Log,
            host: String::new(),
            port: 0,
            username: String::new(),
            password: String::new(),
            from: String::new(),
            timeout_ms: 1000,
        }
    }

    pub fn select(&self) -> Result<&str, AppError> {
        let mut unhealthy = Vec::new();
        for name in &self.chain {
            if self.entries[name.as_str()].spec.healthy() {
                return Ok(name.as_str());
            }
            unhealthy.push(name.clone());
        }
        Err(AppError::new(
            codes::EXTERNAL,
            ErrorCategory::External,
            Severity::Medium,
            Retryability::Retryable,
            format!("all chain mailers unhealthy: {}", unhealthy.join(", ")),
        ))
    }

    pub fn send_mailable(
        &self,
        mail: &Mailable,
        attachments: &[ResolvedMailAttachment],
    ) -> Result<(), AppError> {
        let name = self.select()?;
        match &self.entries[name].mailer {
            BuiltMailer::Log(sandbox) => sandbox.send_mailable(mail, attachments),
            BuiltMailer::Smtp => Err(AppError::persistence("SMTP live delivery not connected")),
        }
    }
}

pub(crate) fn port_from(
    section: &eghil_config::MailSection,
) -> Result<Option<std::sync::Arc<dyn MailPort>>, AppError> {
    let specs = section
        .mailers
        .iter()
        .map(|(name, mailer)| MailerSpec {
            name: name.clone(),
            transport: match mailer.transport {
                eghil_config::MailerTransport::Log => TransportKind::Log,
                eghil_config::MailerTransport::Smtp => TransportKind::Smtp,
            },
            host: mailer.host.clone(),
            port: mailer.port,
            username: mailer.username.clone(),
            password: mailer.password.clone(),
            from: mailer.from.clone(),
            timeout_ms: mailer.timeout_ms,
        })
        .collect();
    let chain = MailChain::new(&section.default, specs)?;
    Ok(Some(std::sync::Arc::new(ChainMail(chain))))
}

struct ChainMail(MailChain);

impl MailPort for ChainMail {
    fn send(&self, msg: &NotifyMessage, subject: &str) -> Result<(), AppError> {
        let mail = Mailable {
            to: vec![msg.to.clone()],
            cc: vec![],
            bcc: vec![],
            from: None,
            reply_to: None,
            subject: subject.to_string(),
            text: Some(msg.template.clone()),
            html: None,
            headers: vec![],
            attachments: vec![],
        };
        mail.validate()?;
        self.0.send_mailable(&mail, &[])
    }

    fn send_mailable(
        &self,
        mail: &Mailable,
        attachments: &[ResolvedMailAttachment],
    ) -> Result<(), AppError> {
        self.0.send_mailable(mail, attachments)
    }
}

#[cfg(test)]
mod mail_chain_tests {
    use super::*;

    #[test]
    fn default_section_builds_the_builtin_log_chain() {
        let port = port_from(&eghil_config::MailSection::default())
            .expect("default [mail] builds")
            .expect("a port is wired");
        let sent = port.send(
            &NotifyMessage {
                channel: eghil_notifications::Channel::Email,
                to: "patient@clinic.test".into(),
                template: "reset token: abc123".into(),
                vars: Default::default(),
                tenant_id: None,
                locale: None,
            },
            "Reset your password",
        );
        assert!(sent.is_ok(), "{sent:?}");
    }

    #[test]
    fn an_undeclared_chain_member_refuses_boot() {
        let section = eghil_config::MailSection {
            default: "smtp".into(),
            mailers: Default::default(),
        };
        assert!(port_from(&section).is_err());
    }
}
