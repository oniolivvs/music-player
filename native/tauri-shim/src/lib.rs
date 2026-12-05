//! Minimal in-process shim replacing `tauri` for the pure native `eframe`/`egui`
//! build of Music Player. Lets `native/` include `src-tauri/src/*.rs` directly
//! with zero code duplication and zero WebView2 / wry / tao dependency.

pub use tauri_shim_macros::command;

use parking_lot::Mutex;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

/// Preserved app identifier — keeps 100% compatibility with existing user data
/// stored in `%APPDATA%\com.oniolivvs.musicplayer\`.
pub const IDENTIFIER: &str = "com.oniolivvs.musicplayer";

/// Optional isolated home directory for non-destructive testing (`MUSIC_PLAYER_HOME`).
pub fn test_home() -> Option<PathBuf> {
    static HOME: OnceLock<Option<PathBuf>> = OnceLock::new();
    HOME.get_or_init(|| {
        std::env::var_os("MUSIC_PLAYER_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    })
    .clone()
}

pub fn data_dir() -> Result<PathBuf, String> {
    if let Some(home) = test_home() {
        return Ok(home);
    }
    dirs::config_dir()
        .map(|d| d.join(IDENTIFIER))
        .ok_or_else(|| "AppData directory not found".to_string())
}

pub fn cache_dir() -> Result<PathBuf, String> {
    if let Some(home) = test_home() {
        return Ok(home.join("cache"));
    }
    dirs::cache_dir()
        .map(|d| d.join(IDENTIFIER))
        .ok_or_else(|| "LocalAppData directory not found".to_string())
}

#[derive(Clone, Copy, Default, Debug)]
pub struct AppHandle;

#[derive(Debug)]
pub struct State<'r, T: Send + Sync + 'static>(&'r T);

impl<'r, T: Send + Sync + 'static> State<'r, T> {
    pub fn from_ref(inner: &'r T) -> Self {
        Self(inner)
    }

    pub fn inner(&self) -> &'r T {
        self.0
    }
}

impl<'r, T: Send + Sync + 'static> Clone for State<'r, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<'r, T: Send + Sync + 'static> Copy for State<'r, T> {}

impl<'r, T: Send + Sync + 'static> Deref for State<'r, T> {
    type Target = T;
    fn deref(&self) -> &Self::Target {
        self.0
    }
}

pub struct PathResolver;

impl PathResolver {
    pub fn app_data_dir(&self) -> Result<PathBuf, String> {
        data_dir()
    }

    pub fn app_config_dir(&self) -> Result<PathBuf, String> {
        data_dir()
    }

    pub fn app_local_data_dir(&self) -> Result<PathBuf, String> {
        cache_dir()
    }

    pub fn app_cache_dir(&self) -> Result<PathBuf, String> {
        cache_dir()
    }

    pub fn app_log_dir(&self) -> Result<PathBuf, String> {
        data_dir()
    }
}

#[derive(Clone, Copy)]
pub struct RawHwnd(pub *mut c_void);

#[derive(Clone, Copy)]
pub struct WindowHandle(*mut c_void);

impl WindowHandle {
    pub fn hwnd(&self) -> Result<RawHwnd, String> {
        if self.0.is_null() {
            Err("window handle not initialized".into())
        } else {
            Ok(RawHwnd(self.0))
        }
    }
}

static MAIN_HWND: AtomicUsize = AtomicUsize::new(0);

pub fn set_main_hwnd(hwnd: *mut c_void) {
    MAIN_HWND.store(hwnd as usize, Ordering::Release);
}

pub fn main_hwnd() -> *mut c_void {
    MAIN_HWND.load(Ordering::Acquire) as *mut c_void
}

static STATE_MAP: OnceLock<Mutex<HashMap<TypeId, &'static (dyn Any + Send + Sync)>>> =
    OnceLock::new();

fn state_map() -> &'static Mutex<HashMap<TypeId, &'static (dyn Any + Send + Sync)>> {
    STATE_MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Register a singleton state accessible through `app.state::<T>()`.
/// Returns a `'static` reference for zero-overhead native usage.
pub fn manage<T: Send + Sync + 'static>(value: T) -> &'static T {
    let mut map = state_map().lock();
    let tid = TypeId::of::<T>();
    if let Some(existing) = map.get(&tid) {
        return existing
            .downcast_ref::<T>()
            .expect("type-map invariant");
    }
    let leaked: &'static T = Box::leak(Box::new(value));
    map.insert(tid, leaked);
    leaked
}

pub trait Manager {
    fn path(&self) -> PathResolver;
    fn state<T: Send + Sync + 'static>(&self) -> State<'_, T>;
    fn get_webview_window(&self, label: &str) -> Option<WindowHandle>;
}

impl Manager for AppHandle {
    fn path(&self) -> PathResolver {
        PathResolver
    }

    fn state<T: Send + Sync + 'static>(&self) -> State<'_, T> {
        let map = state_map().lock();
        let entry = map
            .get(&TypeId::of::<T>())
            .copied()
            .unwrap_or_else(|| panic!("unmanaged state: {}", std::any::type_name::<T>()));
        let r: &'static T = entry.downcast_ref::<T>().expect("type-map invariant");
        State(r)
    }

    fn get_webview_window(&self, _label: &str) -> Option<WindowHandle> {
        let ptr = main_hwnd();
        if ptr.is_null() {
            None
        } else {
            Some(WindowHandle(ptr))
        }
    }
}

pub type RepaintFn = Arc<dyn Fn() + Send + Sync>;

static EVENTS: Mutex<Vec<(String, serde_json::Value)>> = Mutex::new(Vec::new());
static REPAINT: OnceLock<RepaintFn> = OnceLock::new();

pub fn set_repaint_hook(hook: impl Fn() + Send + Sync + 'static) {
    let _ = REPAINT.set(Arc::new(hook));
}

pub fn request_repaint() {
    if let Some(hook) = REPAINT.get() {
        hook();
    }
}

pub fn drain_events() -> Vec<(String, serde_json::Value)> {
    std::mem::take(&mut *EVENTS.lock())
}

pub trait Emitter {
    fn emit<S: serde::Serialize>(&self, event: &str, payload: S) -> Result<(), String>;
}

impl Emitter for AppHandle {
    fn emit<S: serde::Serialize>(&self, event: &str, payload: S) -> Result<(), String> {
        let val = serde_json::to_value(payload).map_err(|e| e.to_string())?;
        EVENTS.lock().push((event.to_string(), val));
        request_repaint();
        Ok(())
    }
}

pub mod async_runtime {
    use std::future::Future;
    use std::sync::OnceLock;

    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

    pub fn handle() -> &'static tokio::runtime::Handle {
        RT.get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .thread_name("mp-worker")
                .enable_all()
                .build()
                .or_else(|_| {
                    tokio::runtime::Builder::new_multi_thread()
                        .worker_threads(2)
                        .thread_name("mp-worker")
                        .enable_all()
                        .build()
                })
                .or_else(|_| {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                })
                .expect("failed to initialize async runtime")
        })
        .handle()
    }

    pub fn spawn<F>(future: F) -> tokio::task::JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        handle().spawn(future)
    }

    pub fn spawn_blocking<F, R>(func: F) -> tokio::task::JoinHandle<R>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        handle().spawn_blocking(func)
    }

    pub fn block_on<F: Future>(future: F) -> F::Output {
        handle().block_on(future)
    }
}
