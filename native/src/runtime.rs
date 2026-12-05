//! Background async task helper backed by the shared tokio runtime in `tauri-shim`.
//! Never performs disk or network I/O on the egui window thread; wakes the UI
//! only when a task actually completes (zero idle GPU/CPU wake-ups).

use eframe::egui;
use parking_lot::Mutex;
use std::future::Future;
use std::sync::Arc;

pub fn handle() -> &'static tokio::runtime::Handle {
    tauri::async_runtime::handle()
}

pub struct Task<T> {
    slot: Arc<Mutex<Option<T>>>,
    value: Option<T>,
}

impl<T: Send + 'static> Task<T> {
    pub fn spawn<F>(ctx: &egui::Context, future: F) -> Self
    where
        F: Future<Output = T> + Send + 'static,
    {
        let slot = Arc::new(Mutex::new(None));
        let shared = slot.clone();
        let ctx = ctx.clone();
        handle().spawn(async move {
            let val = future.await;
            *shared.lock() = Some(val);
            ctx.request_repaint();
        });
        Self { slot, value: None }
    }

    pub fn blocking<F>(ctx: &egui::Context, work: F) -> Self
    where
        F: FnOnce() -> T + Send + 'static,
    {
        let slot = Arc::new(Mutex::new(None));
        let shared = slot.clone();
        let ctx = ctx.clone();
        handle().spawn(async move {
            match tokio::task::spawn_blocking(work).await {
                Ok(val) => {
                    *shared.lock() = Some(val);
                    ctx.request_repaint();
                }
                Err(err) => {
                    let _ = crate::diagnostics::record(
                        "error",
                        "runtime",
                        "blocking-task-failed",
                        &err.to_string(),
                    );
                    ctx.request_repaint();
                }
            }
        });
        Self { slot, value: None }
    }

    pub fn poll(&mut self) -> Option<&mut T> {
        if self.value.is_none() {
            self.value = self.slot.lock().take();
        }
        self.value.as_mut()
    }

    pub fn take(&mut self) -> Option<T> {
        self.poll();
        self.value.take()
    }
}

pub fn fire<F>(future: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    handle().spawn(future);
}
