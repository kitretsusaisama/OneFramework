# L14 Gap B — Computed Runtime Readiness Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Make `/readyz` a **computed** readiness state — re-probing every booted provider's existing `ready()` contract at request time and aggregating the outcome — instead of reporting only module serving-state captured at boot.

**Architecture:** `LifecycleBoot` already retains `providers: Vec<Box<dyn Provider>>` and each `Provider` already has an async `ready()` (KAF-001). Add a public `reprobe_readiness()` to `LifecycleBoot` that runs those probes and returns a structured aggregate. The host shares a handle to it via `HostShared` so `/readyz` can call it. No new subsystem; no new dependency.

**Tech Stack:** Rust, axum, `keel-lifecycle` (`LifecycleBoot`, `Provider`), `keel-application-host` (`Host`, `HostShared`, `RouterState`), `keel-foundation::futures::BoxFuture`.

**Scope note (correcting the RFC):** the RFC said "no aggregate readiness function exists" — true. But a *per-provider* readiness primitive **does** exist (`Provider::ready`, run once at boot). This plan composes the existing primitive; it does not invent a new health model. `HealthStatus`/`HealthReport` in `keel-adapter-kit` are NOT used here (host doesn't depend on that crate); readiness is the `ready: bool` + reason model the host already speaks.

---

## File Structure
- **Modify** `platform/keel-lifecycle/src/lib.rs` — add `ProviderReadiness`, `ReadinessSnapshot`, and `LifecycleBoot::reprobe_readiness()`.
- **Modify** `platform/keel-application-host/src/lib.rs` — thread a readiness handle into `HostShared`; make `/readyz` call it.
- **Test** `platform/keel-lifecycle/src/lib.rs` (`#[cfg(test)]`) and `platform/keel-application-host/src/lib.rs` (in-file tests already exist).

---

### Task 1: `reprobe_readiness()` on LifecycleBoot

**Files:**
- Modify: `platform/keel-lifecycle/src/lib.rs` (add types + method in `impl LifecycleBoot`)

- [ ] **Step 1: Write the failing test** — add inside the existing `#[cfg(test)] mod tests` in `platform/keel-lifecycle/src/lib.rs`:

```rust
#[tokio::test]
async fn reprobe_reports_unready_optional_as_degraded_and_blocks_on_required() {
    struct Probe { name: &'static str, ok: bool, optional: bool }
    impl Provider for Probe {
        fn name(&self) -> &str { self.name }
        fn phase(&self) -> Phase { Phase::Foundation }
        fn init(&self, _r: &mut ServiceRegistry) -> Result<(), BootError> { Ok(()) }
        fn is_optional(&self) -> bool { self.optional }
        fn ready<'a>(&'a self, _r: &'a ServiceRegistry)
            -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
            let ok = self.ok;
            Box::pin(async move {
                if ok { Ok(()) } else { Err(BootError::ProviderFailed { provider: "probe".into(), source: "not ready".into() }) }
            })
        }
    }
    // A required provider that is ready + an OPTIONAL provider that is NOT.
    let mut boot = LifecycleBoot::new();
    boot.add_provider(Box::new(Probe { name: "good", ok: true, optional: false }));
    boot.add_provider(Box::new(Probe { name: "opt", ok: false, optional: true }));
    boot.boot().await.expect("optional failure does not fail boot");

    let snap = boot.reprobe_readiness().await;
    assert!(snap.ready, "only an optional provider is unready -> still ready");
    assert_eq!(snap.degraded, vec!["opt".to_string()]);
    assert!(snap.unready.is_empty());
    assert!(snap.providers.iter().any(|p| p.name == "good" && p.ready));
}
```

- [ ] **Step 2: Run — expect FAIL** (`no method reprobe_readiness`). Timeout 600000 ms:
`cargo test -p keel-lifecycle --offline reprobe`

- [ ] **Step 3: Implement.** Add above `impl LifecycleBoot` (near line ~649):

```rust
/// One provider's readiness at probe time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderReadiness {
    pub name: String,
    pub ready: bool,
    pub reason: Option<String>,
}

/// Aggregate of a readiness re-probe. `ready` is true iff every non-optional
/// booted provider reports ready; `degraded` lists optional providers that are
/// not ready (serving, reduced capability).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReadinessSnapshot {
    pub ready: bool,
    pub unready: Vec<String>,
    pub degraded: Vec<String>,
    pub providers: Vec<ProviderReadiness>,
}
```

Add to `impl LifecycleBoot` (e.g. after `boot`):

```rust
/// Re-run every provider's `ready()` contract and aggregate. This is the
/// live readiness behind `/readyz`: unlike boot-time readiness (a one-shot
/// gate), this reflects current dependency health. A provider that is Failed
/// or not booted counts as unready. Optional providers that are unready are
/// reported as `degraded`, not as blocking readiness.
pub async fn reprobe_readiness(&self) -> ReadinessSnapshot {
    let mut snap = ReadinessSnapshot::default();
    let states = self.modules.read().unwrap().snapshot();
    for index in &self.started_order {
        let p = &self.providers[*index];
        let name = p.name().to_string();
        let optional = p.is_optional();
        let state = states.get(&name).copied();
        let (ready, reason) = if state == Some(ModuleState::Failed) {
            (false, Some("failed".to_string()))
        } else {
            match p.ready(&self.registry).await {
                Ok(()) => (true, None),
                Err(e) => (false, Some(e.to_string())),
            }
        };
        snap.providers.push(ProviderReadiness { name: name.clone(), ready, reason });
        if !ready {
            if optional {
                snap.degraded.push(name);
            } else {
                snap.unready.push(name);
            }
        }
    }
    snap.ready = snap.unready.is_empty();
    snap
}
```

> **Verify field names before compiling:** `started_order: Vec<usize>`, `providers: Vec<Box<dyn Provider>>`, `modules: RwLock<ModuleRegistry>`, `ModuleRegistry::snapshot() -> HashMap<String, ModuleState>` — all confirmed present. If `is_optional` is named differently, use the real one.

- [ ] **Step 4: Run — expect PASS.**

- [ ] **Step 5: Commit**
```bash
git add platform/keel-lifecycle/src/lib.rs
git commit -m "feat(runtime): LifecycleBoot::reprobe_readiness computes live readiness"
```

---

### Task 2: Thread the readiness handle into host state

**Files:**
- Modify `platform/keel-application-host/src/lib.rs`

- [ ] **Step 1: Write the failing test** — add to the `#[cfg(test)] mod tests` in `platform/keel-application-host/src/lib.rs`:

```rust
#[tokio::test]
async fn readyz_recomputes_readiness_after_boot() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    // Shared flag both the provider and the test observe.
    struct Probe(Arc<AtomicBool>);
    impl Provider for Probe {
        fn name(&self) -> &str { "flip" }
        fn phase(&self) -> Phase { Phase::Foundation }
        fn init(&self, _r: &mut ServiceRegistry) -> Result<(), BootError> { Ok(()) }
        fn ready<'a>(&'a self, _r: &'a ServiceRegistry)
            -> keel_foundation::futures::BoxFuture<'a, Result<(), BootError>> {
            let ok = self.0.load(Ordering::Acquire);
            Box::pin(async move {
                if ok { Ok(()) } else { Err(BootError::ProviderFailed { provider: "flip".into(), source: "down".into() }) }
            })
        }
    }

    let ok = Arc::new(AtomicBool::new(true));
    let mut builder = ApplicationHost::builder();
    builder.add_adapter(Box::new(Probe(ok.clone())));
    let host = builder.boot().await.expect("boots ready");
    let router = host.router();

    let (s1, _) = fetch(router.clone(), "/readyz").await;
    assert_eq!(s1, StatusCode::OK);

    ok.store(false, Ordering::Release);
    let (s2, _) = fetch(router, "/readyz").await;
    assert_eq!(s2, StatusCode::SERVICE_UNAVAILABLE, "readiness must be recomputed after boot");
}
```

> **Confirmed for the implementer:** `fetch(router, path) -> (StatusCode, String)` is an existing
> in-file helper. `ApplicationHost::builder().add_adapter(Box::new(..)).boot().await -> Host`.
> `Host::router()` exists. `Provider::is_optional` defaults to `false`.

- [ ] **Step 2: Run — expect FAIL** (readyz is cached: second call still 200).

- [ ] **Step 3: Implement.** Do NOT wrap `Host.lifecycle` in `Arc` — `Host` has `DerefMut → &mut LifecycleHost` and `shutdown()` mutates it, so an `Arc<LifecycleHost>` cannot provide `&mut`. Instead, expose a cheap, cloneable **probe handle** from `LifecycleBoot` and share *that*.

**(a) In `platform/keel-lifecycle/src/lib.rs`** — make the probe inputs cheaply shareable. Change the field and the two push sites so `reprobe` can be reached from a clone:

```rust
// field (was: providers: Vec<Box<dyn Provider>>)
providers: Vec<std::sync::Arc<dyn Provider>>,
```
At both push sites (in `add_provider` and `register_module`) wrap:
```rust
self.providers.push(std::sync::Arc::from(provider)); // provider: Box<dyn Provider>
```
`topo_order` already accepts `P: Deref<Target = dyn Provider>` so `&self.providers` (a `&[Arc<dyn Provider>]`) still type-checks.

Add a public handle type + constructor:
```rust
/// A cloneable handle that re-runs provider readiness without owning the boot
/// engine (so a router can outlive the `Host` borrow).
#[derive(Clone)]
pub struct ReadinessProbeHandle {
    providers: std::sync::Arc<Vec<std::sync::Arc<dyn Provider>>>,
    registry: ServiceRegistry, // Clone: HashMap<TypeId,(…, Arc<…>)>
    modules: std::sync::Arc<std::sync::RwLock<ModuleRegistry>>,
    started_order: std::sync::Arc<Vec<usize>>,
}

impl LifecycleBoot {
    /// Snapshot the probe inputs. Cheap: shares the provider Arcs and module
    /// registry; clones the (Arc-of-values) service registry.
    pub fn readiness_probe(&self) -> ReadinessProbeHandle {
        ReadinessProbeHandle {
            providers: std::sync::Arc::new(self.providers.clone()),
            registry: self.registry.clone(),
            modules: std::sync::Arc::clone(&self.modules),
            started_order: std::sync::Arc::new(self.started_order.clone()),
        }
    }
}

impl ReadinessProbeHandle {
    pub async fn reprobe(&self) -> ReadinessSnapshot {
        let mut snap = ReadinessSnapshot::default();
        let states = self.modules.read().unwrap().snapshot();
        for index in self.started_order.iter() {
            let p = &self.providers[*index];
            let name = p.name().to_string();
            let optional = p.is_optional();
            let (ready, reason) = if states.get(&name).copied() == Some(ModuleState::Failed) {
                (false, Some("failed".to_string()))
            } else {
                match p.ready(&self.registry).await {
                    Ok(()) => (true, None),
                    Err(e) => (false, Some(e.to_string())),
                }
            };
            snap.providers.push(ProviderReadiness { name: name.clone(), ready, reason });
            if !ready {
                if optional { snap.degraded.push(name); } else { snap.unready.push(name); }
            }
        }
        snap.ready = snap.unready.is_empty();
        snap
    }
}
```
Then `LifecycleBoot::reprobe_readiness()` (from Task 1) can simply delegate: `self.readiness_probe().reprobe().await` — or keep its body; either is fine. Keep Task 1's test green.

**(b) In `platform/keel-application-host/src/lib.rs`** — add `readiness: keel_lifecycle::ReadinessProbeHandle` to `HostShared`. In `boot()`, after `lifecycle.boot().await?` and before building `HostShared`, capture the handle:

```rust
let readiness = lifecycle.readiness_probe();
let shared = Arc::new(HostShared {
    plan: RwLock::new(self.plan.take().map(PlanRecord::new)),
    modules: lifecycle.modules_shared(),
    booted: Arc::new(AtomicBool::new(true)),
    readiness,               // <-- new field
});
Ok(Host { lifecycle, shared })
```
`Host`, `Deref`/`DerefMut`, and `shutdown()` stay **unchanged** — no Arc on the lifecycle.

**(c) Rewrite `readyz`** (same body as the plan's original snippet; the handle's method is named `reprobe`, so `state.0.readiness.reprobe().await` works directly — it is an inherent method, no trait needed):

```rust
async fn readyz(State(state): State<RouterState>) -> Response {
    let booted = state.0.booted.load(Ordering::Acquire);
    let snapshot = state.0.readiness.reprobe().await;
    let mut unready = snapshot.unready.clone();
    if !booted {
        unready.push("$host".to_string());
    }
    let ready = unready.is_empty();
    let status = if ready { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    let providers: serde_json::Map<String, serde_json::Value> = snapshot
        .providers
        .iter()
        .map(|p| (p.name.clone(), json!({ "ready": p.ready, "reason": p.reason })))
        .collect();
    (
        status,
        Json(json!({
            "ready": ready,
            "degraded": snapshot.degraded,
            "unready": unready,
            "providers": providers,
        })),
    )
        .into_response()
}
```

> **Why not `Arc<LifecycleHost>`:** `Host::shutdown()` calls `self.lifecycle.shutdown()` (needs `&mut`) and `DerefMut` exposes `&mut LifecycleHost`. An `Arc` cannot give `&mut`, so that design fails to compile. The probe-handle approach shares only what readiness needs and leaves `Host` untouched. If you hit a different blocker, report it — do not force the Arc.

- [ ] **Step 4: Run the whole host suite** (existing readiness/shutdown tests must still pass):
`cargo test -p keel-application-host --offline`
Expect: all pass, including `readiness_and_module_endpoint_reflect_host_shutdown` and the new test.


- [ ] **Step 5: Commit**
```bash
git add platform/keel-application-host/src/lib.rs
git commit -m "feat(runtime): /readyz recomputes provider readiness"
```

---

### Task 3: Full verification + RFC update

- [ ] **Step 1:** `cargo test -p keel-lifecycle --offline` and `cargo test -p keel-application-host --offline` → all pass.
- [ ] **Step 2:** `cargo check -p keel --offline` → Finished, 0 errors (facade still builds).
- [ ] **Step 3:** `python scripts/consumer_audit.py` → `violations=0`; confirm no new dep entered `crates/kernel`.
- [ ] **Step 4:** In `docs/superpowers/specs/2026-12-06-l14-platform-runtime-reconciliation.md`, change Gap B to `IMPLEMENTED: /readyz re-probes Provider::ready() and aggregates (this plan)`.
- [ ] **Step 5:** Commit.

---

## Self-Review
- **Spec coverage:** implements Gap B (computed, dependency-aggregated readiness). Reuses the existing `Provider::ready()` primitive — no new health model.
- **Corrected RFC claim:** per-provider readiness exists; only aggregation/re-probe was missing. Reflected in the header.
- **Type consistency:** `ProviderReadiness`, `ReadinessSnapshot{ready,unready,degraded,providers}`, `ReadyProbe::reprobe`, `LifecycleProbe` used consistently across tasks.
- **Single real risk (resolved):** `Host` has `DerefMut → &mut lifecycle` and `shutdown()` mutates it, so `Arc<LifecycleHost>` is impossible. Task 2 uses a cloneable `ReadinessProbeHandle` (Arc'd providers + cheap registry clone) instead, leaving `Host`/`DerefMut` untouched.
- **Deliberately out of scope:** dashboards, SLOs, per-check latency, `HealthStatus` severity — this is the aggregation invariant, not the full observability plane.
