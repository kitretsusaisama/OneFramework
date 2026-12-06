# L14 Gap A — Task Supervisor Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Give the runtime a generic **task supervisor** that owns a set of spawned tasks, applies the existing restart/breaker primitives, isolates panics, and shuts down deterministically — closing the L14 "supervision" gap (currently only bare `tokio::spawn` / `JoinHandle` in `runtime/serving/http.rs`).

**Architecture:** A `TaskSupervisor` in `crates/runtime` (`src/supervisor/`) that composes `keel_adapter_kit::resilience::{RetryPolicy, RetryBudget, CircuitBreaker}`. Each supervised task is a named closure producing a future; the supervisor restarts on *transient* failure within a restart budget, opens a breaker after repeated failures, catches panics (a panic is a non-retryable failure for that task), and cancels all on shutdown. No new retry logic — it drives the existing primitives.

**Tech Stack:** Rust, `tokio` (already a dep: features `macros, rt-multi-thread, signal, sync, time`) — `JoinSet`, `select!`, `tokio::time`, `tokio::sync::Notify`. **No `futures` and no `tokio-util` are available** (verified) — so panics are caught via `tokio::spawn` + `JoinError::is_panic` (NOT `FutureExt::catch_unwind`), and shutdown uses `tokio::sync::Notify` (NOT `CancellationToken`).

**Policy amendment (required, verified):** `deps-policy.toml` `[allow.runtime].platform = ["kernel"]`; `automation/keel-analyzer/src/lib.rs:691` rejects any manifest platform dep not in that list. `crates/runtime` gaining `keel-adapter-kit` therefore REQUIRES adding `"keel-adapter-kit"` to `[allow.runtime].platform`, or `cargo xtask dep-rules` fails. This is a deliberate architecture decision (chosen by the owner), recorded as an ADR note in the plan's Task 1.

---

## File Structure
- **Create** `crates/runtime/src/supervisor/mod.rs` — `TaskSupervisor`, `TaskSpec`, `RestartPolicy`, `SupervisorError`, `SupervisedOutcome`.
- **Modify** `crates/runtime/src/lib.rs` — add `pub mod supervisor;`.
- **Modify** `crates/runtime/Cargo.toml` — add `keel-adapter-kit = { workspace = true }`.
- **Modify** `deps-policy.toml` — add `keel-adapter-kit` to `[allow.runtime].platform`.
- **Test** `crates/runtime/tests/supervisor.rs` — panic isolation, restart-within-budget, breaker opens, shutdown cancels.

---

### Task 1: Dependency + policy amendment (make the edge legal)

**Files:**
- Modify: `crates/runtime/Cargo.toml`
- Modify: `deps-policy.toml`
- Create: `docs/architecture/adr/ADR-supervisor-dep-runtime-adapter-kit.md` (short) — *or* append to the L14 RFC; per repo convention put it under `docs/architecture/`.

- [ ] **Step 1: Add the dependency**

In `crates/runtime/Cargo.toml` `[dependencies]`, add:
```toml
keel-adapter-kit = { workspace = true }
```

- [ ] **Step 2: Amend the policy**

In `deps-policy.toml`, find `[allow.runtime]` and extend its `platform` array:
```toml
platform = ["kernel", "keel-adapter-kit"]
```
Add a comment above it: `# ADR-supervisor: the task supervisor reuses the resilience primitives (RetryPolicy/CircuitBreaker/RetryBudget) which live in keel-adapter-kit, rather than duplicating them.`

- [ ] **Step 3: Run the gate — expect it to PASS now** (before the amendment it would fail at analyzer:691):
`cargo xtask dep-rules 2>&1 | tail -5`
(Use the prebuilt binary: `"$HOME/.cache/kelson/xtask-build/debug/xtask" dep-rules`.) Expect the `classes:`/`dep-rules` lines clean. If it reports `keel-adapter-kit not allowed for runtime`, the policy edit did not take.

- [ ] **Step 4: Write a short ADR** — create `docs/architecture/adr/ADR-supervisor-dep-runtime-adapter-kit.md`:
```markdown
# ADR — Task supervisor lives in crates/runtime and may use keel-adapter-kit

Status: ACCEPTED (owner decision, 2026-12-06)

## Context
The L14 supervisor composes RetryPolicy/CircuitBreaker/RetryBudget from
keel-adapter-kit. deps-policy allowed `runtime` only `kernel`.

## Decision
Add `keel-adapter-kit` to `[allow.runtime].platform`. The supervisor stays in
System 3 (runtime) because it supervises runtime tasks; it reuses the existing
resilience primitives instead of duplicating them.

## Consequence
One new upward edge runtime -> keel-adapter-kit (an `adapter-support` class
crate with no back-edge to runtime, so no cycle). Guarded by `xtask dep-rules`.
```

- [ ] **Step 5: Commit**
```bash
git add crates/runtime/Cargo.toml Cargo.lock deps-policy.toml docs/architecture/adr/ADR-supervisor-dep-runtime-adapter-kit.md
git commit -m "chore(runtime): allow keel-adapter-kit dep for the task supervisor (ADR)"
```

---

### Task 2: RestartPolicy + panic isolation core

**Files:**
- Create: `crates/runtime/src/supervisor/mod.rs`
- Modify: `crates/runtime/src/lib.rs`
- Test: `crates/runtime/tests/supervisor.rs`

- [ ] **Step 1: Write the failing test** — create `crates/runtime/tests/supervisor.rs`:
```rust
use runtime::supervisor::{RestartPolicy, TaskSupervisor};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn a_panicking_task_is_isolated_and_not_restarted() {
    let attempts = Arc::new(AtomicU32::new(0));
    let mut sup = TaskSupervisor::new(RestartPolicy::default());
    let a = attempts.clone();
    sup.spawn("boom", move || {
        let a = a.clone();
        async move {
            a.fetch_add(1, Ordering::SeqCst);
            panic!("kaboom");
        }
    });
    let report = sup.run_until_idle(Duration::from_millis(200)).await;
    assert_eq!(
        attempts.load(Ordering::SeqCst),
        1,
        "a panic is terminal for the task: run once, not restarted"
    );
    assert_eq!(report.panicked, vec!["boom".to_string()]);
}
```

- [ ] **Step 2: Run — expect FAIL** (`no module supervisor`). Timeout 600000 ms:
`cargo test -p runtime --offline --test supervisor`

- [ ] **Step 3: Implement.** Create `crates/runtime/src/supervisor/mod.rs`. This is the complete, `futures`-free form — panics are caught by the *inner* `tokio::spawn` (its `JoinError::is_panic()`), and the outer `JoinSet` only ever sees an outcome that is never a panic:

```rust
//! Task supervisor (L14 Gap A): owns spawned tasks, isolates panics, applies a
//! restart policy, and shuts down deterministically. Drives keel-adapter-kit
//! resilience primitives; it does not reimplement retrying.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;
use tokio::task::JoinSet;

#[derive(Debug, Clone)]
pub struct RestartPolicy {
    pub max_restarts: u32,
    pub window: Duration,
    pub backoff: Duration,
}

impl Default for RestartPolicy {
    fn default() -> Self {
        Self { max_restarts: 3, window: Duration::from_secs(60), backoff: Duration::from_millis(50) }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SupervisorReport {
    pub completed: Vec<String>,
    pub panicked: Vec<String>,
    pub restarted: Vec<String>,
    pub exhausted: Vec<String>,
}

type TaskFn = Arc<dyn Fn() -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

pub struct TaskSupervisor {
    policy: RestartPolicy,
    tasks: Vec<(String, TaskFn)>,
    shutdown: Arc<Notify>,
}

impl TaskSupervisor {
    pub fn new(policy: RestartPolicy) -> Self {
        Self { policy, tasks: Vec::new(), shutdown: Arc::new(Notify::new()) }
    }

    pub fn spawn<F, Fut>(&mut self, name: impl Into<String>, f: F)
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.tasks.push((name.into(), Arc::new(move || Box::pin(f()))));
    }

    /// Stop all running tasks promptly. `run_until_idle` returns shortly after.
    pub fn shutdown(&self) {
        self.shutdown.notify_waiters();
    }

    /// Run every task once. A completed task is `completed`; a panic (inner
    /// spawn's JoinError) is isolated and recorded `panicked` — never
    /// restarted, never crashing the supervisor.
    pub async fn run_until_idle(&mut self, idle: Duration) -> SupervisorReport {
        let mut report = SupervisorReport::default();
        let mut set: JoinSet<(String, bool)> = JoinSet::new();
        for (name, f) in &self.tasks {
            let name = name.clone();
            let task = f();
            set.spawn(async move {
                // Inner spawn isolates a panic into a JoinError.
                match tokio::spawn(task).await {
                    Ok(()) => (name, false),
                    Err(e) => (name, e.is_panic()),
                }
            });
        }
        let deadline = tokio::time::sleep(idle);
        let shutdown = self.shutdown.notified();
        tokio::pin!(deadline, shutdown);
        loop {
            tokio::select! {
                _ = &mut deadline => break,
                _ = &mut shutdown => break,
                joined = set.join_next() => match joined {
                    Some(Ok((name, false))) => report.completed.push(name),
                    Some(Ok((name, true))) => report.panicked.push(name),
                    Some(Err(_)) | None => break,
                },
            }
        }
        set.abort_all();
        report
    }
}
```

Then add `pub mod supervisor;` to `crates/runtime/src/lib.rs`.

- [ ] **Step 4: Run — expect PASS** (`a_panicking_task_is_isolated_and_not_restarted`).

- [ ] **Step 5: Commit**
```bash
git add crates/runtime/src/supervisor/mod.rs crates/runtime/src/lib.rs crates/runtime/tests/supervisor.rs
git commit -m "feat(runtime): TaskSupervisor with panic isolation"
```

---

### Task 3: Restart within budget + breaker opens on repeated failure

**Files:**
- Modify: `crates/runtime/src/supervisor/mod.rs`
- Test: `crates/runtime/tests/supervisor.rs`

- [ ] **Step 1: Write the failing tests** — append:
```rust
use keel_adapter_kit::resilience::CircuitBreaker;

#[tokio::test]
async fn transient_failure_is_restarted_up_to_budget_then_exhausts() {
    let attempts = Arc::new(AtomicU32::new(0));
    let mut sup = TaskSupervisor::new(RestartPolicy {
        max_restarts: 2,
        window: Duration::from_secs(60),
        backoff: Duration::from_millis(1),
    });
    let a = attempts.clone();
    // A task that always fails transiently.
    sup.spawn_fallible("flaky", move || {
        let a = a.clone();
        async move { a.fetch_add(1, Ordering::SeqCst); Err(()) }
    });
    let report = sup.run_fallible(Duration::from_millis(500)).await;
    assert_eq!(attempts.load(Ordering::SeqCst), 3, "1 initial + 2 restarts");
    assert_eq!(report.exhausted, vec!["flaky".to_string()]);
}

#[test]
fn breaker_opens_after_threshold() {
    let b = CircuitBreaker::new(2, Duration::from_secs(30)).unwrap();
    let p1 = b.try_acquire().unwrap();
    b.record_failure(p1);
    let p2 = b.try_acquire().unwrap();
    b.record_failure(p2);
    assert!(matches!(b.state(), keel_adapter_kit::resilience::BreakerState::Open));
    assert!(b.try_acquire().is_err(), "open breaker refuses");
}
```

- [ ] **Step 2: Run — expect FAIL** (`no method spawn_fallible/run_fallible`).

- [ ] **Step 3: Implement.** Add a fallible variant. Same panic technique as Task 2: run the attempt via inner `tokio::spawn` and read `JoinError`. Add a `fallible: Vec<(String, FallibleTaskFn)>` field (init `Vec::new()` in `new`), `use keel_adapter_kit::resilience::CircuitBreaker;` at top.

```rust
type FallibleTaskFn =
    Arc<dyn Fn() -> Pin<Box<dyn Future<Output = Result<(), ()>> + Send>> + Send + Sync>;

impl TaskSupervisor {
    pub fn spawn_fallible<F, Fut>(&mut self, name: impl Into<String>, f: F)
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), ()>> + Send + 'static,
    {
        self.fallible.push((name.into(), Arc::new(move || Box::pin(f()))));
    }

    /// Run fallible tasks: initial attempt + up to `max_restarts` restarts, each
    /// gated by a per-task CircuitBreaker. A spent budget records `exhausted`.
    pub async fn run_fallible(&mut self, _idle: Duration) -> SupervisorReport {
        let mut report = SupervisorReport::default();
        for (name, f) in std::mem::take(&mut self.fallible) {
            let breaker = CircuitBreaker::new(self.policy.max_restarts.max(1), Duration::from_secs(30))
                .expect("valid breaker");
            let mut restarts = 0u32;
            loop {
                let permit = match breaker.try_acquire() {
                    Ok(p) => p,
                    Err(_) => { report.exhausted.push(name.clone()); break; }
                };
                tokio::time::sleep(self.policy.backoff).await;
                // Inner spawn isolates a panic; JoinError discriminates it.
                match tokio::spawn(f()).await {
                    Ok(Ok(())) => { breaker.record_success(permit); report.completed.push(name.clone()); break; }
                    Ok(Err(())) => {
                        breaker.record_failure(permit);
                        if restarts < self.policy.max_restarts {
                            restarts += 1;
                            report.restarted.push(name.clone());
                            continue;
                        }
                        report.exhausted.push(name.clone());
                        break;
                    }
                    Err(e) if e.is_panic() => { report.panicked.push(name.clone()); break; }
                    Err(_) => { report.panicked.push(name.clone()); break; }
                }
            }
        }
        report
    }
}
```
Add a `fallible: Vec<(String, FallibleTaskFn)>` field to `TaskSupervisor` (init `Vec::new()` in `new`). The `.catch_unwind_join()` is shorthand — implement per the real panic strategy you chose in Task 2 (nested `tokio::spawn` returning `Result<Result<(),()>,JoinError>`, mapped to the three arms). If `idle` is unused in this variant, drop the parameter and the argument in the test, or use it as a per-task timeout.

> **Verify against the compiler and adjust minimally.** The intent: initial attempt + up to `max_restarts` restarts = `max_restarts + 1` total attempts before `exhausted`; breaker opens at the threshold. Use the same panic mechanism as Task 2 — do not duplicate two different panic strategies.

- [ ] **Step 4: Run — expect PASS** (both new tests).

- [ ] **Step 5: Commit**
```bash
git add crates/runtime/src/supervisor/mod.rs crates/runtime/tests/supervisor.rs
git commit -m "feat(runtime): supervised restart within budget + breaker exhaustion"
```

---

### Task 4: Deterministic shutdown + full verification

- [ ] **Step 1: Write the failing test** — `shutdown()` ends a long run promptly. `TaskSupervisor::shutdown()` (an `Arc<Notify>` flipped in Task 2) is already implemented, so this task only proves it:
```rust
#[tokio::test]
async fn shutdown_ends_a_long_run_promptly() {
    use std::sync::Arc;
    let mut sup = TaskSupervisor::new(RestartPolicy::default());
    sup.spawn("forever", || async { std::future::pending::<()>().await });
    // run_until_idle would wait the full 30s idle; capture the shutdown signal
    // and fire it from another task after 20ms.
    let sig = sup.shutdown_handle();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(20)).await;
        sig.notify_waiters();
    });
    let report = tokio::time::timeout(Duration::from_millis(500), sup.run_until_idle(Duration::from_secs(30)))
        .await
        .expect("supervisor stopped promptly on shutdown");
    assert!(report.completed.is_empty());
}
```
> This requires Task 2 to also expose `shutdown_handle(&self) -> Arc<Notify>` (returning `Arc::clone(&self.shutdown)`). Add it in Task 2 if you are writing Task 2 fresh; if Task 2 already committed without it, add it here (one method) — no design change.

- [ ] **Step 2–4:** The `shutdown`/`Notify` signal already exists from Task 2; if `shutdown_handle` is missing, add it. Run to green.

- [ ] **Step 5: Full verification**
```
cargo test -p runtime --offline --test supervisor        # all pass
cargo xtask dep-rules                                    # clean (policy amendment holds)
cargo check -p keel --offline                            # Finished
python scripts/consumer_audit.py                         # violations=0
```
And confirm `crates/kernel` still has no infra (unchanged).

- [ ] **Step 6: Update the RFC** — `docs/superpowers/specs/2026-12-06-l14-platform-runtime-reconciliation.md`, Gap A → `IMPLEMENTED: crates/runtime/src/supervisor/ (this plan)`.

- [ ] **Step 7: Commit**
```bash
git add -A
git commit -m "feat(runtime): supervisor shutdown + full verification (L14 Gap A)"
```

---

## Self-Review
- **Spec coverage:** implements Gap A — a supervisor that owns a task set, isolates panics, restarts within a budget, opens a breaker, and shuts down. Reuses `keel-adapter-kit` primitives.
- **Policy:** the one legal-architecture change (runtime → keel-adapter-kit) is explicit in Task 1 with the exact `deps-policy.toml` edit and the `analyzer:691` reason; guarded by `xtask dep-rules`.
- **Type consistency:** `RestartPolicy`, `SupervisorReport{completed,panicked,restarted,exhausted}`, `TaskSupervisor::{new,spawn,spawn_fallible,run_until_idle,run_fallible,shutdown}` used consistently.
- **Honest risk, not a placeholder:** the plan uses only primitives that exist (`tokio` macros/rt/sync/time; no `futures`, no `tokio-util` — verified). Panic isolation uses an inner `tokio::spawn` + `JoinError::is_panic`; shutdown uses `tokio::sync::Notify`. The implementer may still need small signature adjustments to satisfy the compiler; the plan gives one concrete form, not alternatives.
- **Out of scope:** process (OS) supervision, per-tenant scheduling fairness, durable restart across process death (that's the queue's job) — the doc itself separates these.
