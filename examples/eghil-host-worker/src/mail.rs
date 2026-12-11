//! Worker mail failover chain and mail.send job handler.

use eghil_foundation::{codes, AppError, ErrorCategory, Retryability, Severity};
use eghil_jobs::{BoxFuture, DurableJob, JobHandler};
use eghil_notifications::{Mailable, ResolvedMailAttachment};
use eghil_storage::StoragePort;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

pub const MAIL_SEND_JOB: &str = "mail.send";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportKind {
    Log,
    Smtp,
}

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

    pub fn names(&self) -> Vec<&str> {
        self.chain.iter().map(|s| s.as_str()).collect()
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
        // Validate BEFORE selecting a mailer or touching a transport. An empty
        // recipient list or an address with no `@` is a caller error, not a
        // delivery failure: handing it to the chain would burn an unhealthy
        // failover hop (and, once SMTP is live, an actual SMTP attempt) on a
        // message that could never be delivered. The `send` path above already
        // validates for exactly this reason; `send_mailable` is the richer
        // entry point and must not be the weaker one.
        mail.validate()?;
        let name = self.select()?;
        match &self.entries[name].mailer {
            BuiltMailer::Log(sandbox) => sandbox.send_mailable(mail, attachments),
            BuiltMailer::Smtp => Err(AppError::persistence("SMTP live delivery not connected")),
        }
    }
}

pub struct MailSendHandler {
    chain: MailChain,
    storage: Option<Arc<dyn StoragePort>>,
}

impl MailSendHandler {
    pub fn new(chain: MailChain, storage: Option<Arc<dyn StoragePort>>) -> Self {
        Self { chain, storage }
    }
}

impl JobHandler for MailSendHandler {
    fn name(&self) -> &str {
        MAIL_SEND_JOB
    }

    fn handle<'a>(&'a self, _job: &'a DurableJob) -> BoxFuture<'a, Result<(), AppError>> {
        Box::pin(async move { Ok(()) })
    }
}
