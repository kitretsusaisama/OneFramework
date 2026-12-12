//! The activation journal (ADR 0028 §6).
//!
//! One append-only JSONL file is the crash record for the serving process. The
//! events are the boundaries a kill can land on, so recovery is a lookup rather
//! than a guess:
//!
//! | Last durable event | What boot does |
//! |---|---|
//! | nothing | boot publishes its own generation and records it |
//! | `prepared` | the candidate was never published; the intent is discarded |
//! | `activated` | the boot generation must match it, or boot is refused |
//! | `converged` | as `activated`, and the rollout starts already converged |
//! | `rejected` | no effect on recovery — evidence only |
//! | `epoch_raised` | raises the durable epoch; never a generation expectation |
//!
//! A `prepared` record is *never* replayed into serving state: publishing from a
//! journal entry would let a half-prepared candidate reach traffic, which is the
//! failure `RUN-004` is written to catch.

use std::collections::HashMap;
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use eghil_runtime_data_plane::{Generation, SnapshotHash};
use serde::{Deserialize, Serialize};

use crate::candidate::ControlEpoch;

/// Where the journal lives, relative to the application root — the same
/// `storage/framework/` directory the route cache, plan pin and module pins
/// occupy.
pub const ACTIVATION_JOURNAL_PATH: &str = "storage/framework/activation-journal.jsonl";

/// The one record encoding this reader understands.
pub const JOURNAL_SCHEMA: &str = "eghil.activation-journal/1";
/// Bound memory use and recovery time when reading a damaged or unexpectedly
/// large journal. Long-lived deployments must checkpoint/rotate before this
/// safety ceiling; silently truncating a valid history is never permitted.
pub const MAX_JOURNAL_BYTES: u64 = 256 * 1024 * 1024;

/// What happened to a candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalEvent {
    /// Validated, epoch-checked and approved; nothing published.
    Prepared,
    /// The generation became active in this process.
    Activated,
    /// Readiness passed for the active generation (G4 acknowledgement).
    Converged,
    /// Refused; the active generation did not change.
    Rejected,
    /// The operator raised the control epoch; serving state did not change.
    /// This is what makes an epoch freeze survive a restart, and it never
    /// becomes a generation expectation.
    EpochRaised,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalError {
    Io(String),
    /// A complete line that is not a valid record. Refusing rather than skipping
    /// is deliberate: a journal that cannot be read is a journal that cannot be
    /// trusted, and boot must not serve state it cannot account for.
    Corrupt {
        line: usize,
        detail: String,
    },
    TooLarge {
        bytes: u64,
        maximum: u64,
    },
}

impl fmt::Display for JournalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JournalError::Io(detail) => write!(f, "activation journal unavailable: {detail}"),
            JournalError::Corrupt { line, detail } => {
                write!(f, "activation journal line {line} is invalid: {detail}")
            }
            JournalError::TooLarge { bytes, maximum } => write!(
                f, "activation journal is {bytes} bytes, exceeding the {maximum}-byte safety limit; checkpoint/rotate it under an operator-approved procedure"
            ),
        }
    }
}

impl std::error::Error for JournalError {}

impl From<std::io::Error> for JournalError {
    fn from(error: std::io::Error) -> Self {
        JournalError::Io(error.to_string())
    }
}

/// One journal line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JournalRecord {
    pub schema: String,
    pub event: JournalEvent,
    pub epoch: ControlEpoch,
    pub generation: Generation,
    /// Hex digest, validated on read rather than trusted on parse.
    pub hash: String,
}

impl JournalRecord {
    pub fn new(
        event: JournalEvent,
        epoch: ControlEpoch,
        generation: Generation,
        hash: &SnapshotHash,
    ) -> Self {
        Self {
            schema: JOURNAL_SCHEMA.to_string(),
            event,
            epoch,
            generation,
            hash: hash.as_hex().to_string(),
        }
    }

    pub fn validate(&self) -> Result<SnapshotHash, JournalError> {
        if self.schema != JOURNAL_SCHEMA {
            return Err(JournalError::Corrupt {
                line: 0,
                detail: format!("unsupported record schema {:?}", self.schema),
            });
        }
        if self.generation == Generation::ZERO {
            return Err(JournalError::Corrupt {
                line: 0,
                detail:
                    "generation zero is an unpublished placeholder and cannot appear in the journal"
                        .to_string(),
            });
        }
        SnapshotHash::parse(&self.hash).map_err(|error| JournalError::Corrupt {
            line: 0,
            detail: error.to_string(),
        })
    }
}

/// The journal as read, plus any torn final line the writer never terminated.
#[derive(Debug, Clone)]
pub struct JournalLog {
    pub records: Vec<JournalRecord>,
    /// A half-written last line is a crash artifact, not corruption: the record
    /// it would have been never became durable, so it is dropped and reported.
    pub discarded_tail: Option<String>,
}

impl JournalLog {
    /// The durable fencing floor. Rejected candidates are deliberately excluded:
    /// a stale or unapproved request may carry an arbitrary epoch, but it must
    /// never raise the operator's durable epoch merely by being refused.
    pub fn durable_epoch(&self) -> Option<ControlEpoch> {
        self.records
            .iter()
            .filter(|record| {
                matches!(
                    record.event,
                    JournalEvent::Activated | JournalEvent::EpochRaised
                )
            })
            .map(|record| record.epoch)
            .max()
    }

    /// The generation boot must match, if the journal has one.
    pub fn expected(&self) -> Option<&JournalRecord> {
        self.records
            .iter()
            .rev()
            .find(|record| record.event == JournalEvent::Activated)
    }

    /// Whether a `converged` record acknowledges `expected`'s generation and
    /// digest — i.e. the rollout was already acknowledged before the crash.
    pub fn acknowledges(&self, record: &JournalRecord) -> bool {
        let expected_at = self
            .records
            .iter()
            .rposition(|entry| entry == record)
            .unwrap_or(usize::MAX);
        self.records.iter().enumerate().any(|(index, entry)| {
            index > expected_at
                && entry.event == JournalEvent::Converged
                && entry.generation == record.generation
                && entry.hash == record.hash
                && entry.epoch == record.epoch
        })
    }

    /// The single prepared intent that has no matching activated/rejected
    /// acknowledgement. More than one unresolved intent is journal corruption:
    /// a writer advanced while an earlier commit outcome was still uncertain.
    pub fn unresolved_prepared(&self) -> Result<Option<&JournalRecord>, JournalError> {
        let mut unresolved = None;
        for (index, record) in self.records.iter().enumerate() {
            if record.event != JournalEvent::Prepared {
                continue;
            }
            let completed = self.records[index + 1..].iter().any(|later| {
                later.generation == record.generation
                    && later.hash == record.hash
                    && later.epoch == record.epoch
                    && matches!(
                        later.event,
                        JournalEvent::Activated | JournalEvent::Rejected
                    )
            });
            if !completed {
                if unresolved.is_some() {
                    return Err(JournalError::Corrupt {
                        line: index + 1,
                        detail: "multiple unresolved prepared activation intents".to_string(),
                    });
                }
                unresolved = Some(record);
            }
        }
        Ok(unresolved)
    }
}

#[derive(Debug, Clone)]
struct ActiveJournalGeneration {
    generation: Generation,
    hash: String,
    epoch: ControlEpoch,
}

#[derive(Debug, Clone)]
struct PendingJournalGeneration {
    generation: Generation,
    hash: String,
    epoch: ControlEpoch,
}

/// Validates the journal as an executable state machine, not merely a sequence
/// of individually well-formed JSON records. This prevents a syntactically valid
/// but impossible `activated` record from becoming the next boot authority.
#[derive(Debug, Default)]
struct JournalMachine {
    active: Option<ActiveJournalGeneration>,
    pending: Option<PendingJournalGeneration>,
    maximum_epoch: Option<ControlEpoch>,
    active_ready: bool,
}

impl JournalMachine {
    fn corrupt(line: usize, detail: impl Into<String>) -> JournalError {
        JournalError::Corrupt {
            line,
            detail: detail.into(),
        }
    }

    fn apply(&mut self, record: &JournalRecord, line: usize) -> Result<(), JournalError> {
        match record.event {
            JournalEvent::Activated => {
                if self.active.is_none() && self.pending.is_none() && line == 1 {
                    // The first record is the cold-boot activation. All later
                    // activations must consume an exact prepared intent.
                    self.active = Some(ActiveJournalGeneration {
                        generation: record.generation,
                        hash: record.hash.clone(),
                        epoch: record.epoch,
                    });
                    self.maximum_epoch = Some(record.epoch);
                    self.active_ready = false;
                    return Ok(());
                }
                let Some(pending) = self.pending.as_ref() else {
                    return Err(Self::corrupt(
                        line,
                        "activated record has no matching prepared intent",
                    ));
                };
                if pending.generation != record.generation
                    || pending.hash != record.hash
                    || pending.epoch != record.epoch
                {
                    return Err(Self::corrupt(
                        line,
                        "activated record does not match the exact prepared generation/hash/epoch",
                    ));
                }
                if self
                    .active
                    .as_ref()
                    .is_some_and(|active| record.generation <= active.generation)
                {
                    return Err(Self::corrupt(
                        line,
                        "activated generation sequence is not strictly increasing",
                    ));
                }
                self.active = Some(ActiveJournalGeneration {
                    generation: record.generation,
                    hash: record.hash.clone(),
                    epoch: record.epoch,
                });
                self.maximum_epoch = Some(
                    self.maximum_epoch
                        .map_or(record.epoch, |epoch| epoch.max(record.epoch)),
                );
                self.pending = None;
                self.active_ready = false;
            }
            JournalEvent::Prepared => {
                let Some(active) = self.active.as_ref() else {
                    return Err(Self::corrupt(
                        line,
                        "prepared record appears before the cold-boot activation",
                    ));
                };
                if !self.active_ready {
                    return Err(Self::corrupt(
                        line,
                        "a new candidate was prepared before the active generation converged",
                    ));
                }
                if self.pending.is_some() {
                    return Err(Self::corrupt(
                        line,
                        "a second prepared intent appeared before the first was completed",
                    ));
                }
                if record.generation <= active.generation {
                    return Err(Self::corrupt(
                        line,
                        "prepared generation sequence must exceed the active generation",
                    ));
                }
                if self.maximum_epoch != Some(record.epoch) {
                    return Err(Self::corrupt(
                        line,
                        "prepared record epoch does not equal the durable fencing epoch",
                    ));
                }
                self.pending = Some(PendingJournalGeneration {
                    generation: record.generation,
                    hash: record.hash.clone(),
                    epoch: record.epoch,
                });
            }
            JournalEvent::Converged => {
                let Some(active) = self.active.as_ref() else {
                    return Err(Self::corrupt(
                        line,
                        "converged record appears before activation",
                    ));
                };
                if self.pending.is_some() {
                    return Err(Self::corrupt(
                        line,
                        "convergence cannot be acknowledged while a candidate intent is pending",
                    ));
                }
                if self.active_ready {
                    return Err(Self::corrupt(line, "duplicate convergence acknowledgement"));
                }
                if active.generation != record.generation
                    || active.hash != record.hash
                    || active.epoch != record.epoch
                {
                    return Err(Self::corrupt(line, "converged record does not match the active generation/hash/activation epoch"));
                }
                self.active_ready = true;
            }
            JournalEvent::Rejected => {
                if let Some(pending) = self.pending.as_ref() {
                    if pending.generation != record.generation
                        || pending.hash != record.hash
                        || pending.epoch != record.epoch
                    {
                        return Err(Self::corrupt(
                            line,
                            "rejected record does not match the pending generation/hash/epoch",
                        ));
                    }
                    self.pending = None;
                } else if !self.active_ready {
                    return Err(Self::corrupt(
                        line,
                        "a candidate was rejected while the active generation was not converged",
                    ));
                }
                // Rejections before Prepared are valid evidence for stale-epoch
                // or unapproved candidates. They never change the active epoch.
            }
            JournalEvent::EpochRaised => {
                let Some(active) = self.active.as_ref() else {
                    return Err(Self::corrupt(
                        line,
                        "epoch raised before cold-boot activation",
                    ));
                };
                if !self.active_ready || self.pending.is_some() {
                    return Err(Self::corrupt(line, "epoch cannot be raised while readiness or candidate activation is unresolved"));
                }
                if active.generation != record.generation || active.hash != record.hash {
                    return Err(Self::corrupt(
                        line,
                        "epoch-raised record must reference the current active generation/hash",
                    ));
                }
                if self
                    .maximum_epoch
                    .is_some_and(|epoch| record.epoch <= epoch)
                {
                    return Err(Self::corrupt(line, "fencing epoch must increase strictly"));
                }
                self.maximum_epoch = Some(record.epoch);
            }
        }
        Ok(())
    }
}

impl JournalLog {
    fn validate_state_machine(&self) -> Result<(), JournalError> {
        let mut machine = JournalMachine::default();
        for (index, record) in self.records.iter().enumerate() {
            machine.apply(record, index + 1)?;
        }
        Ok(())
    }

    fn validate_next(&self, record: &JournalRecord) -> Result<(), JournalError> {
        let mut machine = JournalMachine::default();
        for (index, existing) in self.records.iter().enumerate() {
            machine.apply(existing, index + 1)?;
        }
        machine.apply(record, self.records.len() + 1)
    }
}

/// The append-only file itself.
#[derive(Debug, Clone)]
pub struct Journal {
    path: PathBuf,
}

// Journal handles for the same normalized path serialize threads in this process.
// A stable sidecar file is additionally locked through the OS so independent
// processes on the same host cannot interleave repair/read/append operations.
// This is not distributed fencing: multi-host deployments still require one
// leader backed by a transactional database/CAS authority.
static JOURNAL_LOCKS: OnceLock<Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>> = OnceLock::new();

fn normalize_journal_path(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    normalized.push(component.as_os_str());
                }
            }
            Component::Normal(value) => normalized.push(value),
        }
    }

    // Resolve existing file aliases first, then resolve the nearest existing
    // ancestor for paths whose parent directories have not been created yet.
    // This closes symlink aliases even for the create-first-file race.
    if let Ok(canonical_file) = normalized.canonicalize() {
        return canonical_file;
    }
    if let (Some(parent), Some(file_name)) = (normalized.parent(), normalized.file_name()) {
        let mut ancestor = parent.to_path_buf();
        let mut missing_suffix = Vec::new();
        while !ancestor.exists() {
            let Some(component) = ancestor.file_name() else {
                break;
            };
            missing_suffix.push(component.to_os_string());
            if !ancestor.pop() {
                break;
            }
        }
        if let Ok(mut canonical_parent) = ancestor.canonicalize() {
            for component in missing_suffix.iter().rev() {
                canonical_parent.push(component);
            }
            return canonical_parent.join(file_name);
        }
    }
    normalized
}

fn path_lock(path: &Path) -> Arc<Mutex<()>> {
    let normalized = normalize_journal_path(path);
    let locks = JOURNAL_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut locks = locks.lock().unwrap();
    if let Some(existing) = locks.get(&normalized).and_then(Weak::upgrade) {
        return existing;
    }
    // Periodically discard dead weak entries; otherwise an application that
    // creates many one-off roots leaks one global mutex entry per journal path.
    if locks.len() > 256 {
        locks.retain(|_, weak| weak.strong_count() > 0);
    }
    let lock = Arc::new(Mutex::new(()));
    locks.insert(normalized, Arc::downgrade(&lock));
    lock
}

/// OS-backed exclusive journal lock. The lock is held by keeping the file open;
/// the operating system releases it if the process exits or crashes. The sidecar
/// is intentionally separate from the journal inode because append/repair can
/// truncate and rewrite the journal file itself.
struct InterprocessJournalLock {
    _file: File,
}

fn interprocess_lock_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".lock");
    PathBuf::from(name)
}

fn acquire_interprocess_lock(path: &Path) -> Result<InterprocessJournalLock, JournalError> {
    let lock_path = interprocess_lock_path(path);
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)?;
    // File::lock is an OS advisory lock (flock/LockFileEx on supported targets).
    // Failure is fatal: silently falling back to only a process-local mutex would
    // reintroduce concurrent journal writers and torn recovery state.
    file.lock()?;
    Ok(InterprocessJournalLock { _file: file })
}

fn parse_complete_records(bytes: &[u8]) -> Result<JournalLog, JournalError> {
    let last_newline = bytes
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map(|index| index + 1)
        .unwrap_or(0);
    let complete = &bytes[..last_newline];
    let mut records = Vec::new();
    for (index, raw) in complete.split(|byte| *byte == b'\n').enumerate() {
        if raw.is_empty() || raw.iter().all(|byte| byte.is_ascii_whitespace()) {
            continue;
        }
        let line = std::str::from_utf8(raw).map_err(|error| JournalError::Corrupt {
            line: index + 1,
            detail: format!("journal line is not UTF-8: {error}"),
        })?;
        let record: JournalRecord =
            serde_json::from_str(line).map_err(|error| JournalError::Corrupt {
                line: index + 1,
                detail: error.to_string(),
            })?;
        record.validate().map_err(|error| match error {
            JournalError::Corrupt { detail, .. } => JournalError::Corrupt {
                line: index + 1,
                detail,
            },
            other => JournalError::Corrupt {
                line: index + 1,
                detail: other.to_string(),
            },
        })?;
        records.push(record);
    }
    let discarded_tail = if last_newline < bytes.len() {
        Some(String::from_utf8_lossy(&bytes[last_newline..]).into_owned())
    } else {
        None
    };
    Ok(JournalLog {
        records,
        discarded_tail,
    })
}

impl Journal {
    /// The journal of one application root.
    pub fn under(root: &Path) -> Self {
        Self {
            path: root.join(ACTIVATION_JOURNAL_PATH),
        }
    }

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Read every durable record. An absent journal is an empty journal: first
    /// boot has nothing to reconcile, and that is not an error.
    pub fn read(&self) -> Result<JournalLog, JournalError> {
        let lock = path_lock(&self.path);
        let _guard = lock.lock().unwrap();
        let _interprocess = acquire_interprocess_lock(&self.path)?;
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(JournalLog {
                    records: Vec::new(),
                    discarded_tail: None,
                })
            }
            Err(error) => return Err(error.into()),
        };
        let initial_len = file.metadata()?.len();
        if initial_len > MAX_JOURNAL_BYTES {
            return Err(JournalError::TooLarge {
                bytes: initial_len,
                maximum: MAX_JOURNAL_BYTES,
            });
        }
        // Bound the actual read as well as the metadata check. The latter alone
        // is vulnerable to an uncooperative writer growing the file between
        // metadata() and read(), turning recovery into an unbounded allocation.
        let mut bytes = Vec::with_capacity(initial_len as usize);
        std::io::Read::by_ref(&mut file)
            .take(MAX_JOURNAL_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_JOURNAL_BYTES {
            return Err(JournalError::TooLarge {
                bytes: bytes.len() as u64,
                maximum: MAX_JOURNAL_BYTES,
            });
        }
        let log = parse_complete_records(&bytes)?;
        log.validate_state_machine()?;
        Ok(log)
    }

    /// Append one complete JSONL record. Before append, validate the committed
    /// prefix and discard any unterminated tail left by a crash. The newline is
    /// the record commit delimiter; even a syntactically complete JSON object
    /// without that delimiter is treated as an uncertain, uncommitted tail.
    pub fn append(&self, record: &JournalRecord) -> Result<(), JournalError> {
        record.validate().map(|_| ())?;
        let lock = path_lock(&self.path);
        let _guard = lock.lock().unwrap();
        let _interprocess = acquire_interprocess_lock(&self.path)?;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec(record).map_err(|error| JournalError::Corrupt {
            line: 0,
            detail: error.to_string(),
        })?;

        // Append in place: `truncate(false)` is explicit so an existing journal
        // is never silently emptied when it is re-opened for appending.
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&self.path)?;
        let existing_len = file.metadata()?.len();
        if existing_len > MAX_JOURNAL_BYTES {
            return Err(JournalError::TooLarge {
                bytes: existing_len,
                maximum: MAX_JOURNAL_BYTES,
            });
        }
        let mut existing = Vec::with_capacity(existing_len as usize);
        std::io::Read::by_ref(&mut file)
            .take(MAX_JOURNAL_BYTES + 1)
            .read_to_end(&mut existing)?;
        if existing.len() as u64 > MAX_JOURNAL_BYTES {
            return Err(JournalError::TooLarge {
                bytes: existing.len() as u64,
                maximum: MAX_JOURNAL_BYTES,
            });
        }
        let log = parse_complete_records(&existing)?;
        log.validate_next(record)?;
        let committed_len = existing
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map(|index| index + 1)
            .unwrap_or(0) as u64;

        if log.discarded_tail.is_some() {
            file.set_len(committed_len)?;
            file.seek(SeekFrom::Start(committed_len))?;
            file.sync_all()?;
        } else {
            file.seek(SeekFrom::End(0))?;
        }

        // One contiguous record buffer avoids splitting JSON bytes and the
        // commit delimiter into separate writes.
        let mut line = bytes;
        line.push(b'\n');
        file.write_all(&line)?;
        file.flush()?;
        file.sync_all()?;

        #[cfg(unix)]
        if let Some(parent) = self.path.parent() {
            File::open(parent)?.sync_all()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(event: JournalEvent, generation: u64) -> JournalRecord {
        JournalRecord::new(
            event,
            ControlEpoch::FIRST,
            Generation::new(generation),
            &SnapshotHash::parse(&format!("{:0>2x}", generation).repeat(32)).expect("digest"),
        )
    }

    fn temp_journal(name: &str) -> Journal {
        let dir = std::env::temp_dir().join(format!("eghil-activation-journal-{name}"));
        // A previous run's file would otherwise read as this run's evidence.
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).expect("temp dir");
        Journal::at(dir.join("journal.jsonl"))
    }

    fn cleanup(journal: &Journal) {
        std::fs::remove_dir_all(journal.path().parent().expect("parent")).ok();
    }

    #[test]
    fn oversized_journal_fails_closed_before_unbounded_read() {
        let journal = temp_journal("oversized");
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(journal.path())
            .unwrap();
        file.set_len(MAX_JOURNAL_BYTES + 1).unwrap();
        drop(file);
        assert!(matches!(journal.read(), Err(JournalError::TooLarge { .. })));
        cleanup(&journal);
    }

    #[test]
    fn journal_uses_a_stable_os_lock_sidecar() {
        let journal = temp_journal("os-lock-sidecar");
        journal
            .append(&record(JournalEvent::Activated, 1))
            .expect("append under OS lock");
        let lock_path = interprocess_lock_path(journal.path());
        assert!(lock_path.is_file(), "the stable sidecar lock must exist");
        let held = acquire_interprocess_lock(journal.path()).expect("acquire process lock");
        let contender = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        assert!(
            contender.try_lock().is_err(),
            "a second file description must not enter while the lock is held"
        );
        drop(held);
        contender
            .try_lock()
            .expect("lock is released when the owning file handle drops");
        drop(contender);
        let log = journal.read().expect("read under OS lock");
        assert_eq!(log.expected().unwrap().generation, Generation::new(1));
        cleanup(&journal);
        std::fs::remove_file(lock_path).ok();
    }

    #[test]
    fn an_absent_journal_is_empty_not_broken() {
        let journal = Journal::at(
            std::env::temp_dir()
                .join("eghil-activation-journal-absent")
                .join("nope.jsonl"),
        );
        let log = journal.read().expect("absent journal reads empty");
        assert!(log.records.is_empty());
        assert!(log.discarded_tail.is_none());
        assert!(log.expected().is_none());
    }

    #[test]
    fn records_round_trip_and_survive_an_append() {
        let journal = temp_journal("round-trip");
        journal
            .append(&record(JournalEvent::Activated, 1))
            .expect("cold boot");
        journal
            .append(&record(JournalEvent::Converged, 1))
            .expect("ready");
        journal
            .append(&record(JournalEvent::Prepared, 2))
            .expect("prepare 2");
        journal
            .append(&record(JournalEvent::Activated, 2))
            .expect("activate 2");
        journal
            .append(&record(JournalEvent::Converged, 2))
            .expect("ready 2");
        journal
            .append(&record(JournalEvent::Prepared, 3))
            .expect("prepare 3");
        journal
            .append(&record(JournalEvent::Activated, 3))
            .expect("activate 3");
        let log = journal.read().expect("read");
        assert_eq!(log.records.len(), 7);
        assert_eq!(
            log.expected().expect("expected").generation,
            Generation::new(3)
        );
        cleanup(&journal);
    }

    #[test]
    fn a_torn_final_line_is_dropped_and_reported() {
        let journal = temp_journal("torn-tail");
        journal
            .append(&record(JournalEvent::Activated, 4))
            .expect("cold boot");
        journal
            .append(&record(JournalEvent::Converged, 4))
            .expect("ready");
        journal
            .append(&record(JournalEvent::Prepared, 5))
            .expect("prepared");
        std::fs::OpenOptions::new()
            .append(true)
            .open(journal.path())
            .and_then(|mut file| file.write_all(br#"{"schema":"eghil.activation-journal/1","e"#))
            .expect("torn write");

        let log = journal.read().expect("torn tail is a crash artifact");
        assert_eq!(log.records.len(), 3);
        let tail = log.discarded_tail.expect("the partial line is reported");
        assert!(tail.contains("activation-journal"), "{tail}");

        journal
            .append(&record(JournalEvent::Activated, 5))
            .expect("append repairs torn tail before writing");
        let repaired = journal.read().expect("repaired journal reads");
        assert!(repaired.discarded_tail.is_none());
        assert_eq!(repaired.records.len(), 4);
        assert_eq!(repaired.expected().unwrap().generation, Generation::new(5));
        cleanup(&journal);
    }

    #[test]
    fn a_valid_json_object_without_newline_is_not_a_committed_record() {
        let journal = temp_journal("unterminated-valid-json");
        let raw = serde_json::to_vec(&record(JournalEvent::Activated, 8)).unwrap();
        std::fs::write(journal.path(), raw).expect("write incomplete record delimiter");
        let log = journal.read().expect("tail remains recoverable");
        assert!(log.records.is_empty());
        assert!(log.discarded_tail.is_some());
        journal
            .append(&record(JournalEvent::Activated, 9))
            .expect("repair and append");
        let log = journal.read().expect("valid append");
        assert_eq!(log.records.len(), 1);
        assert_eq!(log.expected().unwrap().generation, Generation::new(9));
        cleanup(&journal);
    }

    #[test]
    fn convergence_acknowledgement_is_bound_to_the_activation_epoch() {
        let journal = temp_journal("convergence-epoch-binding");
        let activated = JournalRecord::new(
            JournalEvent::Activated,
            ControlEpoch::FIRST,
            Generation::new(7),
            &SnapshotHash::parse(&"77".repeat(32)).unwrap(),
        );
        let wrong_epoch_ack = JournalRecord::new(
            JournalEvent::Converged,
            ControlEpoch::new(2),
            Generation::new(7),
            &SnapshotHash::parse(&"77".repeat(32)).unwrap(),
        );
        journal.append(&activated).unwrap();
        let ready = JournalRecord::new(
            JournalEvent::Converged,
            ControlEpoch::FIRST,
            Generation::new(7),
            &SnapshotHash::parse(&"77".repeat(32)).unwrap(),
        );
        journal.append(&ready).unwrap();
        journal
            .append(&JournalRecord::new(
                JournalEvent::EpochRaised,
                ControlEpoch::new(2),
                Generation::new(7),
                &SnapshotHash::parse(&"77".repeat(32)).unwrap(),
            ))
            .unwrap();
        assert!(
            matches!(
                journal.append(&wrong_epoch_ack),
                Err(JournalError::Corrupt { .. })
            ),
            "a new epoch cannot acknowledge an earlier activation token"
        );
        let log = journal.read().unwrap();
        assert!(
            log.acknowledges(&activated),
            "the original activation remains acknowledged at its own epoch"
        );
        cleanup(&journal);
    }

    #[test]
    fn a_prepared_record_is_not_completed_by_a_rejection_from_another_epoch() {
        let journal = temp_journal("prepared-epoch-binding");
        let prepared = JournalRecord::new(
            JournalEvent::Prepared,
            ControlEpoch::FIRST,
            Generation::new(8),
            &SnapshotHash::parse(&"88".repeat(32)).unwrap(),
        );
        let wrong_epoch_rejection = JournalRecord::new(
            JournalEvent::Rejected,
            ControlEpoch::new(2),
            Generation::new(8),
            &SnapshotHash::parse(&"88".repeat(32)).unwrap(),
        );
        journal.append(&record(JournalEvent::Activated, 7)).unwrap();
        journal.append(&record(JournalEvent::Converged, 7)).unwrap();
        journal.append(&prepared).unwrap();
        assert!(
            matches!(
                journal.append(&wrong_epoch_rejection),
                Err(JournalError::Corrupt { .. })
            ),
            "a rejection for a different epoch must not consume the pending intent"
        );
        let log = journal.read().unwrap();
        assert_eq!(log.unresolved_prepared().unwrap(), Some(&log.records[2]));
        cleanup(&journal);
    }

    #[test]
    fn rejected_future_epoch_does_not_raise_the_durable_fencing_floor() {
        let journal = temp_journal("rejected-future-epoch");
        journal.append(&record(JournalEvent::Activated, 1)).unwrap();
        journal.append(&record(JournalEvent::Converged, 1)).unwrap();
        journal
            .append(&JournalRecord::new(
                JournalEvent::Rejected,
                ControlEpoch::new(99),
                Generation::new(42),
                &SnapshotHash::parse(&"42".repeat(32)).unwrap(),
            ))
            .unwrap();
        let log = journal.read().unwrap();
        assert_eq!(log.durable_epoch(), Some(ControlEpoch::FIRST));
        cleanup(&journal);
    }

    #[test]
    fn a_corrupt_earlier_line_refuses_the_whole_journal() {
        let journal = temp_journal("corrupt-middle");
        std::fs::write(
            journal.path(),
            "{\"schema\":\"eghil.activation-journal/1\",\"event\":\"prepared\",\"epoch\":1,\"generation\":4,\"hash\":\"not-a-digest\"}\n{\"schema\":\"eghil.activation-journal/1\",\"event\":\"activated\",\"epoch\":1,\"generation\":5,\"hash\":\"a\"}\n",
        )
        .expect("write");
        let error = journal.read().expect_err("a bad line cannot be skipped");
        assert!(
            matches!(error, JournalError::Corrupt { line: 1, .. }),
            "{error}"
        );
        cleanup(&journal);
    }

    #[test]
    fn only_activated_records_are_the_recovery_expectation() {
        let journal = temp_journal("reconcile");
        journal
            .append(&record(JournalEvent::Activated, 6))
            .expect("activated");
        journal
            .append(&record(JournalEvent::Converged, 6))
            .expect("converged");
        journal
            .append(&record(JournalEvent::Prepared, 7))
            .expect("prepared for a candidate that never published");
        let log = journal.read().expect("read");
        assert_eq!(log.records.len(), 3);
        let expected = log.expected().expect("one activated record");
        assert_eq!(expected.generation, Generation::new(6));
        assert!(
            log.acknowledges(expected),
            "incumbent remains converged while candidate intent is pending"
        );
        cleanup(&journal);
    }

    #[test]
    fn a_foreign_record_schema_is_refused_before_it_is_written() {
        let mut foreign = record(JournalEvent::Activated, 1);
        foreign.schema = "eghil.activation-journal/2".to_string();
        let journal = temp_journal("foreign-schema");
        assert!(matches!(
            journal.append(&foreign),
            Err(JournalError::Corrupt { .. })
        ));
    }
}
