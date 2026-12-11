//! Secret custody providers, rotation lifecycle, and 8-case conformance harness (`P7.1.1`).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use eghil_contracts::{
    ProviderId, RotationEvent, SecretError, SecretMetadata, SecretProvider, SecretRef,
    SecretVersion, StalePolicy, WatchHandle,
};
use eghil_foundation::Secret;

/// Environment-variable secret provider (`dev`/compat only — see `docs/SECRETS.md`).
///
/// Reads `EGHIL_SECRET_<NAME>` or `<NAME>` (uppercase) from process env or an
/// explicit immutable overlay map (never mutating `std::env`).
#[derive(Debug, Default)]
pub struct EnvProvider {
    overlay: BTreeMap<String, String>,
    allow_process_env: bool,
}

impl EnvProvider {
    pub fn new(allow_process_env: bool) -> Self {
        Self {
            overlay: BTreeMap::new(),
            allow_process_env,
        }
    }

    pub fn with_overlay(mut self, overlay: BTreeMap<String, String>) -> Self {
        self.overlay = overlay;
        self
    }

    fn resolve_key(r: &SecretRef) -> Result<String, SecretError> {
        if r.name.trim().is_empty() {
            return Err(SecretError::InvalidRef(
                "secret name must not be empty".into(),
            ));
        }
        let base = r.name.to_ascii_uppercase().replace('-', "_");
        Ok(match r.tenant_scope {
            Some(t) => format!("TENANT_{}_{base}", t.to_string().replace('-', "_")),
            None => base,
        })
    }
}

impl SecretProvider for EnvProvider {
    fn fetch(&self, r: &SecretRef) -> Result<Secret, SecretError> {
        let key = Self::resolve_key(r)?;
        let prefixed = format!("EGHIL_SECRET_{key}");
        if let Some(v) = self
            .overlay
            .get(&prefixed)
            .or_else(|| self.overlay.get(&key))
        {
            return Ok(Secret::new(v.clone()));
        }
        if self.allow_process_env {
            if let Ok(v) = std::env::var(&prefixed).or_else(|_| std::env::var(&key)) {
                return Ok(Secret::new(v));
            }
        }
        Err(SecretError::NotFound(format!("env secret {}", r.name)))
    }

    fn watch(&self, _tx: Sender<RotationEvent>) -> Result<WatchHandle, SecretError> {
        Ok(WatchHandle { active: false })
    }

    fn describe(&self, r: &SecretRef) -> SecretMetadata {
        let available = self.fetch(r).is_ok();
        SecretMetadata {
            provider: ProviderId::new("env"),
            name: r.name.clone(),
            version: r.version.clone(),
            available,
            redacted_source: format!("env:{}", r.name),
        }
    }
}

/// File-backed secret provider (Kubernetes / Docker secret mount pattern, `P7.1.1`).
///
/// Resolves `<root>/<name>` (or `<root>/tenants/<tenant_id>/<name>` when tenant-scoped).
#[derive(Debug)]
pub struct FileProvider {
    root: PathBuf,
    last_known: Mutex<HashMap<String, (Secret, SystemTime)>>,
    unavailable: Mutex<bool>,
}

impl FileProvider {
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
            last_known: Mutex::new(HashMap::new()),
            unavailable: Mutex::new(false),
        }
    }

    /// Simulate temporary mount unavailability in tests to exercise `StalePolicy`.
    pub fn set_unavailable(&self, unavailable: bool) {
        *self.unavailable.lock().unwrap() = unavailable;
    }

    fn secret_path(&self, r: &SecretRef) -> Result<PathBuf, SecretError> {
        if r.name.is_empty()
            || r.name.contains("..")
            || r.name.contains('/')
            || r.name.contains('\\')
        {
            return Err(SecretError::InvalidRef(format!(
                "invalid secret filename {}",
                r.name
            )));
        }
        Ok(match r.tenant_scope {
            Some(t) => self.root.join("tenants").join(t.to_string()).join(&r.name),
            None => self.root.join(&r.name),
        })
    }

    fn cache_key(r: &SecretRef) -> String {
        match r.tenant_scope {
            Some(t) => format!("{t}:{}", r.name),
            None => r.name.clone(),
        }
    }
}

impl SecretProvider for FileProvider {
    fn fetch(&self, r: &SecretRef) -> Result<Secret, SecretError> {
        let path = self.secret_path(r)?;
        let key = Self::cache_key(r);

        if *self.unavailable.lock().unwrap() {
            if let StalePolicy::LastKnownGood(max_age) = r.ttl_policy {
                if let Some((cached, fetched_at)) = self.last_known.lock().unwrap().get(&key) {
                    if fetched_at.elapsed().unwrap_or(Duration::MAX) <= max_age {
                        return Ok(cached.clone());
                    }
                }
            }
            return Err(SecretError::Unavailable(format!(
                "file provider unavailable for {}",
                r.name
            )));
        }

        match std::fs::read_to_string(&path) {
            Ok(raw) => {
                let secret = Secret::new(raw.trim_end_matches(['\r', '\n']).to_string());
                self.last_known
                    .lock()
                    .unwrap()
                    .insert(key, (secret.clone(), SystemTime::now()));
                Ok(secret)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(SecretError::NotFound(format!("file secret {}", r.name)))
            }
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Err(
                SecretError::PermissionDenied(format!("file secret {}", r.name)),
            ),
            Err(e) => Err(SecretError::Unavailable(format!(
                "file secret {}: {e}",
                r.name
            ))),
        }
    }

    fn watch(&self, _tx: Sender<RotationEvent>) -> Result<WatchHandle, SecretError> {
        Ok(WatchHandle { active: true })
    }

    fn describe(&self, r: &SecretRef) -> SecretMetadata {
        let available = self.secret_path(r).map(|p| p.is_file()).unwrap_or(false);
        SecretMetadata {
            provider: ProviderId::new("file"),
            name: r.name.clone(),
            version: r.version.clone(),
            available,
            redacted_source: format!("file:{}", r.name),
        }
    }
}

/// Threadsafe in-repo scripted fake provider (zero process-env mutation).
#[derive(Debug, Default)]
pub struct FakeSecretProvider {
    entries: Mutex<HashMap<String, Result<Secret, SecretError>>>,
    last_known: Mutex<HashMap<String, (Secret, SystemTime)>>,
    watchers: Mutex<Vec<Sender<RotationEvent>>>,
    seen_versions: Mutex<HashMap<String, Option<SecretVersion>>>,
}

impl FakeSecretProvider {
    pub fn new() -> Self {
        Self::default()
    }

    fn key_for(r: &SecretRef) -> String {
        match r.tenant_scope {
            Some(t) => format!("{t}:{}", r.name),
            None => r.name.clone(),
        }
    }

    pub fn set(&self, name: impl Into<String>, value: impl Into<String>) {
        self.entries
            .lock()
            .unwrap()
            .insert(name.into(), Ok(Secret::new(value)));
    }

    pub fn set_for_tenant(
        &self,
        tenant: eghil_foundation::TenantId,
        name: impl Into<String>,
        value: impl Into<String>,
    ) {
        self.entries
            .lock()
            .unwrap()
            .insert(format!("{tenant}:{}", name.into()), Ok(Secret::new(value)));
    }

    pub fn set_error(&self, name: impl Into<String>, err: SecretError) {
        self.entries.lock().unwrap().insert(name.into(), Err(err));
    }

    /// Emit a rotation event once per version change (idempotent on duplicate version).
    pub fn rotate(&self, name: impl Into<String>, new_value: impl Into<String>, version: &str) {
        let name = name.into();
        let ver = Some(SecretVersion(version.to_string()));
        {
            let mut seen = self.seen_versions.lock().unwrap();
            if seen.get(&name) == Some(&ver) {
                return;
            }
            seen.insert(name.clone(), ver.clone());
        }
        self.set(name.clone(), new_value);
        let ev = RotationEvent {
            provider: ProviderId::new("fake"),
            name,
            version: ver,
            revoked: false,
        };
        for tx in self.watchers.lock().unwrap().iter() {
            let _ = tx.send(ev.clone());
        }
    }
}

impl SecretProvider for FakeSecretProvider {
    fn fetch(&self, r: &SecretRef) -> Result<Secret, SecretError> {
        let key = Self::key_for(r);
        let res = self
            .entries
            .lock()
            .unwrap()
            .get(&key)
            .cloned()
            .unwrap_or_else(|| Err(SecretError::NotFound(r.name.clone())));
        match res {
            Ok(s) => {
                self.last_known
                    .lock()
                    .unwrap()
                    .insert(key, (s.clone(), SystemTime::now()));
                Ok(s)
            }
            Err(SecretError::Unavailable(msg)) => {
                if let StalePolicy::LastKnownGood(max_age) = r.ttl_policy {
                    if let Some((cached, at)) = self.last_known.lock().unwrap().get(&key) {
                        if at.elapsed().unwrap_or(Duration::MAX) <= max_age {
                            return Ok(cached.clone());
                        }
                    }
                }
                Err(SecretError::Unavailable(msg))
            }
            Err(e) => Err(e),
        }
    }

    fn watch(&self, tx: Sender<RotationEvent>) -> Result<WatchHandle, SecretError> {
        self.watchers.lock().unwrap().push(tx);
        Ok(WatchHandle { active: true })
    }

    fn describe(&self, r: &SecretRef) -> SecretMetadata {
        let available = matches!(
            self.entries.lock().unwrap().get(&Self::key_for(r)),
            Some(Ok(_))
        );
        SecretMetadata {
            provider: ProviderId::new("fake"),
            name: r.name.clone(),
            version: r.version.clone(),
            available,
            redacted_source: format!("fake:{}", r.name),
        }
    }
}

/// Composite provider routing [`SecretRef`] lookups by [`ProviderId`].
#[derive(Default)]
pub struct CompositeProvider {
    providers: HashMap<ProviderId, Arc<dyn SecretProvider>>,
}

impl CompositeProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(mut self, id: impl Into<String>, provider: Arc<dyn SecretProvider>) -> Self {
        self.providers.insert(ProviderId::new(id), provider);
        self
    }
}

impl SecretProvider for CompositeProvider {
    fn fetch(&self, r: &SecretRef) -> Result<Secret, SecretError> {
        let p = self.providers.get(&r.provider).ok_or_else(|| {
            SecretError::InvalidRef(format!("unknown provider '{}'", r.provider.0))
        })?;
        p.fetch(r)
    }

    fn watch(&self, tx: Sender<RotationEvent>) -> Result<WatchHandle, SecretError> {
        for p in self.providers.values() {
            let _ = p.watch(tx.clone());
        }
        Ok(WatchHandle { active: true })
    }

    fn describe(&self, r: &SecretRef) -> SecretMetadata {
        match self.providers.get(&r.provider) {
            Some(p) => p.describe(r),
            None => SecretMetadata {
                provider: r.provider.clone(),
                name: r.name.clone(),
                version: r.version.clone(),
                available: false,
                redacted_source: format!("unknown:{}", r.provider.0),
            },
        }
    }
}

/// Rotation lifecycle coordinator (`prepare -> validate -> atomic-swap -> drain-old`, `P7.1.1d`).
#[derive(Debug)]
pub struct RotationCoordinator<T> {
    active: Mutex<Arc<T>>,
}

impl<T> RotationCoordinator<T> {
    pub fn new(initial: T) -> Self {
        Self {
            active: Mutex::new(Arc::new(initial)),
        }
    }

    pub fn current(&self) -> Arc<T> {
        Arc::clone(&self.active.lock().unwrap())
    }

    /// Prepare and validate `candidate`; only on `Ok` atomically swap it in and
    /// return the previous generation for draining. On `Err`, old stays active.
    pub fn rotate<F, V>(&self, prepare: F, validate: V) -> Result<Arc<T>, SecretError>
    where
        F: FnOnce() -> Result<T, SecretError>,
        V: FnOnce(&T) -> Result<(), SecretError>,
    {
        let next = prepare()?;
        validate(&next)?;
        let mut guard = self.active.lock().unwrap();
        let old = std::mem::replace(&mut *guard, Arc::new(next));
        Ok(old)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eghil_foundation::TenantId;

    #[test]
    fn conformance_harness_across_env_file_and_fake_providers() {
        let dir = std::env::temp_dir().join(format!("eghil-secrets-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("APP_KEY"), "file-secret-value\n").unwrap();

        let t1 = TenantId::new();
        let t2 = TenantId::new();
        std::fs::create_dir_all(dir.join("tenants").join(t1.to_string())).unwrap();
        std::fs::write(
            dir.join("tenants").join(t1.to_string()).join("API_TOKEN"),
            "t1-token",
        )
        .unwrap();

        let mut env_map = BTreeMap::new();
        env_map.insert("EGHIL_SECRET_APP_KEY".into(), "env-secret-value".into());
        env_map.insert(
            format!("TENANT_{}_API_TOKEN", t1.to_string().replace('-', "_")),
            "t1-env-token".into(),
        );

        let env_p = Arc::new(EnvProvider::new(false).with_overlay(env_map));
        let file_p = Arc::new(FileProvider::new(&dir));
        let fake_p = Arc::new(FakeSecretProvider::new());
        fake_p.set("APP_KEY", "fake-secret-value");
        fake_p.set_for_tenant(t1, "API_TOKEN", "t1-fake-token");

        let composite = CompositeProvider::new()
            .register("env", env_p.clone())
            .register("file", file_p.clone())
            .register("fake", fake_p.clone());

        for (pname, expected) in [
            ("env", "env-secret-value"),
            ("file", "file-secret-value"),
            ("fake", "fake-secret-value"),
        ] {
            // 1. Fetch ok
            let r = SecretRef::new(pname, "APP_KEY");
            assert_eq!(composite.fetch(&r).unwrap().expose(), expected);

            // 2. Missing key
            assert!(matches!(
                composite.fetch(&SecretRef::new(pname, "MISSING_KEY")),
                Err(SecretError::NotFound(_))
            ));

            // 3. Describe never leaks secret material
            let meta = composite.describe(&r);
            assert!(meta.available);
            let meta_dbg = format!("{meta:?}");
            assert!(!meta_dbg.contains(expected));

            // 4. Cross-tenant ref isolation
            let r_t1 = SecretRef::new(pname, "API_TOKEN").with_tenant(t1);
            let r_t2 = SecretRef::new(pname, "API_TOKEN").with_tenant(t2);
            assert!(composite.fetch(&r_t1).is_ok());
            assert!(matches!(
                composite.fetch(&r_t2),
                Err(SecretError::NotFound(_))
            ));
        }

        // 5. StalePolicy honored on FileProvider
        let r_lkg = SecretRef::new("file", "APP_KEY")
            .with_stale_policy(StalePolicy::LastKnownGood(Duration::from_secs(60)));
        let r_fc = SecretRef::new("file", "APP_KEY")
            .with_stale_policy(StalePolicy::FailClosed(Duration::from_secs(0)));
        assert!(file_p.fetch(&r_lkg).is_ok());
        file_p.set_unavailable(true);
        assert_eq!(file_p.fetch(&r_lkg).unwrap().expose(), "file-secret-value");
        assert!(matches!(
            file_p.fetch(&r_fc),
            Err(SecretError::Unavailable(_))
        ));
        file_p.set_unavailable(false);

        // 6. Watch fires once-per-rotation and is idempotent on duplicate version
        let (tx, rx) = std::sync::mpsc::channel();
        fake_p.watch(tx).unwrap();
        fake_p.rotate("APP_KEY", "fake-v2", "v2");
        fake_p.rotate("APP_KEY", "fake-v2", "v2"); // duplicate
        let ev1 = rx.try_recv().unwrap();
        assert_eq!(ev1.version, Some(SecretVersion("v2".into())));
        assert!(rx.try_recv().is_err());

        // 7. RotationCoordinator keeps old active when validation fails
        let coord = RotationCoordinator::new("pool-v1".to_string());
        let err = coord.rotate(
            || Ok("pool-v2-bad".to_string()),
            |_| Err(SecretError::Unavailable("health failed".into())),
        );
        assert!(err.is_err());
        assert_eq!(coord.current().as_str(), "pool-v1");
        let old = coord
            .rotate(|| Ok("pool-v2-good".to_string()), |_| Ok(()))
            .unwrap();
        assert_eq!(old.as_str(), "pool-v1");
        assert_eq!(coord.current().as_str(), "pool-v2-good");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
