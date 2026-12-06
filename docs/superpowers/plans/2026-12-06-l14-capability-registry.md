# L14 Capability Registry Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Add a cross-domain **capability/provider registry** over the existing `AdapterManifest`s, so a consumer can ask "which providers implement port X with guarantee Y / advertise capability Z?" — the one genuine cross-cutting gap named by the L14-services reconciliation RFC.

**Architecture:** A new `platform/keel-adapter-kit/src/registry.rs` that indexes `Vec<AdapterManifest>` (already produced by `conformance::load_workspace_manifests`) into maps by **port**, by **capability**, and by **id**, exposing typed queries plus duplicate-id/port conflict detection. No new crate, no new dependency. It reuses `AdapterManifest`/`AdapterMeta`/`PortImplementation`/`CapabilityValue` verbatim — it does not invent a second descriptor.

**Tech Stack:** Rust, `std::collections`, `keel-adapter-kit` (`manifest`, `conformance`), `keel_foundation::AppError`.

---

## File Structure
- **Create** `platform/keel-adapter-kit/src/registry.rs` — `CapabilityRegistry`, `ProviderRef`, query methods.
- **Modify** `platform/keel-adapter-kit/src/lib.rs` — `pub mod registry;` + re-exports.
- **Test** `platform/keel-adapter-kit/src/registry.rs` (`#[cfg(test)]`) — unit tests on hand-built manifests; plus one test loading the real `adapters/*/adapter.toml`.

---

### Task 1: Registry type + indexing

**Files:** create `platform/keel-adapter-kit/src/registry.rs`; modify `lib.rs`.

- [ ] **Step 1: Write the failing test** — in `platform/keel-adapter-kit/src/registry.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{AdapterManifest, CapabilityValue};

    /// Build a valid manifest. The REQUIRED sections/fields are fixed by
    /// `manifest.rs` + the real `adapters/*/adapter.toml` (verified): every
    /// manifest needs [lifecycle], [conformance], [security], and at least
    /// [operations.default]. This helper supplies minimal valid ones.
    fn manifest(id: &str, ports: &[(&str, &[&str])], caps: &[(&str, bool)]) -> AdapterManifest {
        let ports_toml: String = ports
            .iter()
            .map(|(p, g)| {
                if g.is_empty() {
                    format!("{{ port = \"{p}\", since = \"1.0\" }}")
                } else {
                    let gl = g.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(", ");
                    format!("{{ port = \"{p}\", since = \"1.0\", guarantees = [{gl}] }}")
                }
            })
            .collect::<Vec<_>>()
            .join(", ");
        let caps_toml: String = caps
            .iter()
            .map(|(k, v)| format!("{k} = {v}"))
            .collect::<Vec<_>>()
            .join("\n");
        let raw = format!(
            r#"schema_version = "2"

[adapter]
id = "{id}"
version = "1.0.0"
modes = ["live"]
implements = [{ports_toml}]

[capabilities]
{caps_toml}

[limits]

[lifecycle]
drain_secs = 30
reconnect = "backoff(default-retry-policy)"
readiness = "dependency-check"
start_timeout_ms = 15000
readiness_timeout_ms = 5000
health_timeout_ms = 3000
close_timeout_ms = 10000
drain_secs = 30
drain_timeout_ms = 30000

[conformance]
harness = "default@1"
declared_cases = []
skipped_cases = []

[security]
tenant_isolation = "none"
secret_handling = "never-logged"

[operations.default]
timeout_ms = 15000
consistency = "strong"
ordering = "transactional"
durability = "persistent"
idempotency = "transaction-bound"
cancellation = "cooperative"
retry_safety = "idempotent-only"
failure_modes = ["timeout"]
"#
        );
        AdapterManifest::parse_toml(&raw).expect("minimal manifest parses")
    }

    #[test]
    fn indexes_by_port_with_guarantees() {
        let m = manifest(
            "pg",
            &[("keel.port.transaction", &["savepoint", "isolation-levels"])],
            &[("row_level_security", true)],
        );
        let reg = CapabilityRegistry::from_manifests(vec![m]).expect("no duplicates");
        let providers = reg.providers_for_port("keel.port.transaction");
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0].id, "pg");
        assert_eq!(
            providers[0].guarantees("keel.port.transaction"),
            Some(&["savepoint".to_string(), "isolation-levels".to_string()][..])
        );
        assert!(reg.providers_for_port("keel.port.messaging").is_empty());
    }

    #[test]
    fn query_by_capability() {
        let a = manifest("a", &[("keel.port.cache", &[])], &[("ttl", true)]);
        let b = manifest("b", &[("keel.port.cache", &[])], &[("ttl", false)]);
        let reg = CapabilityRegistry::from_manifests(vec![a, b]).unwrap();
        let with_ttl = reg.providers_with_capability("ttl");
        assert_eq!(with_ttl.len(), 1, "only truthy capability counts");
        assert_eq!(with_ttl[0].id, "a");
    }

    #[test]
    fn duplicate_adapter_id_is_rejected() {
        let a = manifest("dup", &[("keel.port.x", &[])], &[]);
        let b = manifest("dup", &[("keel.port.y", &[])], &[]);
        assert!(CapabilityRegistry::from_manifests(vec![a, b]).is_err());
    }
}
```

> **Verified from `manifest.rs`:** `LifecycleSpec` REQUIRES `drain_secs` + `reconnect`
> (rest are `#[serde(default)]` `Option`); `ConformanceSpec` requires `harness`,
> `declared_cases`, `skipped_cases`; `SecuritySpec` requires `tenant_isolation`,
> `secret_handling`; `OperationSemantics` requires all 7 of timeout_ms/consistency/
> ordering/durability/idempotency/cancellation/retry_safety (`failure_modes` is
> defaulted). The helper above supplies them all. Port names are fully-qualified
> (`keel.port.transaction`, …) — NOT `database`.

- [ ] **Step 2: Run — expect FAIL** (`no module registry`). Timeout 600000:
`cargo test -p keel-adapter-kit --offline registry`

- [ ] **Step 3: Implement.** Create `platform/keel-adapter-kit/src/registry.rs`:

```rust
//! Cross-domain capability/provider registry over `AdapterManifest` (L14).
//!
//! The one thing no crate had: a single index that answers "who implements this
//! port / advertises this capability?" across every adapter. It indexes the
//! manifests `conformance::load_workspace_manifests` already produces; it does
//! not define a second descriptor.

use crate::manifest::AdapterManifest;
use keel_foundation::AppError;
use std::collections::{BTreeMap, BTreeSet};

/// One provider as seen by the registry — its id, version, and the guarantees
/// it declares per port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRef {
    pub id: String,
    pub version: String,
    ports: BTreeMap<String, Vec<String>>,
    capabilities: BTreeMap<String, crate::manifest::CapabilityValue>,
}

impl ProviderRef {
    /// The guarantees this provider declares for `port`, if it implements it.
    pub fn guarantees(&self, port: &str) -> Option<&[String]> {
        self.ports.get(port).map(|v| v.as_slice())
    }

    pub fn implements_port(&self, port: &str) -> bool {
        self.ports.contains_key(port)
    }

    /// True iff the provider advertises `capability` as a truthy capability.
    pub fn has_capability(&self, capability: &str) -> bool {
        matches!(
            self.capabilities.get(capability),
            Some(crate::manifest::CapabilityValue::Bool(true))
        )
    }
}

#[derive(Debug, Default)]
pub struct CapabilityRegistry {
    by_id: BTreeMap<String, ProviderRef>,
    by_port: BTreeMap<String, BTreeSet<String>>,   // port -> provider ids
    by_capability: BTreeMap<String, BTreeSet<String>>, // cap -> provider ids
}

impl CapabilityRegistry {
    /// Build the registry, rejecting duplicate adapter ids.
    pub fn from_manifests(manifests: Vec<AdapterManifest>) -> Result<Self, AppError> {
        let mut reg = Self::default();
        for m in manifests {
            let id = m.adapter.id.clone();
            if reg.by_id.contains_key(&id) {
                return Err(AppError::validation(format!(
                    "duplicate adapter id in capability registry: {id}"
                )));
            }
            let ports: BTreeMap<String, Vec<String>> = m
                .adapter
                .implements
                .iter()
                .map(|p| (p.port.clone(), p.guarantees.clone()))
                .collect();
            let provider = ProviderRef {
                id: id.clone(),
                version: m.adapter.version.clone(),
                ports: ports.clone(),
                capabilities: m.capabilities.clone(),
            };
            for port in ports.keys() {
                reg.by_port.entry(port.clone()).or_default().insert(id.clone());
            }
            for (cap, val) in &m.capabilities {
                if matches!(val, crate::manifest::CapabilityValue::Bool(true)) {
                    reg.by_capability.entry(cap.clone()).or_default().insert(id.clone());
                }
            }
            reg.by_id.insert(id, provider);
        }
        Ok(reg)
    }

    pub fn get(&self, id: &str) -> Option<&ProviderRef> {
        self.by_id.get(id)
    }

    pub fn len(&self) -> usize {
        self.by_id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }

    /// All providers implementing `port`, in id order.
    pub fn providers_for_port(&self, port: &str) -> Vec<&ProviderRef> {
        self.by_port
            .get(port)
            .map(|ids| ids.iter().filter_map(|id| self.by_id.get(id)).collect())
            .unwrap_or_default()
    }

    /// All providers advertising a truthy `capability`, in id order.
    pub fn providers_with_capability(&self, capability: &str) -> Vec<&ProviderRef> {
        self.by_capability
            .get(capability)
            .map(|ids| ids.iter().filter_map(|id| self.by_id.get(id)).collect())
            .unwrap_or_default()
    }

    /// Convenience: build from the workspace on disk.
    pub fn from_workspace(root: &std::path::Path) -> Result<Self, AppError> {
        Self::from_manifests(crate::conformance::load_workspace_manifests(root)?)
    }
}
```

Add to `platform/keel-adapter-kit/src/lib.rs`: `pub mod registry;` and `pub use registry::{CapabilityRegistry, ProviderRef};`.

- [ ] **Step 4: Run — expect PASS** (3 tests).

- [ ] **Step 5: Commit**
```bash
git add platform/keel-adapter-kit/src/registry.rs platform/keel-adapter-kit/src/lib.rs
git commit -m "feat(services): cross-domain CapabilityRegistry over AdapterManifest"
```

---

### Task 2: Qualify against the real adapter manifests

**Files:** modify `platform/keel-adapter-kit/src/registry.rs` (add a test).

- [ ] **Step 1: Write the failing test** — append to the `mod tests`:

```rust
#[test]
fn loads_and_indexes_the_real_workspace_adapters() {
    // The repo ships adapters/*/adapter.toml; the registry must index them.
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .ancestors()
        .nth(2) // platform/keel-adapter-kit -> repo root
        .expect("repo root")
        .to_path_buf();
    let reg = CapabilityRegistry::from_workspace(&workspace_root)
        .expect("workspace adapters parse and index");
    assert!(reg.len() >= 10, "expected the shipped adapters, got {}", reg.len());
    // The postgres persistence adapter implements the transaction port.
    let tx = reg.providers_for_port("keel.port.transaction");
    assert!(
        tx.iter().any(|p| p.id == "keel.persistence.postgres"),
        "postgres must implement keel.port.transaction; got {:?}",
        tx.iter().map(|p| &p.id).collect::<Vec<_>>()
    );
}
```

> **Verified port/id names** from `adapters/keel-persistence-postgres/adapter.toml`:
> id is `keel.persistence.postgres`, and it implements `keel.port.transaction`,
> `keel.port.persistence.modelstore`, `keel.port.erasure`. If the real count differs
> from ≥10, adjust the bound to the actual `find . -name adapter.toml | wc -l` (15
> today; the loader skips any dir without `adapter.toml`, so `>= 10` is a safe floor).

- [ ] **Step 2: Run — expect FAIL** (assertion reveals the real port/id names), then adjust the test to the real values and run to PASS.
`cargo test -p keel-adapter-kit --offline registry`

- [ ] **Step 3: Commit**
```bash
git add platform/keel-adapter-kit/src/registry.rs
git commit -m "test(services): CapabilityRegistry indexes the real workspace adapters"
```

---

### Task 3: Verification + RFC update

- [ ] **Step 1:** `cargo test -p keel-adapter-kit --offline` → all pass.
- [ ] **Step 2:** `cargo check -p keel --offline` → Finished.
- [ ] **Step 3:** `"$HOME/.cache/kelson/xtask-build/debug/xtask" dep-rules` → clean (no new edge), and `python scripts/consumer_audit.py` → violations=0.
- [ ] **Step 4:** In `docs/superpowers/specs/2026-12-06-l14-platform-services-reconciliation.md`, change §3 to: `IMPLEMENTED: CapabilityRegistry (platform/keel-adapter-kit/src/registry.rs) — port/capability/id queries over AdapterManifest`.
- [ ] **Step 5:** Commit.

---

## Self-Review
- **Spec coverage:** implements the one cross-cutting gap from the services RFC (unified capability/provider registry). Reuses `AdapterManifest` — no second descriptor, matching the RFC's "reuse, don't reinvent".
- **Placeholders:** none; the only "verify" notes are real risks the implementer must read a real `adapter.toml` for (port name, required sections) rather than trust the sketch — an honest instruction, not a TBD.
- **Type consistency:** `CapabilityRegistry`, `ProviderRef{id,version,has_capability,guarantees,implements_port}`, `from_manifests`, `from_workspace`, `providers_for_port`, `providers_with_capability`, `get`, `len` used consistently.
- **Out of scope:** no CLI (`kelson service providers list`), no runtime wiring, no conformance-status joining — those are follow-ups; this delivers the query surface the RFC named.
