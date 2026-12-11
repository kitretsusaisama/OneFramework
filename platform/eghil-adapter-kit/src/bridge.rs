//! Single sync-port async bridge (`P5.1.2`, ADR-0048).
//!
//! Never calls `tokio::task::block_in_place` (which panics on `current_thread`
//! runtimes). All bridged futures execute on a dedicated, rebuildable
//! multi-thread Tokio runtime owned by this module, with per-job panic
//! isolation (`spawn` + `block_on(join)`).

use std::future::Future;
use std::pin::Pin;
use std::sync::{mpsc, Mutex};

type Job = Pin<Box<dyn Future<Output = ()> + Send>>;

struct Bridge {
    tx: mpsc::SyncSender<Job>,
}

static BRIDGE: Mutex<Option<Bridge>> = Mutex::new(None);

fn bridge_handle(label: &'static str) -> Bridge {
    let mut guard = BRIDGE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = guard.as_ref() {
        return Bridge {
            tx: existing.tx.clone(),
        };
    }
    let built = spawn_bridge(label);
    *guard = Some(Bridge {
        tx: built.tx.clone(),
    });
    built
}

fn spawn_bridge(label: &'static str) -> Bridge {
    let (tx, rx) = mpsc::sync_channel::<Job>(64);
    std::thread::Builder::new()
        .name(label.into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("eghil-adapter-kit bridge runtime");
            for job in rx {
                let handle = runtime.spawn(job);
                if runtime.block_on(handle).is_err() {
                    tracing::error!(bridge = label, "bridged job panicked; bridge stays alive");
                }
            }
        })
        .expect("eghil-adapter-kit bridge thread");
    Bridge { tx }
}

fn reset_bridge() {
    if let Ok(mut guard) = BRIDGE.lock() {
        *guard = None;
    }
}

impl Bridge {
    fn submit<T: Send + 'static>(&self, fut: impl Future<Output = T> + Send + 'static) -> T {
        let (done_tx, done_rx) = mpsc::sync_channel::<T>(1);
        let job: Job = Box::pin(async move {
            let out = fut.await;
            let _ = done_tx.send(out);
        });
        if self.tx.send(job).is_err() {
            reset_bridge();
            panic!("eghil-adapter-kit bridge disconnected");
        }
        match done_rx.recv() {
            Ok(out) => out,
            Err(_) => {
                reset_bridge();
                panic!("eghil-adapter-kit bridged job dropped without result");
            }
        }
    }
}

/// Run an async future to completion from synchronous code without ever
/// calling `block_in_place`. Safe on `current_thread`, `multi_thread`, and
/// non-Tokio threads.
pub fn block_on<T: Send + 'static>(fut: impl Future<Output = T> + Send + 'static) -> T {
    bridge_handle("eghil-adapter-bridge").submit(fut)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_thread_runtime_does_not_panic() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let val = rt.block_on(async { block_on(async { 42usize }) });
        assert_eq!(val, 42);
    }

    #[test]
    fn multi_thread_runtime_does_not_panic() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let val = rt.block_on(async { block_on(async { "ok" }) });
        assert_eq!(val, "ok");
    }

    #[test]
    fn outside_runtime_does_not_panic() {
        assert_eq!(block_on(async { 7u32 + 5 }), 12);
    }

    #[test]
    fn panic_in_future_isolates_and_keeps_bridge_alive() {
        let res = std::panic::catch_unwind(|| {
            block_on(async {
                panic!("boom");
            })
        });
        assert!(res.is_err());
        assert_eq!(block_on(async { 99u32 }), 99);
    }
}
