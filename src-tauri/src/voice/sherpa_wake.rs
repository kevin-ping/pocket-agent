// sherpa_wake.rs — Streaming local KWS with optional owner voice verification
// Audio is sent as ordered 200 ms PCM blocks to the local Python KWS runtime.
// Keyword detection and selected-speaker verification must both pass when
// owner-only mode is enabled. Whisper is reserved for post-wake dictation.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use base64::Engine;

use crate::voice::record::{start_streaming_capture, stop_streaming_capture, StreamingHandle, OWNER_WAKE};

/// STT server URL for HTTP-based speaker embedding (bypasses macOS 12 ORT C API mismatch).
const STT_SERVER_URL: &str = "http://127.0.0.1:8651";

// ── Constants ────────────────────────────────────────────────────────────────

const TARGET_SR: u32 = 16000;
const READ_TIMEOUT_MS: u64 = 50;

// Cooldown after a detection (avoid re-trigger on same utterance)


// ── Paths ────────────────────────────────────────────────────────────────────


pub fn voiceprints_dir() -> std::path::PathBuf {
    dirs::home_dir()
        .unwrap_or_default()
        .join(".pocket-agent")
        .join("voiceprints")
}

/// The microphone a voiceprint sample was recorded on. A speaker holds at most
/// one sample per source; checks use the one effective_voiceprint picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VoiceSource {
    Desktop,
    Phone,
}

impl VoiceSource {
    pub const ALL: [VoiceSource; 2] = [VoiceSource::Desktop, VoiceSource::Phone];

    /// Where wake and conversation listen right now.
    pub fn current() -> VoiceSource {
        if crate::voice::remote::is_online() {
            VoiceSource::Phone
        } else {
            VoiceSource::Desktop
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            VoiceSource::Desktop => "desktop",
            VoiceSource::Phone => "phone",
        }
    }

    /// `{name}.bin` (the original, desktop) or `{name}.phone.bin`. Names
    /// cannot contain '.', so `Me.phone` is never a speaker of its own.
    fn suffix(self) -> &'static str {
        match self {
            VoiceSource::Desktop => ".bin",
            VoiceSource::Phone => ".phone.bin",
        }
    }
}

/// The samples `name` has in `dir`, desktop first. Empty = no voiceprint
/// (including an invalid name).
pub fn voiceprint_paths(dir: &std::path::Path, name: &str) -> Vec<(VoiceSource, std::path::PathBuf)> {
    if validate_speaker_name(name).is_err() {
        return Vec::new();
    }
    VoiceSource::ALL
        .iter()
        .map(|&source| (source, dir.join(format!("{}{}", name, source.suffix()))))
        .filter(|(_, path)| path.is_file())
        .collect()
}

/// The one sample to score against while listening on `source`: the phone
/// sample on the phone when there is one, otherwise the desktop sample. None
/// means no voiceprint, and owner-only checks fail closed.
pub fn effective_voiceprint(
    dir: &std::path::Path,
    name: &str,
    source: VoiceSource,
) -> Option<(VoiceSource, std::path::PathBuf)> {
    let samples = voiceprint_paths(dir, name);
    let pick = |want: VoiceSource| samples.iter().find(|(s, _)| *s == want).cloned();
    match source {
        VoiceSource::Phone => pick(VoiceSource::Phone).or_else(|| pick(VoiceSource::Desktop)),
        VoiceSource::Desktop => pick(VoiceSource::Desktop),
    }
}

/// Which speaker and source a voiceprint file belongs to.
fn speaker_of(file_name: &str) -> Option<(String, VoiceSource)> {
    let (name, source) = match file_name.strip_suffix(VoiceSource::Phone.suffix()) {
        Some(name) => (name, VoiceSource::Phone),
        None => (file_name.strip_suffix(VoiceSource::Desktop.suffix())?, VoiceSource::Desktop),
    };
    validate_speaker_name(name).ok()?;
    Some((name.to_string(), source))
}

// ── Global state ─────────────────────────────────────────────────────────────

static WAKE_ACTIVE: AtomicBool = AtomicBool::new(false);
static WAKE_PAUSED: AtomicBool = AtomicBool::new(false);

struct WakeState {
    stop_flag: Arc<AtomicBool>,
    worker: JoinHandle<()>,
}

fn wake_state_slot() -> &'static Mutex<Option<WakeState>> {
    static SLOT: OnceLock<Mutex<Option<WakeState>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

pub fn is_wake_active() -> bool {
    WAKE_ACTIVE.load(Ordering::Acquire)
}

pub fn pause_wake() {
    WAKE_PAUSED.store(true, Ordering::Release);
}

pub fn resume_wake() {
    WAKE_PAUSED.store(false, Ordering::Release);
}


// ── Cosine similarity ────────────────────────────────────────────────────────

fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let norm_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let norm_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm_a > 0.0 && norm_b > 0.0 {
        dot / (norm_a * norm_b)
    } else {
        0.0
    }
}

// ── RMS helper (mirrors conversation.rs) ──────────────────────────────────────────────

/// Downmix multi-channel samples to mono.
fn downmix_to_mono(samples: &[i16], channels: u16) -> Vec<i16> {
    if channels <= 1 {
        return samples.to_vec();
    }
    let ch = channels as usize;
    samples
        .chunks_exact(ch)
        .map(|c| {
            let sum: i32 = c.iter().map(|&s| s as i32).sum();
            (sum / ch as i32) as i16
        })
        .collect()
}

/// Streaming resampler to 16 kHz: a Hann-windowed sinc low-pass (63 taps,
/// 7.6 kHz cutoff) followed by linear interpolation. Enrollment resamples with
/// scipy's anti-aliased `resample_poly`; plain interpolation here folded the
/// microphone's >8 kHz content into the voice band and cut speaker similarity
/// against the same audio to ~0.7. Keeps filter history and the fractional
/// position between blocks, so chunked and one-shot output match.
struct Resampler16k {
    step: f64,
    taps: Vec<f32>,
    history: Vec<f32>,
    filtered: Vec<f32>,
    pos: f64,
}

impl Resampler16k {
    const TAPS: usize = 63;
    const CUTOFF_HZ: f64 = 7600.0;

    fn new(source_sr: u32) -> Self {
        // Upsampling adds no content above the source Nyquist: no filter needed.
        let taps = if source_sr <= TARGET_SR {
            vec![1.0]
        } else {
            let fc = Self::CUTOFF_HZ / source_sr as f64;
            let m = (Self::TAPS - 1) as f64;
            let raw: Vec<f64> = (0..Self::TAPS)
                .map(|n| {
                    let t = n as f64 - m / 2.0;
                    let sinc = if t == 0.0 { 1.0 } else { (2.0 * std::f64::consts::PI * fc * t).sin() / (2.0 * std::f64::consts::PI * fc * t) };
                    let hann = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * n as f64 / m).cos();
                    sinc * hann
                })
                .collect();
            let sum: f64 = raw.iter().sum();
            raw.iter().map(|h| (h / sum) as f32).collect()
        };
        Resampler16k {
            step: source_sr as f64 / TARGET_SR as f64,
            history: vec![0.0; taps.len() - 1],
            taps,
            filtered: Vec::new(),
            pos: 0.0,
        }
    }

    fn process(&mut self, mono: &[i16]) -> Vec<i16> {
        if self.step == 1.0 {
            return mono.to_vec();
        }
        let mut ext = std::mem::take(&mut self.history);
        ext.extend(mono.iter().map(|&s| s as f32));
        let n = self.taps.len();
        for window in ext.windows(n) {
            self.filtered.push(window.iter().zip(&self.taps).map(|(x, h)| x * h).sum());
        }
        self.history = ext[ext.len() - (n - 1)..].to_vec();

        let mut out = Vec::with_capacity((mono.len() as f64 / self.step) as usize + 1);
        while (self.pos as usize) + 1 < self.filtered.len() {
            let idx = self.pos as usize;
            let frac = (self.pos - idx as f64) as f32;
            let v = self.filtered[idx] * (1.0 - frac) + self.filtered[idx + 1] * frac;
            out.push(v.round().clamp(-32768.0, 32767.0) as i16);
            self.pos += self.step;
        }
        let consumed = (self.pos as usize).min(self.filtered.len());
        self.filtered.drain(..consumed);
        self.pos -= consumed as f64;
        out
    }
}

// ── Errors ───────────────────────────────────────────────────────────────────

/// Wake and voiceprint failures cross to the UI as a JSON string
/// `{"wake_error": code, "params": {...}}`; the UI maps the code to a localized
/// problem + fix (src/lib/wakeErrors.ts). Raw details go to the log only.
pub fn wake_error(code: &str, params: serde_json::Value) -> String {
    serde_json::json!({ "wake_error": code, "params": params }).to_string()
}

/// Map a stt-server KWS reply to a coded error. Its `detail` carries a code
/// for every failure the user can act on; anything else is logged and reported
/// as a generic wake service error.
fn kws_error(status: reqwest::StatusCode, body: &str) -> String {
    eprintln!("[wake] service {status}: {body}");
    let detail = serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .map(|v| v["detail"].clone())
        .unwrap_or_default();
    match detail["code"].as_str() {
        Some(code) => wake_error(code, detail["params"].clone()),
        None => wake_error("wake_service_error", serde_json::json!({})),
    }
}

// ── Start / Stop ─────────────────────────────────────────────────────────────

pub fn start_wake_listener(app: AppHandle, _threshold: f32, _speaker_name: Option<String>) -> Result<(), String> {
    if WAKE_ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("wake listener already active".into());
    }

    let (tx, rx) = mpsc::sync_channel::<Vec<i16>>(16);
    let overflow = Arc::new(AtomicBool::new(false));
    let overflow_capture = overflow.clone();
    let started = open_then_capture(
        |source| {
            let config = crate::commands::settings_repository::load()?;
            // Settled config, not a transient failure: say so without a request.
            if config.wake_phrase.trim().is_empty() {
                return Err(wake_error("wake_phrase_empty", serde_json::json!({})));
            }
            // Fixed for the session: a source switch restarts the listener.
            let config = kws_config(&config, source);
            let client = kws_client(5)?;
            let session = kws_open(&client, &config)?;
            Ok((config, client, session))
        },
        || {
            start_streaming_capture(OWNER_WAKE, move |samples, _sr| {
                if tx.try_send(samples.to_vec()).is_err() { overflow_capture.store(true, Ordering::Release); }
            })
            .map_err(|e| {
                eprintln!("[wake] mic capture: {}", e);
                wake_error("wake_mic_unavailable", serde_json::json!({}))
            })
        },
        |(_, client, session), handle| {
            if let Some(handle) = handle {
                stop_streaming_capture(handle);
            }
            let _ = client.delete(format!("{}/kws/session/{}", STT_SERVER_URL, session)).send();
        },
    );
    let ((config, client, session), stream_handle) = match started {
        Ok(v) => v,
        Err(e) => { WAKE_ACTIVE.store(false, Ordering::Release); return Err(e); }
    };

    let device_sr = stream_handle.sample_rate;
    let device_ch = stream_handle.channels;
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_flag_worker = stop_flag.clone();
    let app_worker = app.clone();

    let spawn = std::thread::Builder::new()
        .name("wake-worker".into())
        .spawn(move || {
            let result = wake_http_worker_loop(
                &app_worker,
                &rx,
                &stream_handle,
                device_sr,
                device_ch,
                &stop_flag_worker,
                config, client, session, overflow,
            );
            stop_streaming_capture(stream_handle);
            WAKE_ACTIVE.store(false, Ordering::Release);
            WAKE_PAUSED.store(false, Ordering::Release);
            match result {
                Ok(()) => {
                    eprintln!("[wake] listener exited normally");
                    let _ = app_worker.emit("wake-listener-stopped", ());
                }
                Err(e) => {
                    eprintln!("[wake] listener error: {}", e);
                    let _ = app_worker
                        .emit("wake-listener-error", serde_json::json!({ "error": e }));
                }
            }
        });

    let worker = match spawn {
        Ok(h) => h,
        Err(e) => {
            WAKE_ACTIVE.store(false, Ordering::Release);
            return Err(format!("worker spawn: {}", e));
        }
    };

    {
        let mut slot = wake_state_slot().lock().unwrap_or_else(|p| p.into_inner());
        *slot = Some(WakeState { stop_flag, worker });
    }

    let _ = app.emit("wake-listener-started", ());
    eprintln!("[wake] local KWS listener started");
    Ok(())
}

/// Opens a session configured for the current audio source, then starts the
/// capture. A source switch in between would leave the old source's session
/// (and voiceprint sample) listening on the new source, and the capture would
/// not look stale; it is undone instead and the caller retries.
fn open_then_capture<S, H>(
    open: impl FnOnce(VoiceSource) -> Result<S, String>,
    capture: impl FnOnce() -> Result<H, String>,
    close: impl FnOnce(&S, Option<H>),
) -> Result<(S, H), String> {
    // Read before the source: a switch stores the source, then bumps the epoch.
    let epoch = crate::voice::remote::source_epoch();
    let session = open(VoiceSource::current())?;
    let handle = match capture() {
        Ok(h) => h,
        Err(e) => {
            close(&session, None);
            return Err(e);
        }
    };
    if crate::voice::remote::source_epoch() != epoch {
        eprintln!("[wake] audio source switched while starting, undoing");
        close(&session, Some(handle));
        return Err("audio source switched while starting the wake listener".into());
    }
    Ok((session, handle))
}

pub fn stop_wake_listener() {
    if !WAKE_ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let state = {
        let mut slot = wake_state_slot().lock().unwrap_or_else(|p| p.into_inner());
        slot.take()
    };
    if let Some(state) = state {
        state.stop_flag.store(true, Ordering::Release);
        let _ = state.worker.join();
        // The audio-streaming thread is detached — it releases CAPTURE_OWNER
        // asynchronously after the stop signal.  Spin-wait briefly so callers
        // (e.g. start_enroll_recording) can immediately re-acquire capture.
        use crate::voice::record::{current_owner, OWNER_NONE};
        for _ in 0..100 {
            if current_owner() == OWNER_NONE {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

/// A persistent HTTP client feeds ordered PCM blocks into a dedicated KWS stream.
fn wake_http_worker_loop(
    app: &AppHandle,
    rx: &mpsc::Receiver<Vec<i16>>,
    stream: &StreamingHandle,
    device_sr: u32,
    device_ch: u16,
    stop_flag: &AtomicBool,
    config: serde_json::Value,
    client: reqwest::blocking::Client,
    mut session: String,
    overflow: Arc<AtomicBool>,
) -> Result<(), String> {
    let result = (|| {
        let mut pcm = Vec::new();
        let mut resampler = Resampler16k::new(device_sr);
        let mut sequence = 0u64;
        let mut was_paused = false;
        let mut last_sent = std::time::Instant::now();
        while !stop_flag.load(Ordering::Acquire) {
            if stream.is_stale() {
                // Phone attached or left; the frontend re-arms on the new source.
                eprintln!("[wake] audio source switched, stopping listener");
                break;
            }
            let paused = WAKE_PAUSED.load(Ordering::Acquire);
            let overflowed = overflow.swap(false, Ordering::AcqRel);
            let idle = last_sent.elapsed() > Duration::from_secs(10);
            let gap = overflowed || idle;
            if paused {
                was_paused = true;
                pcm.clear();
                let _ = rx.recv_timeout(Duration::from_millis(READ_TIMEOUT_MS));
                continue;
            }
            if was_paused || gap {
                eprintln!("[wake] session reset: resumed={} overflow={} idle={}", was_paused, overflowed, idle);
                while rx.try_recv().is_ok() {}
                let _ = client.delete(format!("{}/kws/session/{}", STT_SERVER_URL, session)).send();
                session = kws_open(&client, &config)?;
                sequence = 0;
                pcm.clear();
                resampler = Resampler16k::new(device_sr);
                was_paused = false;
                last_sent = std::time::Instant::now();
            }
            match rx.recv_timeout(Duration::from_millis(READ_TIMEOUT_MS)) {
                Ok(raw) => pcm.extend(resampler.process(&downmix_to_mono(&raw, device_ch))),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err("mic channel disconnected".into()),
            }
            while pcm.len() >= 3200 {
                let block: Vec<i16> = pcm.drain(..3200).collect();
                let bytes: Vec<u8> = block.iter().flat_map(|s| s.to_le_bytes()).collect();
                let v = kws_response(client.post(format!("{}/kws/audio/{}?sequence={}", STT_SERVER_URL, session, sequence))
                    .header("content-type", "application/octet-stream").body(bytes).send())?;
                sequence += 1;
                last_sent = std::time::Instant::now();
                // Never apply results from audio submitted before a stop/pause.
                if stop_flag.load(Ordering::Acquire) || WAKE_PAUSED.load(Ordering::Acquire) || overflow.load(Ordering::Acquire) {
                    break;
                }
                if v["keyword_match"].as_bool() == Some(true) {
                    log_speaker_score(&v, &config, device_sr);
                }
                if v["keyword_match"].as_bool() == Some(true) && v["speaker_match"].as_bool() == Some(true) {
                    // Suspend until the conversation releases the microphone.
                    WAKE_PAUSED.store(true, Ordering::Release);
                    crate::voice::hotkey::set_active_state(true);
                    let _ = app.emit("fn-key-down", ());
                    crate::voice::remote::wake_phone();
                    pcm.clear();
                    break;
                }
            }
        }
        Ok(())
    })();
    let _ = client.delete(format!("{}/kws/session/{}", STT_SERVER_URL, session)).send();
    result
}

pub fn kws_client(timeout: u64) -> Result<reqwest::blocking::Client, String> {
    let token = std::fs::read_to_string(voiceprints_dir().parent().unwrap().join("server.token"))
        .map_err(|_| wake_error("wake_service_unavailable", serde_json::json!({})))?;
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert("authorization", format!("Bearer {}", token.trim()).parse().map_err(|_| "Invalid voice service token")?);
    headers.insert("origin", "tauri://localhost".parse().unwrap());
    reqwest::blocking::Client::builder().default_headers(headers)
        .timeout(Duration::from_secs(timeout)).build().map_err(|e| e.to_string())
}

fn kws_response(response: Result<reqwest::blocking::Response, reqwest::Error>) -> Result<serde_json::Value, String> {
    let response = response.map_err(|e| {
        eprintln!("[wake] service unreachable: {e}");
        wake_error("wake_service_unavailable", serde_json::json!({}))
    })?;
    let status = response.status();
    let text = response.text().map_err(|e| e.to_string())?;
    if !status.is_success() { return Err(kws_error(status, &text)); }
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// `source` picks which voiceprint sample the detector scores against.
pub fn kws_config(config: &crate::commands::config::AppConfig, source: VoiceSource) -> serde_json::Value {
    serde_json::json!({"phrase": config.wake_phrase, "kws_threshold": config.wake_kws_threshold,
        "owner_only": config.wake_owner_only, "speaker": config.last_enrolled_speaker,
        "speaker_threshold": config.wake_word_threshold, "voice_source": source.as_str()})
}

fn kws_open(client: &reqwest::blocking::Client, config: &serde_json::Value) -> Result<String, String> {
    let v = kws_response(client.post(format!("{}/kws/session", STT_SERVER_URL)).json(config).send())?;
    v["session"].as_str().map(String::from).ok_or_else(|| "Missing wake session".into())
}

pub fn kws_model_action(install: bool) -> Result<serde_json::Value, String> {
    let client = kws_client(if install { 180 } else { 5 })?;
    if install {
        kws_response(client.post(format!("{}/kws/install", STT_SERVER_URL)).body("").send())
    } else {
        kws_response(client.get(format!("{}/kws/status", STT_SERVER_URL)).send())
    }
}

/// What the detector would listen for: `{text, tokens}`, or a coded wake error.
pub fn kws_pronounce(phrase: &str) -> Result<serde_json::Value, String> {
    kws_response(kws_client(5)?.get(format!("{}/kws/pronounce", STT_SERVER_URL))
        .query(&[("phrase", phrase)]).send())
}

pub fn test_wake_audio(path: &str, config: &crate::commands::config::AppConfig) -> Result<serde_json::Value, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut reader = hound::WavReader::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let spec = reader.spec();
    let samples: Vec<i16> = reader.samples::<i16>().collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    let samples = Resampler16k::new(spec.sample_rate).process(&downmix_to_mono(&samples, spec.channels));
    // The settings page records the test on this computer's microphone.
    let config = kws_config(config, VoiceSource::Desktop);
    let v = kws_check_samples(&samples, &config, "0")?;
    if v["keyword_match"].as_bool() == Some(true) {
        log_speaker_score(&v, &config, spec.sample_rate);
    }
    Ok(v)
}

fn log_speaker_score(v: &serde_json::Value, config: &serde_json::Value, device_sr: u32) {
    eprintln!(
        "[wake] speaker score={:.2} threshold={:.2} device_sr={}",
        v["score"].as_f64().unwrap_or(0.0),
        config["speaker_threshold"].as_f64().unwrap_or(0.0),
        device_sr,
    );
}

/// Start offsets (ms) tried for each 3 s interruption window. Over PA's speech
/// the spotter mostly fires only when the clip starts shortly before the
/// phrase, so with a single start a fresh phrase at the end of the window was
/// caught one or two windows (0.8-1.6 s) later. Replays of real windows
/// (2026-11-27) caught it at the first window in 5 of 8 turns with these starts,
/// later in none. 0 comes first; a decode is ~20 ms and the first full match
/// stops the rest.
const INTERRUPT_STARTS_MS: &str = "0,320,640,960,1280,1600,1920,2240";

fn kws_check_samples(samples: &[i16], config: &serde_json::Value, starts_ms: &str) -> Result<serde_json::Value, String> {
    let part = reqwest::blocking::multipart::Part::bytes(i16_to_wav(samples, TARGET_SR))
        .file_name("wake.wav").mime_str("audio/wav").map_err(|e| e.to_string())?;
    let form = reqwest::blocking::multipart::Form::new()
        .part("file", part)
        .text("config", config.to_string())
        .text("starts_ms", starts_ms.to_string());
    kws_response(kws_client(10)?.post(format!("{}/kws/check", STT_SERVER_URL)).multipart(form).send())
}

#[derive(Debug)]
pub struct WakeCheckResult {
    pub speaker_match: bool,
    pub keyword_match: bool,
    pub keyword_text: String,
    pub score: f64,
    /// Start offset of the clip that produced this result.
    pub start_ms: u32,
}

impl WakeCheckResult {
    pub fn interrupts(&self) -> bool {
        self.speaker_match && self.keyword_match && !self.keyword_text.trim().is_empty()
    }
}

/// Reuse enrolled keyword AND speaker verification during playback. Errors fail
/// closed: generic speech, noise or an unavailable service cannot interrupt.
/// Speaker verification reduces speaker echo false positives; it is not AEC.
/// The caller logs the result (conversation.rs keeps per-turn statistics).
pub fn check_interrupt_wake(samples: &[i16], sr: u32, threshold: f32) -> Result<WakeCheckResult, String> {
    wake_http_check(samples, sr, 1, threshold)
}

/// Send audio buffer to Python /wake/check endpoint.
fn wake_http_check(
    raw_samples: &[i16],
    device_sr: u32,
    device_ch: u16,
    threshold: f32,
) -> Result<WakeCheckResult, String> {
    let config = crate::commands::settings_repository::load()?;
    let mono = downmix_to_mono(raw_samples, device_ch);
    let samples = Resampler16k::new(device_sr).process(&mono);
    let mut config = kws_config(&config, VoiceSource::current());
    config["speaker_threshold"] = serde_json::json!(threshold);
    let v = kws_check_samples(&samples, &config, INTERRUPT_STARTS_MS)?;
    Ok(WakeCheckResult {
        speaker_match: v["speaker_match"].as_bool().unwrap_or(false),
        keyword_match: v["keyword_match"].as_bool().unwrap_or(false),
        keyword_text: v["keyword_text"].as_str().unwrap_or("").to_string(),
        score: v["score"].as_f64().unwrap_or(0.0),
        start_ms: v["start_ms"].as_u64().unwrap_or(0) as u32,
    })
}

/// Build minimal WAV bytes from mono i16 samples.
fn i16_to_wav(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_len = samples.len() * 2;
    let mut wav = Vec::with_capacity(44 + data_len);
    // RIFF header
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    // fmt chunk
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes()); // chunk size
    wav.extend_from_slice(&1u16.to_le_bytes());  // PCM
    wav.extend_from_slice(&1u16.to_le_bytes());  // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    let byte_rate = sample_rate * 2; // 16-bit mono
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());  // block align
    wav.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    // data chunk
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data_len as u32).to_le_bytes());
    for &s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    wav
}

//

//

//

// ── Speaker enrollment / verification ────────────────────────────────────────

#[derive(Debug, Serialize)]
pub struct EnrollResult {
    pub ok: bool,
    pub speaker_id: String,
    pub duration_s: f32,
    pub wake_text: String,
}

#[derive(Debug, Serialize)]
pub struct VerifyResult {
    pub verified: bool,
    pub speaker: Option<String>,
    pub confidence: f32,
}

#[derive(Debug, Serialize)]
pub struct SpeakerInfo {
    pub name: String,
    pub enrolled_at: String,
}

#[derive(Debug, Serialize)]
pub struct SampleInfo {
    pub source: VoiceSource,
    pub recorded_at: String,
}

fn modified_at(path: &std::path::Path) -> String {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map(|t| {
            let dt: chrono::DateTime<chrono::Utc> = t.into();
            dt.format("%Y-%m-%dT%H:%M:%SZ").to_string()
        })
        .unwrap_or_default()
}



/// Read WAV duration from header without decoding the whole file.
fn wav_duration_from_header(path: &str) -> f32 {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else { return 0.0 };
    let mut header = [0u8; 44];
    if f.read_exact(&mut header).is_err() { return 0.0; }
    let channels = u16::from_le_bytes([header[22], header[23]]) as u32;
    let sample_rate = u32::from_le_bytes([header[24], header[25], header[26], header[27]]);
    let bits_per_sample = u16::from_le_bytes([header[34], header[35]]) as u32;
    let data_size = u32::from_le_bytes([header[40], header[41], header[42], header[43]]);
    let bytes_per_frame = channels * (bits_per_sample / 8);
    if sample_rate == 0 || bytes_per_frame == 0 { return 0.0; }
    data_size as f32 / (sample_rate as f32 * bytes_per_frame as f32)
}

const EMBEDDING_DIM: usize = 192;

#[derive(Debug, Clone, PartialEq)]
pub struct OwnerScore {
    pub score: f32,
    pub trimmed: Option<f32>,
    pub speech_s: Option<f32>,
    pub trim_error: Option<String>,
}

struct EmbeddingResponse {
    embedding: Vec<f32>,
    embedding_trimmed: Option<Vec<f32>>,
    speech_s: Option<f32>,
    trim_error: Option<String>,
}

fn validate_embedding(emb: &[f32], expected_dim: usize, label: &str) -> Result<(), String> {
    if emb.len() != expected_dim {
        return Err(format!("{} dim mismatch: {} != {}", label, emb.len(), expected_dim));
    }
    if emb.iter().any(|x| !x.is_finite()) {
        return Err(format!("{} contains non-finite values", label));
    }
    let norm_sq: f64 = emb.iter().map(|&x| (x as f64) * (x as f64)).sum();
    if !norm_sq.is_finite() || norm_sq <= 0.0 {
        return Err(format!("{} has zero norm", label));
    }
    Ok(())
}

fn decode_embedding_b64(emb_b64: &str, label: &str) -> Result<Vec<f32>, String> {
    let emb_bytes = base64::engine::general_purpose::STANDARD
        .decode(emb_b64)
        .map_err(|e| format!("{} base64 decode failed: {}", label, e))?;
    if emb_bytes.len() % 4 != 0 {
        return Err(format!("{} byte length {} not divisible by 4", label, emb_bytes.len()));
    }
    Ok(emb_bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect())
}

/// Extract speaker embedding via HTTP to the Python STT server.
/// Bypasses the native sherpa-onnx C API which has an ORT version mismatch on macOS 12.
fn extract_embedding_http(wav_path: &str) -> Result<Vec<f32>, String> {
    extract_embedding_http_with_trimmed(wav_path, false).map(|r| r.embedding)
}

fn extract_embedding_http_with_trimmed(wav_path: &str, trimmed: bool) -> Result<EmbeddingResponse, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let file_bytes = std::fs::read(wav_path)
        .map_err(|e| format!("读取 WAV 失败: {}", e))?;

    let file_name = std::path::PathBuf::from(wav_path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    let part = reqwest::blocking::multipart::Part::bytes(file_bytes)
        .file_name(file_name)
        .mime_str("audio/wav")
        .map_err(|e| format!("mime error: {}", e))?;

    let mut form = reqwest::blocking::multipart::Form::new().part("file", part);
    if trimmed {
        form = form.text("trimmed", "1");
    }

    let resp = client
        .post(format!("{}/speaker/embed", STT_SERVER_URL))
        .multipart(form)
        .send()
        .map_err(|e| format!("embedding HTTP 请求失败: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        return Err(format!("stt-server /speaker/embed 返回 {}: {}", status, body));
    }

    let v: serde_json::Value = resp.json()
        .map_err(|e| format!("解析 JSON 失败: {}", e))?;

    let emb_b64 = v["embedding"].as_str().ok_or("missing embedding field")?;
    let embedding = decode_embedding_b64(emb_b64, "embedding")?;

    let mut trim_error = v["trim_error"].as_str().map(String::from);
    let embedding_trimmed = match v["embedding_trimmed"].as_str() {
        Some(b64) => match decode_embedding_b64(b64, "embedding_trimmed") {
            Ok(vec) => Some(vec),
            Err(e) => {
                if trim_error.is_none() {
                    trim_error = Some(e);
                }
                None
            }
        },
        None => None,
    };
    let speech_s = v["speech_s"].as_f64().map(|x| x as f32).filter(|x| x.is_finite());

    Ok(EmbeddingResponse {
        embedding,
        embedding_trimmed,
        speech_s,
        trim_error,
    })
}

/// Enroll voice identity; explicit KWS settings define the wake phrase.
pub fn enroll_speaker(name: &str, wav_path: &str, source: VoiceSource) -> Result<EnrollResult, String> {
    validate_speaker_name(name)?;
    let duration_s = wav_duration_from_header(wav_path);

    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("enroll HTTP client: {}", e))?;

    let file_bytes = std::fs::read(wav_path)
        .map_err(|e| format!("read WAV: {}", e))?;

    let file_name = std::path::PathBuf::from(wav_path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    let file_part = reqwest::blocking::multipart::Part::bytes(file_bytes)
        .file_name(file_name)
        .mime_str("audio/wav")
        .map_err(|e| format!("mime: {}", e))?;

    let form = reqwest::blocking::multipart::Form::new()
        .part("file", file_part)
        .text("name", name.to_string())
        .text("source", source.as_str());

    let resp = client
        .post(format!("{}/speaker/enroll", STT_SERVER_URL))
        .multipart(form)
        .send()
        .map_err(|e| {
            eprintln!("[sherpa] enroll HTTP: {}", e);
            wake_error("wake_service_unavailable", serde_json::json!({}))
        })?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        eprintln!("[sherpa] enroll server returned {}: {}", status, body);
        // 503: speech detection is down, so recording again cannot help.
        let code = if status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
            "wake_service_unavailable"
        } else {
            "voiceprint_enroll_failed"
        };
        return Err(wake_error(code, serde_json::json!({})));
    }

    let _v: serde_json::Value = resp.json()
        .map_err(|e| format!("enroll JSON: {}", e))?;

    eprintln!(
        "[sherpa] enrolled '{}' from {} (dur={:.1}s) — voice identity saved",
        name, source.as_str(), duration_s
    );

    Ok(EnrollResult {
        ok: true,
        speaker_id: name.to_string(),
        duration_s,
        wake_text: String::new(),
    })
}


/// Training mode: append wake keyword variant via Python STT server.
/// Unlike enroll (which resets variants), this only appends a new variant.
pub fn train_speaker(name: &str, wav_path: &str) -> Result<EnrollResult, String> {
    validate_speaker_name(name)?;
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("train HTTP client: {}", e))?;

    let file_bytes = std::fs::read(wav_path)
        .map_err(|e| format!("read WAV: {}", e))?;

    let file_name = std::path::PathBuf::from(wav_path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    let file_part = reqwest::blocking::multipart::Part::bytes(file_bytes)
        .file_name(file_name)
        .mime_str("audio/wav")
        .map_err(|e| format!("mime: {}", e))?;

    let form = reqwest::blocking::multipart::Form::new()
        .part("file", file_part)
        .text("name", name.to_string());

    let resp = client
        .post(format!("{}/speaker/train", STT_SERVER_URL))
        .multipart(form)
        .send()
        .map_err(|e| format!("train HTTP: {}", e))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        return Err(format!("train server returned {}: {}", status, body));
    }

    let v: serde_json::Value = resp.json()
        .map_err(|e| format!("train JSON: {}", e))?;
    let wake_text = v["wake_text"].as_str().unwrap_or_default().trim();
    if v["ok"].as_bool() != Some(true)
        || wake_text.is_empty()
        || v["variant_count"].as_u64().unwrap_or(0) == 0
    {
        return Err("No usable wake phrase recognized. Please record again.".to_string());
    }

    eprintln!("[sherpa] train saved variant for '{}': '{}'", name, wake_text);

    Ok(EnrollResult {
        ok: true,
        speaker_id: name.to_string(),
        duration_s: 0.0,
        wake_text: wake_text.to_string(),
    })
}


/// Return the number of wake keyword variants for a speaker.
pub fn get_wake_variant_count(name: &str) -> usize {
    let vp_dir = voiceprints_dir();
    let wake_txt = vp_dir.join(format!("{}.wake.txt", name));
    if !wake_txt.exists() {
        return 0;
    }
    let Ok(data) = std::fs::read_to_string(&wake_txt) else { return 0 };
    if let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(&data) {
        arr.len()
    } else {
        0
    }
}

/// Return the wake keyword strings for a speaker.
pub fn get_wake_words(name: &str) -> Vec<String> {
    let vp_dir = voiceprints_dir();
    let wake_txt = vp_dir.join(format!("{}.wake.txt", name));
    if !wake_txt.exists() {
        return Vec::new();
    }
    let Ok(data) = std::fs::read_to_string(&wake_txt) else { return Vec::new() };
    serde_json::from_str::<Vec<String>>(&data).unwrap_or_default()
}

/// Remove one wake keyword for a speaker; returns the remaining list.
pub fn remove_wake_word(name: &str, word: &str) -> Vec<String> {
    let wake_txt = voiceprints_dir().join(format!("{}.wake.txt", name));
    let mut words = get_wake_words(name);
    words.retain(|w| w != word);
    if let Ok(data) = serde_json::to_string(&words) {
        let _ = std::fs::write(&wake_txt, data);
    }
    words
}

fn read_voiceprint(path: &std::path::Path) -> Result<Vec<f32>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("voiceprint {}: {}", path.display(), e))?;
    if bytes.len() % 4 != 0 {
        return Err(format!(
            "voiceprint {} byte length {} not divisible by 4",
            path.display(),
            bytes.len()
        ));
    }
    let emb: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    validate_embedding(&emb, EMBEDDING_DIM, "voiceprint")?;
    Ok(emb)
}

fn score_owner_embeddings(
    ref_emb: &[f32],
    full_emb: &[f32],
    trimmed_emb: Option<&[f32]>,
    speech_s: Option<f32>,
    mut trim_error: Option<String>,
) -> Result<OwnerScore, String> {
    validate_embedding(ref_emb, EMBEDDING_DIM, "voiceprint")?;
    validate_embedding(full_emb, ref_emb.len(), "embedding")?;
    let score = cosine_similarity(full_emb, ref_emb);
    if !score.is_finite() {
        return Err("non-finite cosine similarity".into());
    }
    let trimmed = match trimmed_emb {
        Some(t_emb) => match validate_embedding(t_emb, ref_emb.len(), "embedding_trimmed") {
            Ok(()) => {
                let t = cosine_similarity(t_emb, ref_emb);
                if t.is_finite() {
                    Some(t)
                } else {
                    if trim_error.is_none() {
                        trim_error = Some("non-finite trimmed cosine similarity".into());
                    }
                    None
                }
            }
            Err(e) => {
                if trim_error.is_none() {
                    trim_error = Some(e);
                }
                None
            }
        },
        None => None,
    };
    Ok(OwnerScore {
        score,
        trimmed,
        speech_s,
        trim_error,
    })
}

/// Cosine similarity between a WAV and each of one speaker's samples, from a
/// single embedding request. No sample is an error.
pub fn owner_scores(wav_path: &str, speaker: &str) -> Result<Vec<(VoiceSource, f32)>, String> {
    validate_speaker_name(speaker)?;
    let paths = voiceprint_paths(&voiceprints_dir(), speaker);
    if paths.is_empty() {
        return Err(format!("no voiceprint for {}", speaker));
    }
    let mut refs = Vec::new();
    for (source, path) in paths {
        refs.push((source, read_voiceprint(&path)?));
    }
    // Speech only, like the conversation gate: a clip without speech scores 0.
    let Some(probe) = extract_embedding_http_with_trimmed(wav_path, true)?.embedding_trimmed else {
        return Ok(refs.iter().map(|(source, _)| (*source, 0.0)).collect());
    };
    validate_embedding(&probe, EMBEDDING_DIM, "embedding")?;
    Ok(refs.iter().map(|(source, emb)| (*source, cosine_similarity(&probe, emb))).collect())
}

/// Cosine similarity between a WAV and one sample chosen by effective_voiceprint.
/// Requests full-clip and VAD-trimmed embeddings; the gate decides on the trimmed one.
pub fn owner_similarity(wav_path: &str, sample: &(VoiceSource, std::path::PathBuf)) -> Result<OwnerScore, String> {
    let ref_emb = read_voiceprint(&sample.1)?;
    let resp = extract_embedding_http_with_trimmed(wav_path, true)?;
    let result = score_owner_embeddings(
        &ref_emb,
        &resp.embedding,
        resp.embedding_trimmed.as_deref(),
        resp.speech_s,
        resp.trim_error,
    )?;
    eprintln!("[voice] speaker score ({} sample)={:.3}", sample.0.as_str(), result.score);
    Ok(result)
}

/// A speaker's samples with when each was recorded.
pub fn voiceprint_samples(name: &str) -> Result<Vec<SampleInfo>, String> {
    validate_speaker_name(name)?;
    Ok(voiceprint_paths(&voiceprints_dir(), name)
        .into_iter()
        .map(|(source, path)| SampleInfo { source, recorded_at: modified_at(&path) })
        .collect())
}

/// Verify: extract embedding from WAV, compare with all enrolled.
pub fn verify_speaker(wav_path: &str, threshold: Option<f32>) -> Result<VerifyResult, String> {
    let thr = threshold.unwrap_or(0.7);

    // Extract embedding via Python STT server (bypasses macOS 12 ORT C API mismatch)
    let probe = extract_embedding_http(wav_path)?;

    // Compare with all enrolled
    let vp_dir = voiceprints_dir();
    if !vp_dir.exists() {
        return Ok(VerifyResult {
            verified: false,
            speaker: None,
            confidence: 0.0,
        });
    }

    let mut best_name = String::new();
    let mut best_score: f32 = 0.0;

    for entry in std::fs::read_dir(&vp_dir).map_err(|e| format!("readdir: {}", e))? {
        let entry = entry.map_err(|e| format!("dirent: {}", e))?;
        let path = entry.path();
        // Both samples of a speaker count as that speaker.
        let Some((name, _)) = speaker_of(&entry.file_name().to_string_lossy()) else {
            continue;
        };

        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(_) => continue,
        };
        let ref_emb: Vec<f32> = bytes
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();

        let score = cosine_similarity(&probe, &ref_emb);
        if score > best_score {
            best_score = score;
            best_name = name;
        }
    }

    let verified = best_score >= thr && !best_name.is_empty();
    Ok(VerifyResult {
        verified,
        speaker: if verified { Some(best_name) } else { None },
        confidence: best_score,
    })
}

/// List enrolled speakers.
pub fn list_speakers() -> Result<Vec<SpeakerInfo>, String> {
    list_speakers_in(&voiceprints_dir())
}

/// One entry per speaker, whichever samples it has; dated by the newest.
fn list_speakers_in(vp_dir: &std::path::Path) -> Result<Vec<SpeakerInfo>, String> {
    if !vp_dir.exists() {
        return Ok(vec![]);
    }
    let mut out: Vec<SpeakerInfo> = Vec::new();
    for entry in std::fs::read_dir(vp_dir).map_err(|e| format!("readdir: {}", e))? {
        let entry = entry.map_err(|e| format!("dirent: {}", e))?;
        let Some((name, _)) = speaker_of(&entry.file_name().to_string_lossy()) else {
            continue;
        };
        let mtime = modified_at(&entry.path());
        match out.iter_mut().find(|s| s.name == name) {
            Some(known) => {
                if mtime > known.enrolled_at {
                    known.enrolled_at = mtime;
                }
            }
            None => out.push(SpeakerInfo { name, enrolled_at: mtime }),
        }
    }
    Ok(out)
}

/// Validate a speaker name: reject path-traversal and non-identifier chars.
fn validate_speaker_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 64 {
        return Err("name must be 1-64 chars".into());
    }
    if name.contains('.') || name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err("invalid name: path separators or dots not allowed".into());
    }
    if !name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') {
        return Err("name must be alphanumeric, underscore, or hyphen".into());
    }
    Ok(())
}

/// Remove an enrolled speaker: every sample it has.
pub fn remove_speaker(name: &str) -> Result<(), String> {
    remove_speaker_in(&voiceprints_dir(), name)
}

fn remove_speaker_in(base: &std::path::Path, name: &str) -> Result<(), String> {
    remove_samples_in(base, name, &VoiceSource::ALL)
}

/// Remove one of a speaker's samples; checks then fall back as
/// effective_voiceprint describes.
pub fn remove_voiceprint_sample(name: &str, source: VoiceSource) -> Result<(), String> {
    remove_samples_in(&voiceprints_dir(), name, &[source])
}

fn remove_samples_in(base: &std::path::Path, name: &str, sources: &[VoiceSource]) -> Result<(), String> {
    validate_speaker_name(name)?;
    let paths: Vec<_> = voiceprint_paths(base, name).into_iter().filter(|(s, _)| sources.contains(s)).collect();
    if paths.is_empty() {
        return Err(format!("resolve: no voiceprint for {}", name));
    }
    let base_canon = std::fs::canonicalize(base).unwrap_or_else(|_| base.to_path_buf());
    for (_, path) in paths {
        // Canonicalize both sides to ensure we stay inside voiceprints/
        let canon = std::fs::canonicalize(&path).map_err(|e| format!("resolve: {}", e))?;
        if !canon.starts_with(&base_canon) {
            return Err("path escapes voiceprints directory".into());
        }
        std::fs::remove_file(&canon).map_err(|e| format!("remove: {}", e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f64, sr: u32, len: usize, amp: f64) -> Vec<i16> {
        (0..len)
            .map(|i| (amp * (2.0 * std::f64::consts::PI * freq * i as f64 / sr as f64).sin()) as i16)
            .collect()
    }

    /// RMS of the settled middle, skipping filter start-up.
    fn rms(samples: &[i16]) -> f64 {
        let mid = &samples[samples.len() / 4..samples.len() * 3 / 4];
        (mid.iter().map(|&s| (s as f64).powi(2)).sum::<f64>() / mid.len() as f64).sqrt()
    }

    /// Review round 2: a switch while the KWS session opens must not leave
    /// the old source's session listening on the new source.
    #[test]
    fn source_switch_during_open_undoes_the_start() {
        let _t = crate::voice::remote::TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let closed = std::cell::Cell::new(None);
        let result = open_then_capture(
            |source| {
                crate::voice::remote::switch_source_for_test(source == VoiceSource::Desktop);
                Ok(source)
            },
            || Ok("capture"),
            |source, handle| closed.set(Some((*source, handle))),
        );
        let opened_on = if crate::voice::remote::is_online() { VoiceSource::Desktop } else { VoiceSource::Phone };
        crate::voice::remote::switch_source_for_test(false);
        assert!(result.unwrap_err().contains("switched"));
        assert_eq!(closed.get(), Some((opened_on, Some("capture"))));

        let result = open_then_capture(|source| Ok(source), || Ok("capture"), |_, _| panic!("closed without a switch"));
        assert_eq!(result.unwrap(), (VoiceSource::Desktop, "capture"));

        let result = open_then_capture(|source| Ok(source), || Err::<(), _>("busy".to_string()), |source, handle| closed.set(Some((*source, handle.map(|_| "capture")))));
        assert_eq!(result.unwrap_err(), "busy");
        assert_eq!(closed.get(), Some((VoiceSource::Desktop, None)));
    }

    #[test]
    fn resampler_passes_16k_through_and_thirds_48k() {
        let input = sine(1000.0, 16000, 1600, 8000.0);
        assert_eq!(Resampler16k::new(16000).process(&input), input);
        let out = Resampler16k::new(48000).process(&vec![0i16; 48000]);
        assert!((out.len() as i64 - 16000).abs() <= 1, "len {}", out.len());
    }

    #[test]
    fn resampler_rejects_aliasing_and_keeps_the_voice_band() {
        let tone = sine(12000.0, 48000, 48000, 10000.0);
        let aliased = Resampler16k::new(48000).process(&tone);
        let energy_ratio = (rms(&aliased) / rms(&tone)).powi(2);
        assert!(energy_ratio < 0.01, "12 kHz energy kept: {energy_ratio}");

        let voice = sine(1000.0, 48000, 48000, 10000.0);
        let gain = rms(&Resampler16k::new(48000).process(&voice)) / rms(&voice);
        assert!((gain - 1.0).abs() < 0.02, "1 kHz gain {gain}");
    }

    #[test]
    fn resampler_streaming_matches_one_shot() {
        for sr in [44100, 48000] {
            let signal: Vec<i16> = sine(700.0, sr, sr as usize, 6000.0)
                .iter()
                .zip(sine(9500.0, sr, sr as usize, 3000.0))
                .map(|(a, b)| a.saturating_add(b))
                .collect();
            let whole = Resampler16k::new(sr).process(&signal);
            let mut streaming = Resampler16k::new(sr);
            let chunked: Vec<i16> = signal.chunks(480).flat_map(|c| streaming.process(c)).collect();
            assert!((whole.len() as i64 - chunked.len() as i64).abs() <= 1);
            for (a, b) in whole.iter().zip(&chunked) {
                assert!((*a as i32 - *b as i32).abs() <= 1, "{sr}: {a} vs {b}");
            }
        }
    }

    #[test]
    fn owner_similarity_rejects_a_missing_sample() {
        // Must fail before reaching the embedding service.
        let gone = (VoiceSource::Desktop, std::path::PathBuf::from("/nonexistent/zz_missing_owner_test_7f3a.bin"));
        assert!(owner_similarity("/nonexistent.wav", &gone).is_err());
        assert!(owner_scores("/nonexistent.wav", "../etc").is_err());
        assert!(owner_scores("/nonexistent.wav", "zz_missing_owner_test_7f3a").is_err());
    }

    #[test]
    fn score_owner_embeddings_rejects_invalid_probe_and_ref() {
        let valid = vec![1.0f32; EMBEDDING_DIM];

        // Happy path: full + trimmed
        let mut trimmed_vec = vec![1.0f32; EMBEDDING_DIM];
        trimmed_vec[0] = -1.0;
        let ok = score_owner_embeddings(&valid, &valid, Some(&trimmed_vec), Some(1.2), None).unwrap();
        assert!((ok.score - 1.0).abs() < 1e-5);
        assert!(ok.trimmed.unwrap() < 1.0);
        assert_eq!(ok.speech_s, Some(1.2));
        assert!(ok.trim_error.is_none());

        // Invalid probe: NaN, +Inf, wrong dim, zero vector
        let mut nan_emb = valid.clone();
        nan_emb[3] = f32::NAN;
        assert!(score_owner_embeddings(&valid, &nan_emb, None, None, None).is_err());

        let mut inf_emb = valid.clone();
        inf_emb[5] = f32::INFINITY;
        assert!(score_owner_embeddings(&valid, &inf_emb, None, None, None).is_err());

        let short_emb = vec![1.0f32; EMBEDDING_DIM - 1];
        assert!(score_owner_embeddings(&valid, &short_emb, None, None, None).is_err());

        let zero_emb = vec![0.0f32; EMBEDDING_DIM];
        assert!(score_owner_embeddings(&valid, &zero_emb, None, None, None).is_err());

        // Invalid ref: NaN, +Inf, wrong dim, zero vector
        assert!(score_owner_embeddings(&nan_emb, &valid, None, None, None).is_err());
        assert!(score_owner_embeddings(&inf_emb, &valid, None, None, None).is_err());
        assert!(score_owner_embeddings(&short_emb, &valid, None, None, None).is_err());
        assert!(score_owner_embeddings(&zero_emb, &valid, None, None, None).is_err());

        // Invalid trimmed does NOT fail full score; records trim_error instead.
        let degraded = score_owner_embeddings(&valid, &valid, Some(&nan_emb), Some(0.8), None).unwrap();
        assert!((degraded.score - 1.0).abs() < 1e-5);
        assert!(degraded.trimmed.is_none());
        assert!(degraded.trim_error.as_deref().unwrap_or("").contains("non-finite"));
    }

    #[test]
    fn read_voiceprint_rejects_non_finite_wrong_dim_and_zero_files() {
        let dir = temp_voiceprints("validate-vp");
        let write_f32 = |name: &str, vals: &[f32]| {
            let p = dir.join(name);
            let bytes: Vec<u8> = vals.iter().flat_map(|v| v.to_le_bytes()).collect();
            std::fs::write(&p, bytes).unwrap();
            p
        };

        let ok_path = write_f32("ok.bin", &vec![1.0f32; EMBEDDING_DIM]);
        assert!(read_voiceprint(&ok_path).is_ok());

        let mut nan_vals = vec![1.0f32; EMBEDDING_DIM];
        nan_vals[0] = f32::NAN;
        assert!(read_voiceprint(&write_f32("nan.bin", &nan_vals)).is_err());

        let mut inf_vals = vec![1.0f32; EMBEDDING_DIM];
        inf_vals[0] = f32::INFINITY;
        assert!(read_voiceprint(&write_f32("inf.bin", &inf_vals)).is_err());

        assert!(read_voiceprint(&write_f32("zero.bin", &vec![0.0f32; EMBEDDING_DIM])).is_err());
        assert!(read_voiceprint(&write_f32("short.bin", &vec![1.0f32; 64])).is_err());

        let bad_bytes = dir.join("odd.bin");
        std::fs::write(&bad_bytes, b"123").unwrap();
        assert!(read_voiceprint(&bad_bytes).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_voiceprints(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("pa-voiceprints-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn voiceprint_paths_cover_each_combination() {
        let dir = temp_voiceprints("paths");
        let desktop = dir.join("Me.bin");
        let phone = dir.join("Me.phone.bin");
        assert!(voiceprint_paths(&dir, "Me").is_empty());
        std::fs::write(&desktop, b"x").unwrap();
        assert_eq!(voiceprint_paths(&dir, "Me"), vec![(VoiceSource::Desktop, desktop.clone())]);
        std::fs::write(&phone, b"x").unwrap();
        assert_eq!(
            voiceprint_paths(&dir, "Me"),
            vec![(VoiceSource::Desktop, desktop.clone()), (VoiceSource::Phone, phone.clone())]
        );
        std::fs::remove_file(&desktop).unwrap();
        assert_eq!(voiceprint_paths(&dir, "Me"), vec![(VoiceSource::Phone, phone)]);
        assert!(voiceprint_paths(&dir, "Me.phone").is_empty(), "a sample is not a speaker");
        assert!(voiceprint_paths(&dir, "../Me").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn effective_voiceprint_follows_the_audio_source() {
        use VoiceSource::{Desktop, Phone};
        let dir = temp_voiceprints("effective");
        let desktop = dir.join("Me.bin");
        let phone = dir.join("Me.phone.bin");
        let d = Some((Desktop, desktop.clone()));
        let p = Some((Phone, phone.clone()));
        // (desktop sample, phone sample) -> (on the desktop, on the phone)
        let cases = [
            ((false, false), (None, None)),
            ((true, false), (d.clone(), d.clone())),
            ((false, true), (None, p.clone())),
            ((true, true), (d.clone(), p.clone())),
        ];
        for ((has_desktop, has_phone), expected) in cases {
            for (path, present) in [(&desktop, has_desktop), (&phone, has_phone)] {
                let _ = std::fs::remove_file(path);
                if present {
                    std::fs::write(path, b"x").unwrap();
                }
            }
            let got = (effective_voiceprint(&dir, "Me", Desktop), effective_voiceprint(&dir, "Me", Phone));
            assert_eq!(got, expected, "desktop={has_desktop} phone={has_phone}");
        }
        assert_eq!(effective_voiceprint(&dir, "Me.phone", Desktop), None, "a sample is not a speaker");
        assert_eq!(effective_voiceprint(&dir, "../Me", Phone), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn phone_sample_is_part_of_its_speaker() {
        let dir = temp_voiceprints("speakers");
        for file in ["Me.bin", "Me.phone.bin", "Ann.phone.bin", "bad.name.bin", "notes.txt"] {
            std::fs::write(dir.join(file), b"x").unwrap();
        }
        let mut names: Vec<String> = list_speakers_in(&dir).unwrap().into_iter().map(|s| s.name).collect();
        names.sort();
        assert_eq!(names, ["Ann", "Me"]);
        assert_eq!(speaker_of("Me.phone.bin"), Some(("Me".into(), VoiceSource::Phone)));
        assert_eq!(speaker_of("Me.bin"), Some(("Me".into(), VoiceSource::Desktop)));
        assert_eq!(speaker_of("a.b.bin"), None);

        remove_speaker_in(&dir, "Me").unwrap();
        assert!(!dir.join("Me.bin").exists() && !dir.join("Me.phone.bin").exists());
        assert!(dir.join("Ann.phone.bin").exists());
        assert!(remove_speaker_in(&dir, "Me").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn removing_one_sample_keeps_the_other() {
        let dir = temp_voiceprints("remove-one");
        for file in ["Me.bin", "Me.phone.bin", "Ann.phone.bin"] {
            std::fs::write(dir.join(file), b"x").unwrap();
        }
        remove_samples_in(&dir, "Me", &[VoiceSource::Phone]).unwrap();
        assert!(dir.join("Me.bin").exists() && !dir.join("Me.phone.bin").exists());
        assert!(dir.join("Ann.phone.bin").exists());
        assert!(remove_samples_in(&dir, "Me", &[VoiceSource::Phone]).is_err(), "already gone");
        assert!(remove_samples_in(&dir, "../Me", &[VoiceSource::Desktop]).is_err());
        assert!(remove_samples_in(&dir, "Me.phone", &[VoiceSource::Desktop]).is_err());
        assert!(dir.join("Me.bin").exists());
        assert_eq!(effective_voiceprint(&dir, "Me", VoiceSource::Phone), Some((VoiceSource::Desktop, dir.join("Me.bin"))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn voice_source_serializes_to_two_fixed_values() {
        assert_eq!(serde_json::to_value(VoiceSource::Desktop).unwrap(), "desktop");
        assert_eq!(serde_json::to_value(VoiceSource::Phone).unwrap(), "phone");
        for bad in ["\"tablet\"", "\"../x\"", "\"Phone\"", "\"\""] {
            assert!(serde_json::from_str::<VoiceSource>(bad).is_err(), "{bad}");
        }
        assert_eq!(serde_json::from_str::<VoiceSource>("\"phone\"").unwrap(), VoiceSource::Phone);
    }

    #[test]
    fn kws_errors_keep_codes_and_drop_raw_detail() {
        let coded = kws_error(
            reqwest::StatusCode::SERVICE_UNAVAILABLE,
            r#"{"detail":{"code":"wake_engine_unsupported_os","params":{"current":"12.7.6","required":"13.4"},"message":"x"}}"#,
        );
        let v: serde_json::Value = serde_json::from_str(&coded).unwrap();
        assert_eq!(v["wake_error"], "wake_engine_unsupported_os");
        assert_eq!(v["params"]["current"], "12.7.6");

        for body in [r#"{"detail":"dlopen(/x/_sherpa_onnx.so): Symbol not found"}"#, "<html>502</html>"] {
            let generic = kws_error(reqwest::StatusCode::BAD_GATEWAY, body);
            assert_eq!(generic, wake_error("wake_service_error", serde_json::json!({})));
            assert!(!generic.contains("dlopen") && !generic.contains("502"));
        }
    }
}
