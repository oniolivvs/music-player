//! Adaptive YouTube request governor, bounded TTL caches, and single-flight
//! request coalescing (zero external dependencies; works identically in both
//! `src-tauri` and `native`).
//!
//! Why separate lanes?
//! - YouTube rate-limits API metadata endpoints (`youtubei/v1/search`, `player`)
//!   far more aggressively than signed CDN audio chunks (`googlevideo.com`).
//! - Keeping `Search` and `Player` gently paced with randomized jitter while
//!   letting `MediaCdn` stream parallel byte-range chunks maximizes real-world
//!   throughput without triggering HTTP 429 or bot checks.
//! - On any HTTP 429 / 503 / `Retry-After` / bot signal, the governor applies
//!   AIMD backoff (exponential cooldown, wider spacing, lower download & chunk
//!   parallelism) and recovers smoothly after consecutive clean responses.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Logical traffic lane with independent concurrency limit & AIMD pacing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    /// Innertube search, playlist browse, channel browse (`youtubei/v1/search`, `browse`).
    Search,
    /// Innertube player resolution (`youtubei/v1/player` or `yt-dlp` fallback).
    Player,
    /// Signed CDN media byte-range fetches (`googlevideo.com`).
    MediaCdn,
}

/// Read-only status snapshot displayed subtly in Downloads drawer & YouTube views.
#[derive(Clone, Copy, Debug, Default)]
pub struct YtGovernorSnapshot {
    /// Highest active rate-limit cooldown remaining across all lanes (seconds).
    pub cooldown_secs: u64,
    /// Total rate-limit / 429 / 503 / bot signals absorbed this session.
    pub rate_limit_hits: u64,
    /// Total requests served instantly from in-memory TTL caches.
    pub cache_hits: u64,
    /// Total upstream API calls (Search + Player) executed this session.
    pub api_calls: u64,
    /// Duration of the most recent unified/video YouTube search (ms).
    pub last_search_ms: u32,
    /// Whether the most recent YouTube search hit the local TTL cache.
    pub last_search_cached: bool,
    /// Smoothed/latest download throughput in bytes per second (`0` if none yet).
    pub last_dl_bps: u64,
    /// Current parallel chunk cap per track (`4` healthy → `2`/`1` under pressure).
    pub cdn_chunk_cap: usize,
    /// Current adaptive download concurrency ceiling (`6` healthy → `1` under pressure).
    pub adaptive_dl_cap: usize,
}

pub const MAX_DL_CONCURRENCY: usize = 6;
pub const MAX_CDN_CHUNKS_PER_TRACK: usize = 4;
pub const CDN_CHUNK_BYTES: u64 = 1_572_864; // 1.5 MiB (matches mobile/Quest ExoPlayer range size)
pub const MIN_PARALLEL_BYTES: u64 = 1_048_576; // <= 1 MiB downloads in 1 single GET

// ─── Rate-limit classification & jitter ─────────────────────────────────────

pub fn is_rate_limit_status(status: u16) -> bool {
    status == 429 || status == 503
}

pub fn is_bot_check_error(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("confirm you're not a bot")
        || m.contains("confirm you\u{2019}re not a bot")
        || m.contains("login_required")
}

pub fn is_rate_limit_error(msg: &str) -> bool {
    if is_bot_check_error(msg) {
        return true;
    }
    let m = msg.to_ascii_lowercase();
    const PATTERNS: [&str; 10] = [
        "http 429",
        "status 429",
        "status code 429",
        "error 429",
        " 429 ",
        "too many requests",
        "rate limit",
        "rate-limit",
        "quota exceeded",
        "service unavailable",
    ];
    if PATTERNS.iter().any(|p| m.contains(p)) {
        return true;
    }
    m.starts_with("429") || m.ends_with("429") || m.contains("http 503") || m.contains("status 503")
}

/// Parse a numeric `Retry-After: <seconds>` HTTP header, clamped to `1..=120 s`.
pub fn parse_retry_after_secs(header: Option<&str>) -> Option<u64> {
    let raw = header?.trim();
    if raw.is_empty() {
        return None;
    }
    raw.parse::<u64>().ok().map(|s| s.clamp(1, 120))
}

/// Fast non-cryptographic xorshift64 jitter in `0..=max_ms` to desynchronize callers.
pub fn jitter_ms(max_ms: u64) -> u64 {
    if max_ms == 0 {
        return 0;
    }
    static SEED: OnceLock<AtomicU64> = OnceLock::new();
    let cell = SEED.get_or_init(|| {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        AtomicU64::new((nanos ^ ((std::process::id() as u64) << 32)).max(1))
    });
    let mut x = cell.load(Ordering::Relaxed);
    loop {
        let mut next = x;
        next ^= next << 13;
        next ^= next >> 7;
        next ^= next << 17;
        match cell.compare_exchange_weak(x, next.max(1), Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return next % (max_ms + 1),
            Err(cur) => x = cur,
        }
    }
}

/// Sleep off the async executor without adding a direct `tokio` dependency to `src-tauri`.
pub async fn sleep_async(dur: Duration) {
    if dur.is_zero() {
        return;
    }
    let _ = tauri::async_runtime::spawn_blocking(move || std::thread::sleep(dur)).await;
}

// ─── Cancellation-safe async FIFO semaphore (pure std) ──────────────────────

struct WaitNode {
    granted: AtomicBool,
    cancelled: AtomicBool,
    waker: Mutex<Option<Waker>>,
}

struct SemInner {
    permits: usize,
    waiters: VecDeque<Arc<WaitNode>>,
}

pub struct AsyncSemaphore {
    inner: Arc<Mutex<SemInner>>,
}

pub struct SemaphorePermit {
    inner: Arc<Mutex<SemInner>>,
}

impl Drop for SemaphorePermit {
    fn drop(&mut self) {
        release_one(&self.inner);
    }
}

fn release_one(inner: &Arc<Mutex<SemInner>>) {
    let mut wake: Option<Waker> = None;
    {
        let mut st = inner.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match st.waiters.pop_front() {
                Some(node) => {
                    if node.cancelled.load(Ordering::Acquire) {
                        continue;
                    }
                    node.granted.store(true, Ordering::Release);
                    wake = node.waker.lock().unwrap_or_else(|e| e.into_inner()).take();
                    break;
                }
                None => {
                    st.permits += 1;
                    break;
                }
            }
        }
    }
    if let Some(w) = wake {
        w.wake();
    }
}

struct AcquireFuture {
    inner: Arc<Mutex<SemInner>>,
    node: Option<Arc<WaitNode>>,
    completed: bool,
}

impl Future for AcquireFuture {
    type Output = SemaphorePermit;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        if let Some(node) = self.node.as_ref() {
            if node.granted.load(Ordering::Acquire) {
                self.completed = true;
                return Poll::Ready(SemaphorePermit { inner: self.inner.clone() });
            }
            *node.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(cx.waker().clone());
            // Re-check after storing waker to prevent lost wakeup.
            if node.granted.load(Ordering::Acquire) {
                self.completed = true;
                return Poll::Ready(SemaphorePermit { inner: self.inner.clone() });
            }
            return Poll::Pending;
        }
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if st.permits > 0 && st.waiters.is_empty() {
            st.permits -= 1;
            drop(st);
            self.completed = true;
            return Poll::Ready(SemaphorePermit { inner: self.inner.clone() });
        }
        let node = Arc::new(WaitNode {
            granted: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            waker: Mutex::new(Some(cx.waker().clone())),
        });
        st.waiters.push_back(node.clone());
        drop(st);
        self.node = Some(node);
        Poll::Pending
    }
}

impl Drop for AcquireFuture {
    fn drop(&mut self) {
        if self.completed {
            return;
        }
        if let Some(node) = self.node.take() {
            let mut return_permit = false;
            {
                let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                node.cancelled.store(true, Ordering::Release);
                if node.granted.load(Ordering::Acquire) {
                    return_permit = true;
                } else {
                    st.waiters.retain(|w| !Arc::ptr_eq(w, &node));
                }
            }
            if return_permit {
                release_one(&self.inner);
            }
        }
    }
}

impl AsyncSemaphore {
    pub fn new(permits: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(SemInner {
                permits: permits.max(1),
                waiters: VecDeque::new(),
            })),
        }
    }

    pub fn acquire(&self) -> impl Future<Output = SemaphorePermit> {
        AcquireFuture {
            inner: self.inner.clone(),
            node: None,
            completed: false,
        }
    }

    pub fn try_acquire(&self) -> Option<SemaphorePermit> {
        let mut st = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if st.permits > 0 && st.waiters.is_empty() {
            st.permits -= 1;
            Some(SemaphorePermit { inner: self.inner.clone() })
        } else {
            None
        }
    }
}

// ─── Bounded in-memory TTL cache ────────────────────────────────────────────

pub struct TtlCache<V> {
    max_entries: usize,
    entries: Mutex<HashMap<String, (Instant, V)>>,
}

impl<V: Clone> TtlCache<V> {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(8),
            entries: Mutex::new(HashMap::new()),
        }
    }

    pub fn get(&self, key: &str, ttl: Duration) -> Option<V> {
        let map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        let (at, val) = map.get(key)?;
        if at.elapsed() < ttl {
            record_cache_hit();
            Some(val.clone())
        } else {
            None
        }
    }

    pub fn insert(&self, key: String, val: V, ttl: Duration) {
        let mut map = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= self.max_entries && !map.contains_key(&key) {
            map.retain(|_, (at, _)| at.elapsed() < ttl);
            while map.len() >= self.max_entries {
                if let Some(oldest) = map.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) {
                    map.remove(&oldest);
                } else {
                    break;
                }
            }
        }
        map.insert(key, (Instant::now(), val));
    }

    pub fn remove(&self, key: &str) {
        self.entries.lock().unwrap_or_else(|e| e.into_inner()).remove(key);
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.entries.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

/// Normalize search/query strings for reliable cache & single-flight hits.
pub fn norm_query_key(q: &str) -> String {
    q.split_whitespace()
        .map(|w| w.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

// ─── Single-flight async coalescer (deduplicates concurrent identical calls) ─

enum FlightState<T> {
    Pending(Vec<Waker>),
    Done(Result<T, String>),
}

struct FlightSlot<T> {
    state: Mutex<FlightState<T>>,
}

struct FlightWaitFuture<T> {
    slot: Arc<FlightSlot<T>>,
}

impl<T: Clone> Future for FlightWaitFuture<T> {
    type Output = Result<T, String>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let mut st = self.slot.state.lock().unwrap_or_else(|e| e.into_inner());
        match &mut *st {
            FlightState::Done(res) => Poll::Ready(res.clone()),
            FlightState::Pending(wakers) => {
                if !wakers.iter().any(|w| w.will_wake(cx.waker())) {
                    wakers.push(cx.waker().clone());
                }
                Poll::Pending
            }
        }
    }
}

struct FlightLeaderGuard<'a, T> {
    map: &'a Mutex<HashMap<String, Arc<FlightSlot<T>>>>,
    key: String,
    slot: Arc<FlightSlot<T>>,
    finished: bool,
}

impl<T> FlightLeaderGuard<'_, T> {
    fn complete(mut self, res: Result<T, String>) -> Result<T, String>
    where
        T: Clone,
    {
        self.finished = true;
        self.map.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.key);
        let wakers = {
            let mut st = self.slot.state.lock().unwrap_or_else(|e| e.into_inner());
            let prev = std::mem::replace(&mut *st, FlightState::Done(res.clone()));
            match prev {
                FlightState::Pending(w) => w,
                FlightState::Done(_) => Vec::new(),
            }
        };
        for w in wakers {
            w.wake();
        }
        res
    }
}

impl<T> Drop for FlightLeaderGuard<'_, T> {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        // Leader was cancelled/dropped: unblock any waiting followers cleanly.
        self.map.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.key);
        let wakers = {
            let mut st = self.slot.state.lock().unwrap_or_else(|e| e.into_inner());
            let prev = std::mem::replace(
                &mut *st,
                FlightState::Done(Err("in-flight request cancelled".into())),
            );
            match prev {
                FlightState::Pending(w) => w,
                FlightState::Done(_) => Vec::new(),
            }
        };
        for w in wakers {
            w.wake();
        }
    }
}

/// Ensures only one upstream request per `key` runs at a time; concurrent
/// callers await the leader's result instead of sending duplicate traffic.
pub struct SingleFlight<T> {
    in_flight: Mutex<HashMap<String, Arc<FlightSlot<T>>>>,
}

impl<T: Clone + Send + 'static> SingleFlight<T> {
    pub fn new() -> Self {
        Self {
            in_flight: Mutex::new(HashMap::new()),
        }
    }

    pub async fn run<F, Fut>(&self, key: &str, f: F) -> Result<T, String>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, String>>,
    {
        let existing = {
            let mut map = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(slot) = map.get(key) {
                Ok(slot.clone())
            } else {
                let slot = Arc::new(FlightSlot {
                    state: Mutex::new(FlightState::Pending(Vec::new())),
                });
                map.insert(key.to_string(), slot.clone());
                Err(slot)
            }
        };
        match existing {
            Ok(slot) => {
                record_cache_hit();
                FlightWaitFuture { slot }.await
            }
            Err(slot) => {
                let guard = FlightLeaderGuard {
                    map: &self.in_flight,
                    key: key.to_string(),
                    slot,
                    finished: false,
                };
                let res = f().await;
                guard.complete(res)
            }
        }
    }
}

// ─── Per-lane AIMD pacer & global governor state ────────────────────────────

struct LaneState {
    nominal_gap_ms: u64,
    max_gap_ms: u64,
    jitter_ms: u64,
    base_cooldown_ms: u64,
    max_cooldown_ms: u64,
    recover_after: u32,
    current_gap_ms: u64,
    ok_streak: u32,
    rl_streak: u32,
    next_slot: Instant,
    cooldown_until: Instant,
    last_warn_log: Option<Instant>,
}

impl LaneState {
    fn new(
        nominal_gap_ms: u64,
        max_gap_ms: u64,
        jitter_ms: u64,
        base_cooldown_ms: u64,
        max_cooldown_ms: u64,
        recover_after: u32,
    ) -> Self {
        let now = Instant::now();
        Self {
            nominal_gap_ms,
            max_gap_ms,
            jitter_ms,
            base_cooldown_ms,
            max_cooldown_ms,
            recover_after,
            current_gap_ms: nominal_gap_ms,
            ok_streak: 0,
            rl_streak: 0,
            next_slot: now,
            cooldown_until: now,
            last_warn_log: None,
        }
    }

    fn reserve_wait(&mut self, now: Instant) -> Duration {
        let ready = self.next_slot.max(self.cooldown_until);
        let start = now.max(ready);
        let jit = if self.current_gap_ms > 0 { jitter_ms(self.jitter_ms) } else { 0 };
        self.next_slot = start + Duration::from_millis(self.current_gap_ms + jit);
        start.saturating_duration_since(now)
    }

    fn on_success(&mut self) -> bool {
        self.ok_streak = self.ok_streak.saturating_add(1);
        if self.ok_streak >= self.recover_after {
            self.ok_streak = 0;
            self.rl_streak = self.rl_streak.saturating_sub(1);
            if self.current_gap_ms > self.nominal_gap_ms {
                let decayed = (self.current_gap_ms * 4) / 5;
                self.current_gap_ms = if decayed <= self.nominal_gap_ms + 15 {
                    self.nominal_gap_ms
                } else {
                    decayed
                };
            }
            return true;
        }
        false
    }

    /// Record a rate-limit / 429 / bot-check hit.
    /// Returns `(wait_duration, escalated, should_log)`.
    /// Concurrent hits arriving while an active cooldown is already in progress
    /// coalesce into the existing window (preventing parallel workers from
    /// snowballing `rl_streak` and collapsing concurrency to 1 in a single wave).
    fn on_rate_limit(&mut self, now: Instant, retry_after_secs: Option<u64>) -> (Duration, bool, bool) {
        self.ok_streak = 0;
        let header_ms = retry_after_secs.map(|s| s.saturating_mul(1000)).unwrap_or(0);
        let active_remaining = self.cooldown_until.saturating_duration_since(now);
        if !active_remaining.is_zero() {
            if header_ms > active_remaining.as_millis() as u64 {
                let wait_ms = header_ms.min(self.max_cooldown_ms) + jitter_ms(400);
                self.cooldown_until = now + Duration::from_millis(wait_ms);
                return (Duration::from_millis(wait_ms), false, false);
            }
            return (active_remaining, false, false);
        }
        self.rl_streak = self.rl_streak.saturating_add(1).min(8);
        let exp = 1u64 << (self.rl_streak - 1).min(4);
        let computed = self.base_cooldown_ms.saturating_mul(exp).min(self.max_cooldown_ms);
        let wait_ms = computed.max(header_ms).min(self.max_cooldown_ms) + jitter_ms(600);
        let until = now + Duration::from_millis(wait_ms);
        if until > self.cooldown_until {
            self.cooldown_until = until;
        }
        let base_gap = self.current_gap_ms.max(self.nominal_gap_ms).max(320);
        self.current_gap_ms = base_gap.saturating_mul(2).min(self.max_gap_ms);
        let should_log = self
            .last_warn_log
            .map(|t| t.elapsed() >= Duration::from_secs(10))
            .unwrap_or(true);
        if should_log {
            self.last_warn_log = Some(now);
        }
        (Duration::from_millis(wait_ms), true, should_log)
    }

    fn remaining_cooldown(&self, now: Instant) -> Duration {
        self.cooldown_until.saturating_duration_since(now)
    }
}

struct LaneBucket {
    sem: AsyncSemaphore,
    state: Mutex<LaneState>,
}

pub struct Governor {
    search: LaneBucket,
    player: LaneBucket,
    cdn: LaneBucket,
    adaptive_dl_cap: AtomicUsize,
    dl_ok_streak: AtomicUsize,
    cdn_chunk_cap: AtomicUsize,
    rate_limit_hits: AtomicU64,
    cache_hits: AtomicU64,
    api_calls: AtomicU64,
    last_search_ms: AtomicU64,
    last_search_cached: AtomicBool,
    last_dl_bps: AtomicU64,
}

impl Governor {
    fn new() -> Self {
        Self {
            search: LaneBucket {
                sem: AsyncSemaphore::new(3),
                state: Mutex::new(LaneState::new(110, 6_000, 75, 3_000, 40_000, 5)),
            },
            player: LaneBucket {
                sem: AsyncSemaphore::new(2),
                state: Mutex::new(LaneState::new(320, 8_000, 180, 3_500, 45_000, 4)),
            },
            cdn: LaneBucket {
                sem: AsyncSemaphore::new(12),
                state: Mutex::new(LaneState::new(0, 4_000, 35, 2_000, 25_000, 8)),
            },
            adaptive_dl_cap: AtomicUsize::new(MAX_DL_CONCURRENCY),
            dl_ok_streak: AtomicUsize::new(0),
            cdn_chunk_cap: AtomicUsize::new(MAX_CDN_CHUNKS_PER_TRACK),
            rate_limit_hits: AtomicU64::new(0),
            cache_hits: AtomicU64::new(0),
            api_calls: AtomicU64::new(0),
            last_search_ms: AtomicU64::new(0),
            last_search_cached: AtomicBool::new(false),
            last_dl_bps: AtomicU64::new(0),
        }
    }

    fn bucket(&self, lane: Lane) -> &LaneBucket {
        match lane {
            Lane::Search => &self.search,
            Lane::Player => &self.player,
            Lane::MediaCdn => &self.cdn,
        }
    }

    pub async fn acquire(&self, lane: Lane) -> SemaphorePermit {
        let b = self.bucket(lane);
        let permit = b.sem.acquire().await;
        let wait = {
            let mut st = b.state.lock().unwrap_or_else(|e| e.into_inner());
            st.reserve_wait(Instant::now())
        };
        if !wait.is_zero() {
            sleep_async(wait).await;
        }
        if matches!(lane, Lane::Search | Lane::Player) {
            self.api_calls.fetch_add(1, Ordering::Relaxed);
        }
        permit
    }

    /// Blocking pace reservation for `spawn_blocking` workers (`yt-dlp` fallback).
    pub fn wait_blocking(&self, lane: Lane) {
        let b = self.bucket(lane);
        let wait = {
            let mut st = b.state.lock().unwrap_or_else(|e| e.into_inner());
            st.reserve_wait(Instant::now())
        };
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
        if matches!(lane, Lane::Search | Lane::Player) {
            self.api_calls.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn record_success(&self, lane: Lane) {
        let step_up = self
            .bucket(lane)
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_success();
        if step_up && lane == Lane::MediaCdn {
            atomic_update_usize(&self.cdn_chunk_cap, |c| (c < MAX_CDN_CHUNKS_PER_TRACK).then_some(c + 1));
        }
    }

    pub fn record_rate_limit(&self, lane: Lane, retry_after_secs: Option<u64>, detail: &str) -> Duration {
        self.record_rate_limit_at(lane, Instant::now(), retry_after_secs, detail)
    }

    fn record_rate_limit_at(
        &self,
        lane: Lane,
        now: Instant,
        retry_after_secs: Option<u64>,
        detail: &str,
    ) -> Duration {
        self.rate_limit_hits.fetch_add(1, Ordering::Relaxed);
        self.dl_ok_streak.store(0, Ordering::Relaxed);
        let (wait, escalated, should_log) = self
            .bucket(lane)
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .on_rate_limit(now, retry_after_secs);

        // AIMD multiplicative decrease only on a fresh escalation (not on coalesced concurrent hits).
        if escalated {
            atomic_update_usize(&self.adaptive_dl_cap, |c| {
                let next = (c / 2).max(1);
                (next != c).then_some(next)
            });
            if lane == Lane::MediaCdn {
                atomic_update_usize(&self.cdn_chunk_cap, |c| {
                    let next = (c / 2).max(1);
                    (next != c).then_some(next)
                });
            }
        }
        if should_log {
            let msg = format!(
                "{lane:?} pacing cooldown {:.1}s (dl_cap={}, chunks={}): {}",
                wait.as_secs_f32(),
                self.adaptive_dl_cap.load(Ordering::Relaxed),
                self.cdn_chunk_cap.load(Ordering::Relaxed),
                detail.chars().take(110).collect::<String>()
            );
            let _ = crate::diagnostics::record("warn", "youtube", "rate_limit", &msg);
        }
        wait
    }

    pub fn record_download_finished(&self, bytes: u64, elapsed: Duration) {
        let secs = elapsed.as_secs_f64();
        if bytes > 0 && secs > 0.005 {
            let inst_bps = (bytes as f64 / secs) as u64;
            let prev = self.last_dl_bps.load(Ordering::Relaxed);
            let smoothed = if prev == 0 {
                inst_bps
            } else {
                (prev * 3 + inst_bps * 5) / 8
            };
            self.last_dl_bps.store(smoothed, Ordering::Relaxed);
        }
        let streak = self.dl_ok_streak.fetch_add(1, Ordering::Relaxed) + 1;
        if streak >= 3 {
            self.dl_ok_streak.store(0, Ordering::Relaxed);
            atomic_update_usize(&self.adaptive_dl_cap, |c| (c < MAX_DL_CONCURRENCY).then_some(c + 1));
        }
    }

    pub fn update_live_dl_bps(&self, bps: u64) {
        if bps > 0 {
            self.last_dl_bps.store(bps, Ordering::Relaxed);
        }
    }

    pub fn record_search_timing(&self, elapsed: Duration, cached: bool) {
        self.last_search_ms
            .store(elapsed.as_millis().min(u32::MAX as u128) as u64, Ordering::Relaxed);
        self.last_search_cached.store(cached, Ordering::Relaxed);
    }

    pub fn remaining_cooldown(&self, lane: Lane) -> Duration {
        self.bucket(lane)
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remaining_cooldown(Instant::now())
    }

    pub fn effective_dl_concurrency(&self, user_cap: usize) -> usize {
        let clamped = user_cap.clamp(1, MAX_DL_CONCURRENCY);
        let adaptive = self.adaptive_dl_cap.load(Ordering::Relaxed).clamp(1, MAX_DL_CONCURRENCY);
        clamped.min(adaptive)
    }

    /// Cookie-authenticated `yt-dlp` downloads open the browser cookie store and run
    /// multiple internal API calls per track — cap parallel cookie spawns at 2 so small
    /// batches stay fast without triggering YouTube's session burst detector.
    pub fn effective_dl_concurrency_for(&self, user_cap: usize, has_cookies: bool) -> usize {
        let base = if has_cookies { user_cap.min(2) } else { user_cap };
        self.effective_dl_concurrency(base)
    }

    pub fn chunks_per_download(&self, total_bytes: u64) -> usize {
        let cap = self.cdn_chunk_cap.load(Ordering::Relaxed).clamp(1, MAX_CDN_CHUNKS_PER_TRACK);
        let ideal = if total_bytes <= MIN_PARALLEL_BYTES {
            1
        } else if total_bytes <= 3 * 1024 * 1024 {
            2
        } else if total_bytes <= 6 * 1024 * 1024 {
            3
        } else {
            4
        };
        ideal.min(cap)
    }

    pub fn snapshot(&self) -> YtGovernorSnapshot {
        let now = Instant::now();
        let cd = self
            .search
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remaining_cooldown(now)
            .max(
                self.player
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remaining_cooldown(now),
            )
            .max(
                self.cdn
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remaining_cooldown(now),
            );
        YtGovernorSnapshot {
            cooldown_secs: if cd.is_zero() { 0 } else { cd.as_secs().max(1) },
            rate_limit_hits: self.rate_limit_hits.load(Ordering::Relaxed),
            cache_hits: self.cache_hits.load(Ordering::Relaxed),
            api_calls: self.api_calls.load(Ordering::Relaxed),
            last_search_ms: self.last_search_ms.load(Ordering::Relaxed) as u32,
            last_search_cached: self.last_search_cached.load(Ordering::Relaxed),
            last_dl_bps: self.last_dl_bps.load(Ordering::Relaxed),
            cdn_chunk_cap: self.cdn_chunk_cap.load(Ordering::Relaxed),
            adaptive_dl_cap: self.adaptive_dl_cap.load(Ordering::Relaxed),
        }
    }
}

fn atomic_update_usize(cell: &AtomicUsize, f: impl Fn(usize) -> Option<usize>) {
    let mut cur = cell.load(Ordering::Relaxed);
    while let Some(next) = f(cur) {
        match cell.compare_exchange_weak(cur, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(actual) => cur = actual,
        }
    }
}

pub fn global() -> &'static Governor {
    static GOV: OnceLock<Governor> = OnceLock::new();
    GOV.get_or_init(Governor::new)
}

pub async fn acquire(lane: Lane) -> SemaphorePermit {
    global().acquire(lane).await
}

pub fn wait_blocking(lane: Lane) {
    global().wait_blocking(lane);
}

pub fn record_success(lane: Lane) {
    global().record_success(lane);
}

pub fn record_rate_limit(lane: Lane, retry_after_secs: Option<u64>, detail: &str) -> Duration {
    global().record_rate_limit(lane, retry_after_secs, detail)
}

pub fn record_cache_hit() {
    global().cache_hits.fetch_add(1, Ordering::Relaxed);
}

pub fn record_download_finished(bytes: u64, elapsed: Duration) {
    global().record_download_finished(bytes, elapsed);
}

pub fn update_live_dl_bps(bps: u64) {
    global().update_live_dl_bps(bps);
}

pub fn record_search_timing(elapsed: Duration, cached: bool) {
    global().record_search_timing(elapsed, cached);
}

pub fn remaining_cooldown(lane: Lane) -> Duration {
    global().remaining_cooldown(lane)
}

pub fn effective_dl_concurrency(user_cap: usize) -> usize {
    global().effective_dl_concurrency(user_cap)
}

pub fn effective_dl_concurrency_for(user_cap: usize, has_cookies: bool) -> usize {
    global().effective_dl_concurrency_for(user_cap, has_cookies)
}

pub fn chunks_per_download(total_bytes: u64) -> usize {
    global().chunks_per_download(total_bytes)
}

pub fn snapshot() -> YtGovernorSnapshot {
    global().snapshot()
}

/// Format bytes/sec compactly for UI display (`"4.8 MB/s"`, `"640 KB/s"`).
pub fn format_bps(bps: u64) -> String {
    if bps >= 1024 * 1024 {
        format!("{:.1} MB/s", bps as f64 / (1024.0 * 1024.0))
    } else if bps >= 1024 {
        format!("{} KB/s", (bps / 1024).max(1))
    } else if bps > 0 {
        format!("{bps} B/s")
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limit_classifier_and_retry_after() {
        assert!(is_rate_limit_status(429));
        assert!(is_rate_limit_status(503));
        assert!(!is_rate_limit_status(403));
        assert!(!is_rate_limit_status(404));

        assert!(is_rate_limit_error("HTTP 429 Too Many Requests"));
        assert!(is_rate_limit_error("Sign in to confirm you're not a bot"));
        assert!(is_rate_limit_error("native yt: status code 429"));
        assert!(is_rate_limit_error("Service Unavailable"));
        assert!(!is_rate_limit_error("This video is private"));
        assert!(!is_rate_limit_error("403 Forbidden"));

        assert_eq!(parse_retry_after_secs(Some("12")), Some(12));
        assert_eq!(parse_retry_after_secs(Some(" 0 ")), Some(1));
        assert_eq!(parse_retry_after_secs(Some("999")), Some(120));
        assert_eq!(parse_retry_after_secs(Some("Wed, 21 Oct 2026 07:28:00 GMT")), None);
        assert_eq!(parse_retry_after_secs(None), None);
    }

    #[test]
    fn aimd_backoff_throttles_then_recovers() {
        let gov = Governor::new();
        assert_eq!(gov.effective_dl_concurrency(6), 6);
        assert_eq!(gov.chunks_per_download(500 * 1024), 1);
        assert_eq!(gov.chunks_per_download(2 * 1024 * 1024), 2);
        assert_eq!(gov.chunks_per_download(4 * 1024 * 1024), 3);
        assert_eq!(gov.chunks_per_download(10 * 1024 * 1024), 4);

        let t0 = Instant::now();
        let wait = gov.record_rate_limit_at(Lane::MediaCdn, t0, Some(5), "HTTP 429");
        assert!(wait >= Duration::from_secs(5));
        assert_eq!(gov.effective_dl_concurrency(6), 3);
        assert_eq!(gov.effective_dl_concurrency_for(6, true), 2);
        assert_eq!(gov.chunks_per_download(10 * 1024 * 1024), 2);
        assert!(gov.remaining_cooldown(Lane::MediaCdn) > Duration::from_secs(3));

        // Concurrent hits inside the SAME active cooldown coalesce instead of snowballing!
        gov.record_rate_limit_at(Lane::MediaCdn, t0 + Duration::from_millis(300), None, "HTTP 429 peer 1");
        gov.record_rate_limit_at(Lane::MediaCdn, t0 + Duration::from_millis(800), None, "HTTP 429 peer 2");
        assert_eq!(gov.effective_dl_concurrency(6), 3);
        assert_eq!(gov.chunks_per_download(10 * 1024 * 1024), 2);

        // A genuinely new rate-limit AFTER cooldown expires escalates smoothly.
        gov.record_rate_limit_at(Lane::MediaCdn, t0 + wait + Duration::from_secs(1), None, "HTTP 429 after cooldown");
        assert_eq!(gov.effective_dl_concurrency(6), 1);
        assert_eq!(gov.chunks_per_download(10 * 1024 * 1024), 1);

        // Consecutive clean CDN chunks step chunk cap back up smoothly.
        for _ in 0..8 {
            gov.record_success(Lane::MediaCdn);
        }
        assert_eq!(gov.chunks_per_download(10 * 1024 * 1024), 2);

        // Consecutive clean downloads step concurrency back up smoothly.
        for _ in 0..3 {
            gov.record_download_finished(4_000_000, Duration::from_secs(1));
        }
        assert_eq!(gov.effective_dl_concurrency(6), 2);
        assert!(gov.snapshot().last_dl_bps >= 3_500_000);
    }

    #[test]
    fn ttl_cache_evicts_oldest_and_expires() {
        let cache = TtlCache::new(8);
        let ttl = Duration::from_secs(60);
        for i in 0..10 {
            cache.insert(format!("k{i}"), i, ttl);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(cache.len(), 8);
        assert_eq!(cache.get("k0", ttl), None);
        assert_eq!(cache.get("k9", ttl), Some(9));
        cache.remove("k9");
        assert_eq!(cache.get("k9", ttl), None);

        cache.insert("short".into(), 42, Duration::from_millis(10));
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(cache.get("short", Duration::from_millis(10)), None);
    }

    #[test]
    fn single_flight_coalesces_concurrent_identical_requests() {
        tauri::async_runtime::block_on(async {
            let sf = Arc::new(SingleFlight::<String>::new());
            let calls = Arc::new(AtomicUsize::new(0));
            let mut handles = Vec::new();
            for _ in 0..5 {
                let sf = sf.clone();
                let calls = calls.clone();
                handles.push(tauri::async_runtime::spawn(async move {
                    sf.run("same-query", || async move {
                        calls.fetch_add(1, Ordering::SeqCst);
                        sleep_async(Duration::from_millis(60)).await;
                        Ok("result-ok".to_string())
                    })
                    .await
                }));
            }
            for h in handles {
                assert_eq!(h.await.unwrap().unwrap(), "result-ok");
            }
            assert_eq!(calls.load(Ordering::SeqCst), 1, "expected 1 upstream call for 5 concurrent waiters");
        });
    }

    #[test]
    fn async_semaphore_bounds_concurrency_and_recovers_dropped_waiter() {
        tauri::async_runtime::block_on(async {
            let sem = Arc::new(AsyncSemaphore::new(2));
            let active = Arc::new(AtomicUsize::new(0));
            let peak = Arc::new(AtomicUsize::new(0));
            let mut handles = Vec::new();
            for _ in 0..6 {
                let sem = sem.clone();
                let active = active.clone();
                let peak = peak.clone();
                handles.push(tauri::async_runtime::spawn(async move {
                    let _p = sem.acquire().await;
                    let cur = active.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(cur, Ordering::SeqCst);
                    sleep_async(Duration::from_millis(25)).await;
                    active.fetch_sub(1, Ordering::SeqCst);
                }));
            }
            for h in handles {
                h.await.unwrap();
            }
            assert!(peak.load(Ordering::SeqCst) <= 2);

            // Dropping a pending waiter must never leak a permit.
            let p1 = sem.try_acquire().unwrap();
            let p2 = sem.try_acquire().unwrap();
            assert!(sem.try_acquire().is_none());
            drop(sem.acquire());
            drop(p1);
            drop(p2);
            let _a = sem.try_acquire().expect("permit 1 intact");
            let _b = sem.try_acquire().expect("permit 2 intact");
        });
    }

    #[test]
    fn norm_query_key_collapses_case_and_whitespace() {
        assert_eq!(norm_query_key("  YOASOBI   Idol \t "), "yoasobi idol");
    }
}
