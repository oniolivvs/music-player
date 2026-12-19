//! Native audio engine — gapless queue + per-track gain + anti-click fade.
//!
//! A dedicated thread owns a single persistent `Sink`. Gapless playback is achieved
//! the way rodio is designed for: the NEXT track is `append`ed to the same sink
//! before the current one ends, so rodio transitions with no gap. Each appended
//! source is wrapped with a short `fade_in` (kills clicks) and `amplify(gain)`
//! (per-track ReplayGain — the sink's own volume stays the user's master control on
//! top). Sinks play into the master mixer of `audio_output`, which owns the device.
//!
//! Play/Preload/Clear go through the channel. Pause/resume/seek/volume/status act
//! on the shared `Sink` directly.

use crate::audio_output::{self, OutputEvent};
use crate::stream::{HttpStream, ReResolve};
use rodio::source::SeekError;
use rodio::{Decoder, Sink, Source};
use serde::Serialize;
use std::collections::VecDeque;
use std::fs::File;
use std::io::BufReader;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Read buffer for local audio files (256 KB cuts disk syscalls 32× vs Rust's 8 KB default).
const LOCAL_READ_BUF: usize = 256 * 1024;
/// Pre-decoded PCM cushion held off the WASAPI render thread (400 ms absorbs disk/AV/network/CPU spikes).
const PCM_BUFFER_MS: usize = 400;
/// Minimum PCM refilled after a severe (> 400 ms) underrun before fading back in (prevents stutter loops).
const PCM_REBUFFER_MS: usize = 150;
/// Smooth fade-in after an underrun or seek so recoveries never click or pop.
const PCM_RAMP_MS: usize = 4;

/// How long the seek command waits for the decoder before answering. The seek
/// itself keeps going: a slow network or a missing device only delays it.
#[cfg(not(test))]
const SEEK_WAIT: Duration = Duration::from_secs(4);
#[cfg(test)]
const SEEK_WAIT: Duration = Duration::from_millis(200);

const FADE: Duration = Duration::from_millis(20);
// Automatic gain control: evens out perceived loudness across tracks (YouTube
// rips have no ReplayGain tags, so tag-based normalization can't help them).
// Deliberately gentle: a low max gain + slow attack prevents quiet intros from
// being boosted hard and then BLASTING when the track kicks in.
const AGC_TARGET: f32 = 0.75;
const AGC_ATTACK: f32 = 8.0; // slow ramp-up
const AGC_RELEASE: f32 = 0.004; // fast cut when it gets loud
const AGC_MAX_GAIN: f32 = 1.8;

enum AudioCmd {
    Play(String, f32, u64, u64), // path, linear gain, epoch, request
    Preload(String, f32, u64), // path, linear gain, request
    PlayUrl(String, f32, u64, Option<ReResolve>, u64), // URL, epoch, re-resolver, request token
    PreloadUrl(String, f32, Option<ReResolve>, u64),   // URL, re-resolver, request token
    PlayPrepared(Result<StreamSource, String>, f32, u64, Option<ReResolve>, u64),
    PreloadPrepared(Result<StreamSource, String>, f32, u64),
    Clear(u64, u64),           // epoch, request — stop everything
}

// A decoded stream is Send, so the slow HTTP open + mp4 probe can happen on a
// worker instead of blocking the audio command thread (pause/stop/seek remain
// responsive while YouTube is resolving or connecting).
type StreamSource = Box<dyn Source<Item = f32> + Send>;

type PreparationTask = Box<dyn FnOnce() + Send>;

// Fixed workers bound both thread count and concurrent HTTP/decoder probes.
// A queued task checks its play generation before opening a connection.
fn preparation_queue() -> Sender<PreparationTask> {
    let (tx, rx) = channel::<PreparationTask>();
    let shared = Arc::new(Mutex::new(rx));
    for _ in 0..3 {
        let receiver = shared.clone();
        thread::spawn(move || loop {
            let task = receiver.lock().unwrap_or_else(|e| e.into_inner()).recv();
            match task {
                Ok(task) => { let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task)); }
                Err(_) => break,
            }
        });
    }
    tx
}

fn queue_preparation(
    queue: &Sender<PreparationTask>,
    current: Arc<AtomicU64>,
    request: u64,
    task: impl FnOnce() + Send + 'static,
) {
    let _ = queue.send(Box::new(move || {
        if current.load(Ordering::SeqCst) == request { task(); }
    }));
}

#[derive(Serialize)]
pub struct PlaybackStatus {
    pub queued: u32,    // sources still in the sink (current + preloaded)
    pub finished: bool, // sink is empty
    pub paused: bool,   // sink is currently paused
    pub position: f64,  // seconds into the current source reported by rodio
    pub epoch: u64,     // which play/clear command this sink belongs to
    pub buffered: u64,  // bytes fetched ahead by the current stream (0 for local files)
    pub total_bytes: u64, // total stream size (0 for local files / unknown)
}

// The epoch tags each hard start: play() hands it to the frontend and status()
// reports the sink's epoch, so a status poll taken while a slow stream is still
// connecting (the previous sink still audible) can be recognized as stale and
// ignored instead of being misread as a gapless track transition.
pub struct AudioController {
    tx: Mutex<Sender<AudioCmd>>,
    output: Sender<OutputEvent>,
    latest_seek: Arc<AtomicU64>,
    sink: Arc<Mutex<(u64, Option<Arc<Sink>>)>>,
    next_epoch: AtomicU64,
    stream_request: Arc<AtomicU64>,
    agc: Arc<AtomicBool>,
    // Master volume survives hard starts: every fresh Sink is created at 1.0 by
    // rodio, which silently reset playback to FULL volume on each track switch.
    vol: Arc<Mutex<f32>>,
    // Last "silent failure" (no audio device, a track/stream that couldn't
    // decode, or a runtime output error) so the frontend can actually tell the
    // user why there's no sound.
    last_err: Arc<Mutex<Option<String>>>,
    // Output device and its config ("Speakers · 48000 Hz · 2 ch · F32"), for diagnostics.
    info: Arc<Mutex<String>>,
}

fn append_source<S>(sink: &Sink, src: S, gain: f32, agc: bool)
where
    S: Source + Send + 'static,
{
    let base = src.fade_in(FADE).amplify(gain);
    if agc {
        sink.append(base.automatic_gain_control(AGC_TARGET, AGC_ATTACK, AGC_RELEASE, AGC_MAX_GAIN));
    } else {
        sink.append(base);
    }
}

struct PcmRing {
    buf: VecDeque<f32>,
    eof: bool,
    dead: bool,
    seek_req: Option<Duration>,
    seek_res: Option<Result<(), SeekError>>,
}

struct DecodeExitGuard {
    shared: Arc<(Mutex<PcmRing>, Condvar)>,
}

impl Drop for DecodeExitGuard {
    fn drop(&mut self) {
        let (lock, cv) = &*self.shared;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.eof = true;
        if g.seek_req.is_some() && g.seek_res.is_none() {
            g.seek_res = Some(Err(SeekError::NotSupported {
                underlying_source: "BufferedSource",
            }));
        }
        cv.notify_all();
    }
}

/// Decouples audio decoding, disk reads, and HTTP stream waits from the real-time
/// WASAPI audio callback thread. A dedicated background thread keeps ~400 ms of
/// decoded PCM ready in memory; the WASAPI thread only copies short batches from
/// RAM and never blocks on I/O or decoding.
struct BufferedSource {
    shared: Arc<(Mutex<PcmRing>, Condvar)>,
    channels: u16,
    sample_rate: u32,
    total_duration: Option<Duration>,
    cap_samples: usize,
    rebuffer_samples: usize,
    local_chunk: usize,
    local: Vec<f32>,
    local_pos: usize,
    rebuffering: bool,
    fade_in_rem: usize,
    fade_in_total: usize,
    last_sample: f32,
    #[cfg(not(test))]
    last_underrun_log: Option<Instant>,
}

impl BufferedSource {
    fn new<S>(mut inner: S) -> Self
    where
        S: Source<Item = f32> + Send + 'static,
    {
        let channels = inner.channels().max(1);
        let sample_rate = inner.sample_rate().max(1);
        let total_duration = inner.total_duration();
        let ch = channels as usize;
        let cap_frames = (sample_rate as usize * PCM_BUFFER_MS / 1000).max(4096);
        let cap_samples = cap_frames * ch;
        let rebuffer_frames = (sample_rate as usize * PCM_REBUFFER_MS / 1000).clamp(512, cap_frames / 2);
        let rebuffer_samples = rebuffer_frames * ch;
        let batch_frames = (sample_rate as usize / 100).clamp(128, 1024); // ~10 ms
        let batch_samples = batch_frames * ch;
        let fade_in_total = ((sample_rate as usize * PCM_RAMP_MS / 1000).max(16)) * ch;

        // Prime a tiny initial chunk (~20 ms) on the preparation worker thread so the
        // very first audio callback gets real PCM immediately with zero startup silence.
        let mut initial = VecDeque::with_capacity(cap_samples.min(batch_samples * 4));
        let prime_target = (batch_samples * 2).min(cap_samples);
        let mut initial_eof = false;
        for _ in 0..prime_target {
            match inner.next() {
                Some(s) => initial.push_back(s),
                None => {
                    initial_eof = true;
                    break;
                }
            }
        }

        let shared = Arc::new((
            Mutex::new(PcmRing {
                buf: initial,
                eof: initial_eof,
                dead: false,
                seek_req: None,
                seek_res: None,
            }),
            Condvar::new(),
        ));

        let prod_shared = shared.clone();
        let _ = thread::Builder::new().name("audio-decode".into()).spawn(move || {
            let _guard = DecodeExitGuard {
                shared: prod_shared.clone(),
            };
            let (lock, cv) = &*prod_shared;
            let mut scratch = Vec::with_capacity(batch_samples);
            loop {
                let pending_seek = {
                    let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if g.dead {
                            return;
                        }
                        if let Some(pos) = g.seek_req.take() {
                            break Some(pos);
                        }
                        if g.eof || g.buf.len() >= cap_samples {
                            g = cv.wait(g).unwrap_or_else(|e| e.into_inner());
                            continue;
                        }
                        break None;
                    }
                };

                if let Some(pos) = pending_seek {
                    let res = inner.try_seek(pos);
                    scratch.clear();
                    let mut post_seek_eof = false;
                    if res.is_ok() {
                        for _ in 0..batch_samples.min(cap_samples) {
                            match inner.next() {
                                Some(s) => scratch.push(s),
                                None => {
                                    post_seek_eof = true;
                                    break;
                                }
                            }
                        }
                    }
                    let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
                    if g.dead {
                        return;
                    }
                    if res.is_ok() {
                        g.buf.clear();
                        g.buf.extend(scratch.iter().copied());
                        g.eof = post_seek_eof;
                    }
                    g.seek_res = Some(res);
                    cv.notify_all();
                    continue;
                }

                // Decode outside the ring mutex so the WASAPI consumer never waits on I/O.
                scratch.clear();
                let mut hit_eof = false;
                for _ in 0..batch_samples {
                    match inner.next() {
                        Some(s) => scratch.push(s),
                        None => {
                            hit_eof = true;
                            break;
                        }
                    }
                }

                let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
                if g.dead {
                    return;
                }
                if g.seek_req.is_some() {
                    continue;
                }
                g.buf.extend(scratch.iter().copied());
                if hit_eof {
                    g.eof = true;
                }
                cv.notify_all();
            }
        });

        Self {
            shared,
            channels,
            sample_rate,
            total_duration,
            cap_samples,
            rebuffer_samples,
            local_chunk: batch_samples,
            local: Vec::with_capacity(batch_samples),
            local_pos: 0,
            rebuffering: false,
            fade_in_rem: 0,
            fade_in_total,
            last_sample: 0.0,
            #[cfg(not(test))]
            last_underrun_log: None,
        }
    }

    #[inline]
    fn decay_silence(&mut self) -> f32 {
        self.last_sample *= 0.92;
        if self.last_sample.abs() < 1e-6 {
            self.last_sample = 0.0;
        }
        self.last_sample
    }
}

impl Drop for BufferedSource {
    fn drop(&mut self) {
        let (lock, cv) = &*self.shared;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        g.dead = true;
        cv.notify_all();
    }
}

impl Iterator for BufferedSource {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        if self.local_pos >= self.local.len() {
            self.local.clear();
            self.local_pos = 0;
            let (lock, cv) = &*self.shared;
            let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
            if self.rebuffering {
                if g.buf.len() >= self.rebuffer_samples || g.eof {
                    self.rebuffering = false;
                    self.fade_in_rem = self.fade_in_total;
                } else {
                    cv.notify_all();
                    drop(g);
                    return Some(self.decay_silence());
                }
            }
            if g.buf.is_empty() {
                if g.eof {
                    return None;
                }
                self.rebuffering = true;
                cv.notify_all();
                drop(g);
                #[cfg(not(test))]
                {
                    let now = Instant::now();
                    if self.last_underrun_log.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(10)) {
                        self.last_underrun_log = Some(now);
                        let _ = crate::diagnostics::record(
                            "warn",
                            "audio",
                            "decode_underrun",
                            "PCM decode buffer emptied during playback; rebuffering smoothly",
                        );
                    }
                }
                return Some(self.decay_silence());
            }
            let ch = self.channels as usize;
            let want = self.local_chunk.min(g.buf.len());
            let take = if g.eof { want } else { (want / ch) * ch };
            if take == 0 {
                self.rebuffering = true;
                cv.notify_all();
                drop(g);
                return Some(self.decay_silence());
            }
            self.local.extend(g.buf.drain(..take));
            if g.buf.len() <= (self.cap_samples * 3) / 4 {
                cv.notify_all();
            }
        }
        let mut s = self.local[self.local_pos];
        self.local_pos += 1;
        if self.fade_in_rem > 0 {
            let done = self.fade_in_total - self.fade_in_rem;
            s *= done as f32 / self.fade_in_total as f32;
            self.fade_in_rem -= 1;
        }
        self.last_sample = s;
        Some(s)
    }
}

impl Source for BufferedSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.total_duration
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.local.clear();
        self.local_pos = 0;
        self.rebuffering = false;
        self.fade_in_rem = self.fade_in_total;
        let (lock, cv) = &*self.shared;
        let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
        if g.dead {
            return Err(SeekError::NotSupported {
                underlying_source: "BufferedSource",
            });
        }
        g.seek_res = None;
        g.seek_req = Some(pos);
        cv.notify_all();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(res) = g.seek_res.take() {
                return res;
            }
            if g.dead {
                return Err(SeekError::NotSupported {
                    underlying_source: "BufferedSource",
                });
            }
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                return Err(SeekError::NotSupported {
                    underlying_source: "BufferedSource",
                });
            }
            let (ng, _) = cv
                .wait_timeout(g, rem.min(Duration::from_millis(50)))
                .unwrap_or_else(|e| e.into_inner());
            g = ng;
        }
    }
}

fn open_track_source(path: &str) -> Result<StreamSource, String> {
    // rodio 0.21 defaults to is_seekable=false; opt back in so Sink::try_seek works.
    File::open(path).map_err(|e| e.to_string()).and_then(|f| {
        let len = f.metadata().map(|m| m.len()).ok();
        let mut b = Decoder::builder()
            .with_data(BufReader::with_capacity(LOCAL_READ_BUF, f))
            .with_seekable(true);
        if let Some(l) = len {
            b = b.with_byte_len(l);
        }
        b.build().map_err(|e| e.to_string())
    }).map(|dec| {
        Box::new(
            BufferedSource::new(dec)
                .periodic_access(Duration::from_millis(100), |_| crate::stream::note_total(0)),
        ) as StreamSource
    })
}

/// Probe a local file with the same decoder used for playback. Some downloaded
/// MP3s have no usable ID3 duration, while rodio can still decode and report
/// their real length; the frontend uses this to calibrate the seek bar.
pub fn local_duration(path: &str) -> Result<u64, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map(|m| m.len()).ok();
    let mut builder = Decoder::builder()
        .with_data(BufReader::with_capacity(LOCAL_READ_BUF, file))
        .with_seekable(true);
    if let Some(bytes) = len {
        builder = builder.with_byte_len(bytes);
    }
    let decoder = builder.build().map_err(|e| e.to_string())?;
    decoder
        .total_duration()
        .map(|duration| duration.as_secs())
        .filter(|seconds| *seconds > 0)
        .ok_or_else(|| "decoder did not expose a duration".into())
}

fn open_url_source(url: String, rr: Option<ReResolve>, preload: bool, cancel: crate::stream::CancelCheck) -> Result<StreamSource, String> {
    // byte_len is mandatory here: symphonia's isomp4 demuxer refuses to probe
    // YouTube's moov-after-mdat m4a files without knowing the total size.
    let s = HttpStream::open_cancellable(url, rr, preload, cancel)?;
    let len = s.byte_len();
    let progress = s.progress();
    Decoder::builder()
        .with_data(s)
        .with_byte_len(len)
        .with_seekable(true)
        .build()
        .map(|dec| {
            // `periodic_access` wraps OUTSIDE `BufferedSource` so preloaded tracks do not
            // activate `progress` prematurely while their background decode thread primes.
            Box::new(
                BufferedSource::new(dec)
                    .periodic_access(Duration::from_millis(100), move |_| progress.activate()),
            ) as StreamSource
        })
        .map_err(|e| e.to_string())
}

// Cancellation and sink installation share the sink lock. An obsolete decoder
// cannot pass a check and then install itself after a newer stop/play decision.
fn replace_current_sink(
    shared: &Mutex<(u64, Option<Arc<Sink>>)>,
    current: &AtomicU64,
    request: u64,
    epoch: u64,
    sink: Arc<Sink>,
) -> bool {
    let old = {
        let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
        if current.load(Ordering::SeqCst) != request {
            return false;
        }
        let old = std::mem::replace(&mut *guard, (epoch, Some(sink.clone())));
        if let Some(previous) = &old.1 { previous.stop(); }
        sink.play();
        old
    };
    drop(old);
    true
}

/// Remove any http(s) URL from a message so error toasts stay readable.
fn strip_url(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if s[i..].starts_with("http://") || s[i..].starts_with("https://") {
            out.push_str("<stream>");
            // Skip to the next whitespace.
            while let Some(&(_, nc)) = chars.peek() {
                if nc.is_whitespace() { break; }
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    let t = out.trim().to_string();
    if t.chars().count() > 160 {
        format!("{}…", t.chars().take(160).collect::<String>())
    } else {
        t
    }
}

impl AudioController {
    pub fn new() -> Self {
        let (tx, rx) = channel::<AudioCmd>();
        let worker_tx = tx.clone();
        let prepare_tx = preparation_queue();
        let sink: Arc<Mutex<(u64, Option<Arc<Sink>>)>> = Arc::new(Mutex::new((0, None)));
        let sink_t = sink.clone();
        let agc = Arc::new(AtomicBool::new(true));
        let agc_t = agc.clone();
        let vol: Arc<Mutex<f32>> = Arc::new(Mutex::new(0.8));
        let vol_t = vol.clone();
        let last_err: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let err_t = last_err.clone();
        let info = Arc::new(Mutex::new(String::new()));
        let stream_request = Arc::new(AtomicU64::new(0));
        let stream_request_t = stream_request.clone();

        let sink_audible = sink.clone();
        let (output, mixer_rx) = audio_output::spawn(
            move || {
                let guard = sink_audible.lock().unwrap_or_else(|e| e.into_inner());
                guard.1.as_ref().is_some_and(|sink| !sink.is_paused() && !sink.empty())
            },
            last_err.clone(),
            info.clone(),
        );
        let output_t = output.clone();

        thread::spawn(move || {
            let Ok(master) = mixer_rx.recv() else { return };
            *sink_t.lock().unwrap_or_else(|e| e.into_inner()) = (0, Some(Arc::new(Sink::connect_new(&master))));

            while let Ok(cmd) = rx.recv() {
                let agc_on = agc_t.load(Ordering::Relaxed);
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    match cmd {
                        AudioCmd::Play(path, gain, epoch, request) => {
                            if stream_request_t.load(Ordering::SeqCst) != request { return; }
                            let new_sink = Arc::new(Sink::connect_new(&master));
                            new_sink.pause();
                            new_sink.set_volume(*vol_t.lock().unwrap_or_else(|e| e.into_inner()));
                            match open_track_source(&path) {
                                Ok(dec) => append_source(&new_sink, dec, gain, agc_on),
                                Err(e) => {
                                    let _guard = sink_t.lock().unwrap_or_else(|e| e.into_inner());
                                    if stream_request_t.load(Ordering::SeqCst) != request { return; }
                                    let msg = format!("can't play this file: {e}");
                                    eprintln!("[audio] {msg}");
                                    *err_t.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg);
                                }
                            }
                            // Drop the OLD sink (decoder + its streaming fetcher
                            // thread) OUTSIDE the mutex — its Drop joins the
                            // fetcher, and doing it under the lock stalls every
                            // sync IPC (status/seek/volume) for the duration.
                            replace_current_sink(&sink_t, &stream_request_t, request, epoch, new_sink);
                        }
                        AudioCmd::Preload(path, gain, request) => {
                            if stream_request_t.load(Ordering::SeqCst) != request { return; }
                            let prepared = open_track_source(&path);
                            let guard = sink_t.lock().unwrap_or_else(|e| e.into_inner());
                            if stream_request_t.load(Ordering::SeqCst) != request { return; }
                            if let Some(s) = &guard.1 {
                                match prepared {
                                    Ok(dec) => append_source(s, dec, gain, agc_on),
                                    Err(e) => {
                                        let msg = format!("can't preload this file: {e}");
                                        eprintln!("[audio] {msg}");
                                        *err_t.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg);
                                    }
                                }
                            }
                        }
                        AudioCmd::PlayUrl(url, gain, epoch, rr, request) => {
                            if stream_request_t.load(Ordering::SeqCst) != request { return; }
                            // HTTP connect + decoder probing can take seconds.
                            // Build the source off this command loop so pause,
                            // stop, and a newer click are never queued behind it.
                            let tx = worker_tx.clone();
                            let rr_for_open = rr.clone();
                            let current = stream_request_t.clone();
                            queue_preparation(&prepare_tx, current.clone(), request, move || {
                                let generation = current.clone();
                                let prepared = std::panic::catch_unwind(std::panic::AssertUnwindSafe(||
                                    open_url_source(url, rr_for_open, false, Arc::new(move || generation.load(Ordering::SeqCst) != request))
                                )).unwrap_or_else(|_| Err("stream decoder panicked".into()));
                                if current.load(Ordering::SeqCst) != request { return; }
                                let _ = tx.send(AudioCmd::PlayPrepared(prepared, gain, epoch, rr, request));
                            });
                        }
                        AudioCmd::PreloadUrl(url, gain, rr, request) => {
                            if stream_request_t.load(Ordering::SeqCst) != request { return; }
                            // Preload uses the current play token. If the user
                            // selects another track while this worker is opening,
                            // its result is discarded instead of appending stale
                            // audio to the new sink.
                            let tx = worker_tx.clone();
                            let rr_for_open = rr.clone();
                            let current = stream_request_t.clone();
                            queue_preparation(&prepare_tx, current.clone(), request, move || {
                                let generation = current.clone();
                                let prepared = std::panic::catch_unwind(std::panic::AssertUnwindSafe(||
                                    open_url_source(url, rr_for_open, true, Arc::new(move || generation.load(Ordering::SeqCst) != request))
                                )).unwrap_or_else(|_| Err("stream decoder panicked".into()));
                                if current.load(Ordering::SeqCst) != request { return; }
                                let _ = tx.send(AudioCmd::PreloadPrepared(prepared, gain, request));
                            });
                        }
                        AudioCmd::PlayPrepared(prepared, gain, epoch, _rr, request) => {
                            if stream_request_t.load(Ordering::Relaxed) == request {
                                let new_sink = Arc::new(Sink::connect_new(&master));
                                new_sink.pause();
                                new_sink.set_volume(*vol_t.lock().unwrap_or_else(|e| e.into_inner()));
                                match prepared {
                                    Ok(dec) => append_source(&new_sink, dec, gain, agc_on),
                                    Err(e) => {
                                        let _guard = sink_t.lock().unwrap_or_else(|e| e.into_inner());
                                        if stream_request_t.load(Ordering::SeqCst) != request { return; }
                                        let clean = strip_url(&e);
                                        let msg = format!("can't play this stream: {clean}");
                                        eprintln!("[audio] {msg}");
                                        *err_t.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg);
                                    }
                                }
                                // A stop/new play may have arrived while the
                                // worker was opening. Don't let this obsolete
                                // result take over the sink after cancellation.
                                replace_current_sink(&sink_t, &stream_request_t, request, epoch, new_sink);
                            }
                        }
                        AudioCmd::PreloadPrepared(prepared, gain, request) => {
                            let guard = sink_t.lock().unwrap_or_else(|e| e.into_inner());
                            if stream_request_t.load(Ordering::SeqCst) == request {
                                if let Some(s) = &guard.1 {
                                    match prepared {
                                        Ok(dec) => append_source(s, dec, gain, agc_on),
                                        Err(e) => {
                                            let clean = strip_url(&e);
                                            let msg = format!("can't preload this stream: {clean}");
                                            eprintln!("[audio] {msg}");
                                            *err_t.lock().unwrap_or_else(|e| e.into_inner()) = Some(msg);
                                        }
                                    }
                                }
                            }
                        }
                        AudioCmd::Clear(epoch, request) => {
                            let s = Arc::new(Sink::connect_new(&master));
                            s.set_volume(*vol_t.lock().unwrap_or_else(|e| e.into_inner()));
                            replace_current_sink(&sink_t, &stream_request_t, request, epoch, s);
                        }
                    }
                }));
                if let Err(p) = res {
                    let m = p.downcast_ref::<&str>().map(|s| s.to_string())
                        .or_else(|| p.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "decoder panic".into());
                    eprintln!("[audio] command processing panicked: {m}");
                    *err_t.lock().unwrap_or_else(|e| e.into_inner()) = Some(format!("audio panic: {m}"));
                }
                // A new sink may need the device; a replaced one must be drained
                // even when no device is open, or its decoder would stay alive.
                let _ = output_t.send(OutputEvent::Wake);
                let _ = output_t.send(OutputEvent::Pump);
            }
        });

        AudioController {
            tx: Mutex::new(tx),
            output,
            latest_seek: Arc::default(),
            sink,
            next_epoch: AtomicU64::new(0),
            stream_request,
            agc,
            vol,
            last_err,
            info,
        }
    }

    /// The last silent playback failure (empty if none) — the frontend shows it
    /// so "no sound" isn't a mystery. Reading it clears it.
    pub fn take_error(&self) -> Option<String> {
        self.last_err.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// Output device and its config, "<device> · standby" while none is needed, or
    /// "" when Windows has no output device at all (device diagnostics).
    pub fn info(&self) -> String {
        self.info.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Toggle automatic loudness normalization (applies to the NEXT queued
    /// sources — the currently playing one keeps its chain).
    pub fn set_agc(&self, on: bool) {
        self.agc.store(on, Ordering::Relaxed);
    }

    fn send(&self, cmd: AudioCmd) {
        if let Ok(tx) = self.tx.lock() {
            let _ = tx.send(cmd);
        }
    }
    fn bump_epoch(&self) -> u64 {
        self.next_epoch.fetch_add(1, Ordering::Relaxed) + 1
    }
    /// Start a cancellable URL resolution. A newer play/stop invalidates the
    /// token so a slow resolver cannot enqueue audio for an obsolete click.
    pub fn begin_stream_request(&self) -> u64 {
        let guard = self.sink.lock().unwrap_or_else(|e| e.into_inner());
        // Old track/preload errors must not make waitForStreamReady reject the
        // next selection. Keep device startup failures when no sink exists.
        if let Some(sink) = &guard.1 {
            // Silence immediately, even when the command loop is still
            // opening an older local file or a queued Clear gets superseded.
            sink.stop();
            *self.last_err.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        self.stream_request.fetch_add(1, Ordering::SeqCst) + 1
    }
    pub fn stream_request_current(&self, token: u64) -> bool {
        self.stream_request.load(Ordering::SeqCst) == token
    }
    pub fn current_stream_request(&self) -> u64 {
        self.stream_request.load(Ordering::SeqCst)
    }
    fn with_sink<R>(&self, f: impl FnOnce(&Sink) -> R) -> Option<R> {
        let sink = self.sink.lock().unwrap_or_else(|e| e.into_inner()).1.clone();
        sink.as_ref().map(|s| f(s))
    }

    pub fn play(&self, path: String, gain: f32) -> u64 {
        let request = self.begin_stream_request();
        let e = self.bump_epoch();
        self.send(AudioCmd::Play(path, gain, e, request));
        e
    }
    pub fn preload(&self, path: String, gain: f32) {
        self.send(AudioCmd::Preload(path, gain, self.current_stream_request()));
    }
    pub fn play_url(&self, url: String, gain: f32, rr: Option<ReResolve>) -> u64 {
        let request = self.begin_stream_request();
        self.play_url_current(url, gain, rr, request)
    }
    pub fn play_url_current(&self, url: String, gain: f32, rr: Option<ReResolve>, request: u64) -> u64 {
        let e = self.bump_epoch();
        self.send(AudioCmd::PlayUrl(url, gain, e, rr, request));
        e
    }
    pub fn preload_url(&self, url: String, gain: f32, rr: Option<ReResolve>) {
        let request = self.current_stream_request();
        self.preload_url_current(url, gain, rr, request);
    }
    pub fn preload_url_current(&self, url: String, gain: f32, rr: Option<ReResolve>, request: u64) {
        self.send(AudioCmd::PreloadUrl(url, gain, rr, request));
    }
    pub fn stop(&self) -> u64 {
        let request = self.begin_stream_request();
        let e = self.bump_epoch();
        self.send(AudioCmd::Clear(e, request));
        e
    }
    pub fn pause(&self) {
        self.with_sink(|s| s.pause());
    }
    pub fn resume(&self) {
        self.with_sink(|s| s.play());
        let _ = self.output.send(OutputEvent::Wake);
    }
    pub fn set_volume(&self, level: f32) {
        let level = level.clamp(0.0, 2.0);
        *self.vol.lock().unwrap_or_else(|e| e.into_inner()) = level;
        self.with_sink(|s| s.set_volume(level));
    }
    /// `Sink::try_seek` blocks until the mix reaches the decoder: forever when no
    /// device pulls samples, seconds on a slow network. It waits on its own thread,
    /// and `Pump` lets a seek complete without waking the device (paused for a
    /// while, or no device at all). Called off the UI thread (see the command).
    pub fn seek(&self, secs: f64) {
        let Some(sink) = self.sink.lock().unwrap_or_else(|e| e.into_inner()).1.clone() else { return };
        let target = Duration::from_secs_f64(secs.max(0.0));
        let this_seek = self.latest_seek.fetch_add(1, Ordering::SeqCst) + 1;
        let latest = self.latest_seek.clone();
        let (done_tx, done_rx) = channel();
        thread::spawn(move || {
            // A newer order replaces a pending one, so an older seek must not write last.
            if latest.load(Ordering::SeqCst) == this_seek {
                let _ = sink.try_seek(target);
            }
            let _ = done_tx.send(());
        });
        let deadline = Instant::now() + SEEK_WAIT;
        loop {
            let _ = self.output.send(OutputEvent::Pump);
            match done_rx.recv_timeout(Duration::from_millis(10)) {
                Err(RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
                _ => return,
            }
        }
    }
    /// Non-blocking, epoch-guarded seek for native UI responsiveness.
    /// Returns `true` if the target epoch's sink was active and the seek was dispatched,
    /// or `false` if the sink for `epoch` has not been installed yet (caller should keep it pending).
    pub fn seek_for_epoch(&self, epoch: u64, secs: f64) -> bool {
        let sink = {
            let guard = self.sink.lock().unwrap_or_else(|e| e.into_inner());
            if guard.0 != epoch {
                return false;
            }
            match &guard.1 {
                Some(s) if !s.empty() => s.clone(),
                _ => return false,
            }
        };
        let target = Duration::from_secs_f64(secs.max(0.0));
        let this_seek = self.latest_seek.fetch_add(1, Ordering::SeqCst) + 1;
        let latest = self.latest_seek.clone();
        let output = self.output.clone();
        thread::spawn(move || {
            if latest.load(Ordering::SeqCst) != this_seek {
                return;
            }
            let (done_tx, done_rx) = channel();
            let sink_c = sink.clone();
            let latest_c = latest.clone();
            thread::spawn(move || {
                if latest_c.load(Ordering::SeqCst) == this_seek {
                    let _ = sink_c.try_seek(target);
                }
                let _ = done_tx.send(());
            });
            let deadline = Instant::now() + SEEK_WAIT;
            loop {
                let _ = output.send(OutputEvent::Pump);
                match done_rx.recv_timeout(Duration::from_millis(10)) {
                    Err(RecvTimeoutError::Timeout) if Instant::now() < deadline => {}
                    _ => return,
                }
            }
        });
        true
    }
    pub fn status(&self) -> PlaybackStatus {
        let guard = self.sink.lock().unwrap_or_else(|e| e.into_inner());
        let (buffered, total_bytes) = crate::stream::last_fetch_head();
        match &guard.1 {
            Some(s) => PlaybackStatus {
                queued: s.len() as u32,
                finished: s.empty(),
                paused: s.is_paused(),
                position: s.get_pos().as_secs_f64(),
                epoch: guard.0,
                buffered,
                total_bytes,
            },
            None => PlaybackStatus {
                queued: 0,
                finished: true,
                paused: true,
                position: 0.0,
                epoch: guard.0,
                buffered,
                total_bytes,
            },
        }
    }
}

impl Default for AudioController {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn controller_without_device() -> (AudioController, std::sync::mpsc::Receiver<AudioCmd>) {
        let (tx, rx) = channel();
        (AudioController {
            tx: Mutex::new(tx),
            output: channel().0,
            latest_seek: Arc::default(),
            sink: Arc::new(Mutex::new((0, None))),
            next_epoch: AtomicU64::new(0),
            stream_request: Arc::new(AtomicU64::new(0)),
            agc: Arc::new(AtomicBool::new(false)),
            vol: Arc::new(Mutex::new(0.8)),
            last_err: Arc::new(Mutex::new(None)),
            info: Arc::new(Mutex::new(String::new())),
        }, rx)
    }

    #[test]
    fn seek_answers_even_when_nothing_pulls_samples() {
        // No device, no output thread: try_seek alone would wait forever and, as a
        // sync command, freeze the whole window.
        let (audio, _rx) = controller_without_device();
        let (mixer, _source) = rodio::mixer::mixer(2, 48_000);
        let sink = Sink::connect_new(&mixer);
        sink.append(rodio::buffer::SamplesBuffer::new(2, 48_000, vec![0.0f32; 96_000]));
        *audio.sink.lock().unwrap() = (1, Some(Arc::new(sink)));
        let started = Instant::now();
        audio.seek(0.5);
        assert!(started.elapsed() < SEEK_WAIT + Duration::from_secs(1));
    }

    #[test]
    fn cancelled_resolution_cannot_adopt_the_new_request() {
        let (audio, rx) = controller_without_device();
        let original_request = audio.begin_stream_request();
        assert!(audio.stream_request_current(original_request));
        audio.stop(); // cancellation after resolver's check, before enqueue
        audio.play_url_current("http://127.0.0.1/unused".into(), 1.0, None, original_request);
        let _ = rx.recv().unwrap();
        match rx.recv().unwrap() {
            AudioCmd::PlayUrl(_, _, _, _, request) => assert_eq!(request, original_request),
            _ => panic!("expected stream play"),
        }
    }

    #[test]
    fn sink_operation_does_not_hold_the_controller_lock() {
        let (audio, _rx) = controller_without_device();
        let (sink, _output) = Sink::new();
        audio.sink.lock().unwrap().1 = Some(Arc::new(sink));
        audio.with_sink(|_| assert!(audio.sink.try_lock().is_ok(), "seek must not block stop/status"));
    }

    #[test]
    fn cancelled_prepared_sink_cannot_replace_the_active_sink() {
        let (audio, _rx) = controller_without_device();
        let request = audio.begin_stream_request();
        let (first, _first_output) = Sink::new();
        let first = Arc::new(first);
        assert!(replace_current_sink(&audio.sink, &audio.stream_request, request, 7, first.clone()));
        audio.stop();
        let (stale, _stale_output) = Sink::new();
        assert!(!replace_current_sink(&audio.sink, &audio.stream_request, request, 8, Arc::new(stale)));
        let guard = audio.sink.lock().unwrap();
        assert_eq!(guard.0, 7);
        assert!(Arc::ptr_eq(guard.1.as_ref().unwrap(), &first));
    }

    #[test]
    fn preparation_queue_bounds_concurrency_and_discards_obsolete_waiters() {
        let queue = preparation_queue();
        let current = Arc::new(AtomicU64::new(1));
        let gate = Arc::new((Mutex::new(false), std::sync::Condvar::new()));
        let (started_tx, started_rx) = channel();
        // Occupy the three workers, leaving all further work queued.
        for _ in 0..3 {
            let gate = gate.clone();
            let started = started_tx.clone();
            queue_preparation(&queue, current.clone(), 1, move || {
                started.send(()).unwrap();
                let (lock, cv) = &*gate;
                let mut released = lock.lock().unwrap();
                while !*released { released = cv.wait(released).unwrap(); }
            });
        }
        for _ in 0..3 { started_rx.recv_timeout(Duration::from_secs(2)).unwrap(); }
        let (opened_tx, opened_rx) = channel();
        queue_preparation(&queue, current.clone(), 1, move || { opened_tx.send(()).unwrap(); });
        let premature = opened_rx.recv_timeout(Duration::from_millis(50));
        current.store(2, Ordering::SeqCst);
        let (lock, cv) = &*gate;
        *lock.lock().unwrap() = true;
        cv.notify_all();
        assert!(matches!(premature, Err(std::sync::mpsc::RecvTimeoutError::Timeout)), "more than three probes ran concurrently");
        // Disconnection proves the obsolete task was discarded without running
        // its opening callback, rather than merely still waiting in the queue.
        assert!(matches!(opened_rx.recv_timeout(Duration::from_secs(2)), Err(std::sync::mpsc::RecvTimeoutError::Disconnected)));
        let (fresh_tx, fresh_rx) = channel();
        queue_preparation(&queue, current, 2, move || { fresh_tx.send(()).unwrap(); });
        fresh_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn local_duration_decodes_a_local_audio_file() {
        let path = std::env::temp_dir().join(format!(
            "music-player-local-duration-{}.wav",
            std::process::id()
        ));
        let sample_rate: u32 = 8_000;
        let data_len = sample_rate * 2;
        let mut wav = Vec::with_capacity(44 + data_len as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&sample_rate.to_le_bytes());
        wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        wav.resize(44 + data_len as usize, 0);
        std::fs::write(&path, wav).unwrap();

        let duration = local_duration(path.to_str().unwrap()).unwrap();
        let _ = std::fs::remove_file(path);
        assert_eq!(duration, 1);
    }

    struct StallingSource {
        rate: u32,
        pos: usize,
        total: usize,
        stall_at: usize,
        stall_dur: Duration,
        stalled: bool,
    }
    impl Iterator for StallingSource {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            if self.pos >= self.total {
                return None;
            }
            if !self.stalled && self.pos >= self.stall_at {
                self.stalled = true;
                thread::sleep(self.stall_dur);
            }
            let v = (self.pos % 1000) as f32 / 1000.0;
            self.pos += 1;
            Some(v)
        }
    }
    impl Source for StallingSource {
        fn current_span_len(&self) -> Option<usize> { None }
        fn channels(&self) -> u16 { 2 }
        fn sample_rate(&self) -> u32 { self.rate }
        fn total_duration(&self) -> Option<Duration> {
            Some(Duration::from_secs_f64(self.total as f64 / (self.rate as f64 * 2.0)))
        }
        fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
            let target = ((pos.as_secs_f64() * self.rate as f64) as usize) * 2;
            self.pos = target.min(self.total);
            Ok(())
        }
    }

    #[test]
    fn buffered_source_absorbs_mid_track_decoder_stalls_without_blocking_consumer() {
        let rate = 16_000;
        let total = rate as usize * 2 * 2; // 2 seconds stereo
        let src = StallingSource {
            rate,
            pos: 0,
            total,
            // Stall 180 ms after 0.5s — well within the 400 ms PCM buffer.
            stall_at: rate as usize * 2 / 2,
            stall_dur: Duration::from_millis(180),
            stalled: false,
        };
        let mut buffered = BufferedSource::new(src);
        // Let the producer fill the 400 ms ring cushion before real-time playback starts.
        thread::sleep(Duration::from_millis(60));
        let start = Instant::now();
        // Pull 300 ms of PCM at real-time speed (~10 ms chunks) right across the 180 ms stall.
        let chunk = (rate as usize * 2) / 100;
        let mut pulled = 0usize;
        let mut max_pull = Duration::ZERO;
        while pulled < rate as usize * 2 {
            let t0 = Instant::now();
            for _ in 0..chunk {
                assert!(buffered.next().is_some());
            }
            max_pull = max_pull.max(t0.elapsed());
            pulled += chunk;
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            max_pull < Duration::from_millis(25),
            "WASAPI consumer must never block on decoder stalls (worst pull: {max_pull:?}, total: {:?})",
            start.elapsed()
        );
        // Seek clears stale buffered samples and jumps cleanly.
        buffered.try_seek(Duration::from_millis(1500)).expect("seek");
        let after_seek = buffered.next().expect("post-seek sample");
        assert!(after_seek.is_finite());
    }

    #[test]
    #[ignore = "explicit live YouTube network/decoder smoke test"]
    fn live_stream_starts_and_seeks_without_downloading_the_whole_track() {
        let id = std::env::var("MUSICPLAYER_TEST_VIDEO").unwrap_or_else(|_| "dQw4w9WgXcQ".into());
        let started = std::time::Instant::now();
        let url = tauri::async_runtime::block_on(crate::ytnative::stream_url(&id)).expect("live URL resolution");
        let resolved = started.elapsed();
        let mut source = open_url_source(url, None, false, Arc::new(|| false)).expect("HTTP decoder must open");
        let samples = source.sample_rate() as usize * source.channels() as usize;
        let head: Vec<_> = source.by_ref().take(samples).collect();
        assert_eq!(head.len(), samples);
        assert!(head.iter().all(|s| s.is_finite()));
        let initial = started.elapsed();
        source.try_seek(Duration::from_secs(45)).expect("seek to a later part");
        assert_eq!(source.by_ref().take(samples).count(), samples);
        // Exercise multiple HTTP blocks, not just the already buffered intro.
        assert_eq!(source.by_ref().take(samples * 100).count(), samples * 100);
        eprintln!("live stream: resolution={resolved:?}, first decoded second={initial:?}, seek decoded successfully");
    }
}
