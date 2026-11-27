use chrono;
use crate::api::client::{HermesClient, StreamEvent};
use crate::commands::config::{get_api_key, get_api_url, get_api_agent, build_voice_hint};
use crate::AppState;
use futures_util::StreamExt;
use std::process::Command;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

static CURRENT_AUDIO_SINK: std::sync::OnceLock<std::sync::Mutex<Option<std::sync::Arc<rodio::Sink>>>> = std::sync::OnceLock::new();
use tauri::{AppHandle, Emitter, State};

/// Maximum concurrent audio items in the pipeline.
const MAX_AUDIO_QUEUE: usize = 10;

/// Jobs sent to the dedicated speak thread.
/// The thread processes them sequentially: TTS generate -> emit events -> play audio.
enum AudioCmd {
    Speak {
        text: String,
        emotion: String,
        voice: String,
        format: String,
        app: AppHandle,
        generation: u64,
        /// If true, emit chat-stream text events (used by push API).
        /// If false, only generate TTS and play (used by streaming TTS, text already displayed).
        show_text: bool,
        /// If true, this is a status announcement: skip all chat-audio-* events so
        /// the StatusPanel isn't cleared and the character isn't transitioned to "speaking".
        silent: bool,
    },
    Stop,
}

/// A prepared TTS audio file ready for playback.
struct PreparedAudio {
    tts_file: String,
    text: String,
    text_len: usize,
    generation: u64,
    show_text: bool,
    silent: bool,
    emotion: String,
    app: AppHandle,
}

static AUDIO_SENDER: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<AudioCmd>>> = std::sync::OnceLock::new();


static AUDIO_GENERATION: AtomicU64 = AtomicU64::new(0);
static AUDIO_QUEUE_DEPTH: AtomicUsize = AtomicUsize::new(0);
static TURN_GENERATION: AtomicU64 = AtomicU64::new(0);
/// Non-silent audio jobs submitted-but-not-yet-finished for the current AUDIO_GENERATION.
/// Used to fire chat-audio-done exactly once, when the LAST sentence of a (possibly
/// multi-sentence) turn finishes playing — not after every sentence.
static PENDING_NON_SILENT: AtomicI64 = AtomicI64::new(0);
/// True once the submitter (run_hermes_turn / speak_text) knows no more non-silent
/// jobs will be submitted for the current generation.
static SUBMISSION_DONE: AtomicBool = AtomicBool::new(true);
/// Generation for which chat-audio-done has already been emitted (dedup guard); 0 = none yet.
static AUDIO_DONE_EMITTED_GEN: AtomicU64 = AtomicU64::new(0);

fn current_audio_sink() -> &'static Mutex<Option<std::sync::Arc<rodio::Sink>>> {
    CURRENT_AUDIO_SINK.get_or_init(|| Mutex::new(None))
}

fn audio_sender() -> &'static Mutex<std::sync::mpsc::Sender<AudioCmd>> {
    AUDIO_SENDER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<AudioCmd>();
        let (prep_tx, prep_rx) = std::sync::mpsc::channel::<PreparedAudio>();

        // === Thread 1: TTS Generator ===
        // Receives AudioCmd::Speak, generates TTS, sends PreparedAudio to player
        {
            let prep_tx = prep_tx.clone();
            std::thread::Builder::new()
                .name("tts-gen".to_string())
                .spawn(move || {
                    for cmd in rx {
                        match cmd {
                            AudioCmd::Stop => {}
                            AudioCmd::Speak { text, emotion, voice, format, app, generation, show_text, silent } => {
                                if generation != AUDIO_GENERATION.load(Ordering::SeqCst) {
                                    audio_queue_release(generation);
                                    continue;
                                }

                                let (rate, volume) = emotion_to_prosody(&emotion);
                                let tts_file = tts_path(&format);
                                let still_wanted = || generation == AUDIO_GENERATION.load(Ordering::SeqCst);
                                let tts_ok = generate_tts_to(&text, &tts_file, &voice, rate, volume, &still_wanted);
                                eprintln!("[TTS-GEN] gen={} chars={} ok={}", generation, text.chars().count(), tts_ok);

                                let text_len = text.chars().count();

                                let _ = prep_tx.send(PreparedAudio {
                                    tts_file,
                                    text,
                                    text_len,
                                    generation,
                                    show_text,
                                    silent,
                                    emotion,
                                    app,
                                });
                            }
                        }
                    }
                })
                .expect("failed to spawn tts-gen thread");
        }

        // === Thread 2: Audio Player ===
        // Takes pre-generated audio files and plays them immediately
        std::thread::Builder::new()
            .name("audio-player".to_string())
            .spawn(move || {
                for prep in prep_rx {
                    if prep.generation != AUDIO_GENERATION.load(Ordering::SeqCst) {
                        audio_queue_release(prep.generation);
                        continue;
                    }

                    let tts_ok = !prep.tts_file.is_empty() && Path::new(&prep.tts_file).exists();

                    // Emit text events for push API
                    if prep.show_text {
                        let _ = prep.app.emit("chat-speaking-start", TypewriterStartPayload {
                            emotion: prep.emotion.clone(),
                            total_chars: prep.text_len,
                            has_audio: tts_ok,
                        });
                        let _ = prep.app.emit("chat-stream", ChatStreamPayload {
                            delta: prep.text.clone(),
                        });
                        let _ = prep.app.emit("chat-stream-end", ());
                    }

                    eprintln!("[PLAYER] gen={} chars={} audio={}", prep.generation, prep.text_len, tts_ok);

                    if tts_ok && crate::voice::remote::is_online() {
                        play_on_phone(&prep);
                    } else if tts_ok {
                        match rodio::OutputStream::try_default() {
                            Ok((stream, stream_handle)) => {
                                match rodio::Sink::try_new(&stream_handle) {
                                    Ok(sink) => {
                                        let sink = std::sync::Arc::new(sink);
                                        if let Ok(file) = std::fs::File::open(&prep.tts_file) {
                                            match rodio::Decoder::new(std::io::BufReader::new(file)) {
                                                Ok(source) => {
                                                    let mut installed = false;
                                                    {
                                                        // Serialize installation with stop_audio_queue: a decoded
                                                        // old sentence must not start after the stop took the sink.
                                                        let mut current = current_audio_sink().lock().unwrap();
                                                        if prep.generation == audio_generation() {
                                                            sink.append(source);
                                                            *current = Some(sink.clone());
                                                            installed = true;
                                                        }
                                                    }
                                                    if installed {
                                                        // Signal real audio start only after this generation wins the
                                                        // sink race. The frontend treats this as playback truth.
                                                        if !prep.silent {
                                                            let _ = prep.app.emit("chat-audio-playing", true);
                                                        } else {
                                                            // Status speech (e.g. tool announcements) moves the mouth
                                                            // without switching the UI into reply mode.
                                                            let _ = prep.app.emit("chat-status-audio-playing", ());
                                                        }
                                                        sink.sleep_until_end();
                                                        // Per-sentence end lets the frontend close the mouth during
                                                        // the inter-sentence TTS generation gap instead of flapping.
                                                        let _ = prep.app.emit("chat-audio-sentence-end", ());
                                                    }
                                                }
                                                Err(e) => eprintln!("[AUDIO] decode: {}", e),
                                            }
                                        }
                                        let mut current = current_audio_sink().lock().unwrap();
                                        if current.as_ref().map(|active| std::sync::Arc::ptr_eq(active, &sink)).unwrap_or(false) {
                                            *current = None;
                                        }
                                        drop(stream);
                                    }
                                    Err(e) => { eprintln!("[AUDIO] sink: {}", e); drop(stream); }
                                }
                            }
                            Err(e) => eprintln!("[AUDIO] no output: {}", e),
                        }
                    }

                    audio_queue_release(prep.generation);
                    let remaining = AUDIO_QUEUE_DEPTH.load(Ordering::SeqCst);
                    eprintln!("[AUDIO] done (gen={}, remaining={})", prep.generation, remaining);

                    // chat-audio-done fires once per turn, when every non-silent sentence
                    // submitted for this generation (see PENDING_NON_SILENT) has finished
                    // playing — not after each individual sentence.
                    // Only decrement for the generation the counter belongs to;
                    // a stale sentence finishing late would otherwise consume a
                    // current-generation credit and fire chat-audio-done early
                    // (or, symmetrically, never).
                    if !prep.silent
                        && prep.generation == AUDIO_GENERATION.load(Ordering::SeqCst)
                    {
                        PENDING_NON_SILENT.fetch_sub(1, Ordering::SeqCst);
                        maybe_emit_audio_done(&prep.app, prep.generation);
                        maybe_emit_audio_idle(&prep.app, prep.generation);
                    }
                }
            })
            .expect("failed to spawn audio-player thread");
        Mutex::new(tx)
    })
}

/// Phone output (FEAT-DEV1): the same events as the rodio path, but timed by
/// the phone's playing / done reports instead of the local sink.
fn play_on_phone(prep: &PreparedAudio) {
    let audio = match std::fs::read(&prep.tts_file) {
        Ok(bytes) => bytes,
        Err(e) => { eprintln!("[AUDIO] read for phone: {}", e); return; }
    };
    let generation = prep.generation;
    let started = crate::voice::remote::play_sentence(
        audio,
        || generation == audio_generation(),
        || {
            if !prep.silent {
                let _ = prep.app.emit("chat-audio-playing", true);
            } else {
                let _ = prep.app.emit("chat-status-audio-playing", ());
            }
        },
    );
    if started {
        let _ = prep.app.emit("chat-audio-sentence-end", ());
    }
}

/// Stop the pipeline and reset queue counter. Called on fn-key press and barge-in.
pub fn audio_generation() -> u64 { AUDIO_GENERATION.load(Ordering::SeqCst) }

/// Whether a sentence is playing on this computer's speakers right now.
pub fn local_audio_playing() -> bool {
    current_audio_sink()
        .lock()
        .map(|current| current.as_ref().is_some_and(|sink| !sink.empty()))
        .unwrap_or(false)
}

/// `reason` names the caller so every stop in the log can be traced.
pub fn stop_audio_queue(reason: &str) {
    eprintln!("[AUDIO] stop requested ({})", reason);
    AUDIO_GENERATION.fetch_add(1, Ordering::SeqCst);
    // Supersede any in-flight SSE turn so its sentence callback stops
    // reserving queue slots that will never be released (leak → queue
    // full → new turn's TTS silently dropped).
    TURN_GENERATION.fetch_add(1, Ordering::SeqCst);
    audio_queue_reset();
    let sink = current_audio_sink().lock().unwrap().take();
    if let Some(sink) = sink {
        sink.stop();
    }
    crate::voice::remote::clear();
    let _ = audio_sender().lock().unwrap().send(AudioCmd::Stop);
    schedule_wake_resume_after_grace();
}

/// FEAT-B4: schedule wake-listener resume after a short grace so the TTS tail
/// fading through speakers→mic doesn't immediately re-trigger detection. If a
/// new TTS chunk reserves a slot during the grace window, the resume is a
/// no-op (queue depth > 0 short-circuits).
fn schedule_wake_resume_after_grace() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(300));
        if AUDIO_QUEUE_DEPTH.load(Ordering::SeqCst) == 0 {
            crate::voice::sherpa_wake::resume_wake();
        }
    });
}

/// Sentences submitted and not yet played (switch_device waits for 0).
pub fn audio_queue_depth() -> usize {
    AUDIO_QUEUE_DEPTH.load(Ordering::SeqCst)
}

/// Hermes turns (UI or bridge) still running, however they end.
static TURNS_IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);

pub fn turn_in_flight() -> bool {
    TURNS_IN_FLIGHT.load(Ordering::SeqCst) > 0
}

/// Counts one turn for as long as it lives; dropping covers every return path.
struct TurnInFlight;

impl TurnInFlight {
    fn start() -> Self {
        TURNS_IN_FLIGHT.fetch_add(1, Ordering::SeqCst);
        TurnInFlight
    }
}

impl Drop for TurnInFlight {
    fn drop(&mut self) {
        TURNS_IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Check if queue is full (read-only, for API layer).
pub fn is_queue_full() -> bool {
    AUDIO_QUEUE_DEPTH.load(Ordering::SeqCst) >= MAX_AUDIO_QUEUE
}

/// Reserve a queue slot (atomic CAS). Returns false if full.
fn audio_queue_reserve() -> bool {
    loop {
        let current = AUDIO_QUEUE_DEPTH.load(Ordering::SeqCst);
        if current >= MAX_AUDIO_QUEUE { return false; }
        if AUDIO_QUEUE_DEPTH.compare_exchange(current, current + 1, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
            // FEAT-B4: first TTS chunk → suppress wake-word detection so the
            // assistant's own audio fed through speakers→mic can't self-trigger.
            if current == 0 {
                crate::voice::sherpa_wake::pause_wake();
            }
            return true;
        }
    }
}

/// Release a slot after playback finishes.
fn audio_queue_release(generation: u64) {
    if generation != AUDIO_GENERATION.load(Ordering::SeqCst) {
        return;
    }
    loop {
        let current = AUDIO_QUEUE_DEPTH.load(Ordering::SeqCst);
        if current == 0 {
            return;
        }
        if AUDIO_QUEUE_DEPTH
            .compare_exchange(current, current - 1, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            // FEAT-B4: last TTS chunk just finished → schedule wake resume
            // after a 300 ms grace window so the speaker tail doesn't retrigger.
            if current == 1 {
                schedule_wake_resume_after_grace();
            }
            return;
        }
    }
}

/// Reset counter on stop/cancel.
pub fn audio_queue_reset() {
    AUDIO_QUEUE_DEPTH.store(0, Ordering::SeqCst);
}

/// Reset chat-audio-done tracking for a freshly allocated speak generation
/// (called once per turn, before any sentences are submitted).
fn begin_audio_submission() {
    PENDING_NON_SILENT.store(0, Ordering::SeqCst);
    SUBMISSION_DONE.store(false, Ordering::SeqCst);
    AUDIO_DONE_EMITTED_GEN.store(0, Ordering::SeqCst);
}

/// Emit chat-audio-done exactly once for `generation`, once all of its non-silent
/// sentences have been submitted (SUBMISSION_DONE) and finished playing (PENDING_NON_SILENT <= 0).
fn maybe_emit_audio_done(app: &AppHandle, generation: u64) {
    if generation != AUDIO_GENERATION.load(Ordering::SeqCst) {
        return;
    }
    if !SUBMISSION_DONE.load(Ordering::SeqCst) {
        return;
    }
    if PENDING_NON_SILENT.load(Ordering::SeqCst) > 0 {
        return;
    }
    if AUDIO_DONE_EMITTED_GEN
        .compare_exchange(0, generation, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        eprintln!("[AUDIO] emitting chat-audio-done (gen={})", generation);
        let _ = app.emit("chat-audio-done", generation);
    }
}

/// Emit chat-audio-idle when everything submitted for `generation` has played but the
/// turn is still running (Hermes calling tools or composing the next part), so the
/// avatar can leave SPEAKING. speak_text sets SUBMISSION_DONE right after submitting,
/// so pushed / bridge speech never gets this event.
fn maybe_emit_audio_idle(app: &AppHandle, generation: u64) {
    if generation != AUDIO_GENERATION.load(Ordering::SeqCst) {
        return;
    }
    if SUBMISSION_DONE.load(Ordering::SeqCst) {
        return;
    }
    if PENDING_NON_SILENT.load(Ordering::SeqCst) > 0 {
        return;
    }
    eprintln!("[AUDIO] emitting chat-audio-idle (gen={})", generation);
    let _ = app.emit("chat-audio-idle", generation);
}

/// edge-tts binary: EDGE_TTS_BIN, else the PA venv's copy, else PATH. A PATH
/// lookup can hit an outdated user-site install that Microsoft rejects with 403.
fn edge_tts_bin() -> String {
    pick_edge_tts_bin(
        std::env::var("EDGE_TTS_BIN").ok(),
        &crate::voice::venv::venv_bin("edge-tts"),
    )
}

fn pick_edge_tts_bin(env_override: Option<String>, venv_bin: &std::path::Path) -> String {
    if let Some(bin) = env_override.filter(|b| !b.trim().is_empty()) {
        return bin;
    }
    if venv_bin.is_file() {
        return venv_bin.to_string_lossy().into_owned();
    }
    "edge-tts".to_string()
}

/// Detect language from text content using Unicode character ranges.
/// English is counted by word (space-separated), not by letter,
/// so "hello world" counts as en=2, not en=10.
fn detect_language(text: &str) -> &'static str {
    let mut ja = 0u32;
    let mut ko = 0u32;
    let mut zh = 0u32;
    let mut en = 0u32;

    for ch in text.chars() {
        match ch {
            '\u{3040}'..='\u{309F}' | '\u{30A0}'..='\u{30FF}' => ja += 1,
            '\u{AC00}'..='\u{D7AF}' => ko += 1,
            '\u{4E00}'..='\u{9FFF}' => zh += 1,
            _ => {}
        }
    }
    // Count English words (sequences of ASCII letters)
    for word in text.split_whitespace() {
        let ascii_letters: String = word.chars().filter(|c| c.is_ascii_alphabetic()).collect();
        if ascii_letters.len() >= 2 {
            en += 1;
        }
    }

    if ja > 0 { return "ja"; }
    if ko > 0 { return "ko"; }
    if zh > en && zh > 0 { return "zh"; }
    if en > 0 { return "en"; }
    "zh"
}

fn voice_lang(voice: &str) -> &str {
    voice.split('-').next().unwrap_or("zh")
}

fn select_voice(text: &str, primary: &str, aux1: &str, aux2: &str, fixed_lang: &str, _user_lang: &str) -> String {
    // 忽略 user_lang 参数，始终根据回复内容的语言来选择 TTS 语音
    // 这是为了支持：用户用中文问，但 LLM 返回日语/英语等情况
    if !fixed_lang.is_empty() {
        let forced_voice = match fixed_lang {
            "aux1" if !aux1.is_empty() => aux1,
            "aux2" if !aux2.is_empty() => aux2,
            _ => primary,
        };
        // Graceful degradation: if response language doesn't match forced voice,
        // fall back to auto-detection to avoid edge-tts NoAudioReceived error
        let forced_lang = voice_lang(forced_voice);
        let detected = detect_language(text);
        if forced_lang == detected {
            eprintln!("[TTS] fixed_lang={}, forcing voice: {} (matches detected: {})", fixed_lang, forced_voice, detected);
            return forced_voice.to_string();
        } else {
            eprintln!("[TTS] fixed_lang={} but detected={} — falling back to auto voice to avoid TTS failure", fixed_lang, detected);
            // Fall through to auto-detection below
        }
    }
    // 根据回复内容检测语言并选择对应的 TTS 语音
    let lang = detect_language(text);
    eprintln!("[TTS] response lang detected: {}", lang);
    for v in &[primary, aux1, aux2] {
        if !v.is_empty() && voice_lang(v) == lang {
            return v.to_string();
        }
    }
    // Fallback: try primary voice if no match
    primary.to_string()
}

pub fn build_bridge_session_key(source: &str, session_id: &str) -> String {
    format!("bridge:{}:{}", source.trim(), session_id.trim())
}

fn build_ui_turn_text(text: &str, primary: &str, aux1: &str, aux2: &str, fixed: &str) -> String {
    let forced_suffix = if !fixed.is_empty() {
        let voice = match fixed {
            "aux1" if !aux1.is_empty() => aux1,
            "aux2" if !aux2.is_empty() => aux2,
            _ => primary,
        };
        let lang_code = voice.split('-').next().unwrap_or("zh");
        let lang_name = match lang_code {
            "zh" => "Chinese",
            "ja" => "Japanese",
            "ko" => "Korean",
            "en" => "English",
            "fr" => "French",
            "de" => "German",
            "es" => "Spanish",
            _ => "Chinese",
        };
        format!(" Please reply in {}.", lang_name)
    } else {
        let detected = detect_language(text);
        let lang_name = match detected {
            "en" => "English",
            "ja" => "Japanese",
            "ko" => "Korean",
            _ => "Chinese",
        };
        format!(" Please reply in {}.", lang_name)
    };
    format!("{}{}", text, forced_suffix)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HermesTurnMode {
    Ui,
    Bridge,
}

/// UI turns only (same scope as the subagent lamp): a user-approved exception (2026-11-03)
/// to "PA only relays facts" — long research goes to a background subagent and PA
/// starts a turn when its result is in.
const DELEGATE_HINT: &str = "
LONG RESEARCH:
While you work the user hears only silence. Research or compiling material that will likely take more than about a minute (several searches, reading several pages, multi-step analysis) should go to a background subagent with delegate_task: first tell the user in one short spoken sentence that you have started and they can keep talking about other things, then end this turn. When the result is in, Pocket Agent will start a turn for you; then say the conclusion briefly and put the details on a page as the pocket-agent skill describes. Desktop tasks the user watches (computer_use) still run in the foreground.";

/// A fact, not advice (decision-20261028-230622): only while the phone camera is open.
const PHONE_CAMERA_HINT: &str = "
The user's phone camera is open in the Pocket Agent phone app. The phone_camera_snapshot tool (pocket_agent MCP server) returns its current frame.";

fn phone_camera_hint(camera_on: bool) -> &'static str {
    if camera_on { PHONE_CAMERA_HINT } else { "" }
}

/// Facts, not advice (FEAT-DEV1 / BUG-HINT1): where PA is at this message, once
/// the phone app has connected in this run. Stated as the live state so an
/// earlier device claim in the history (e.g. a refused switch_device) doesn't win.
const PHONE_DRIVING_HINT: &str = "
Right now (as of this message) Pocket Agent is on the user's phone: its phone app is open and in use (screen, microphone and speaker on the phone).";
const PHONE_PARKED_HINT: &str = "
Right now (as of this message) Pocket Agent is on this computer; its phone app is connected and on standby.";
const PHONE_GONE_HINT: &str = "
Right now (as of this message) Pocket Agent is on this computer; its phone app is not connected.";
const PHONE_LIVE_STATE: &str = " This is the live state at this message and can change between turns (for example when the user opens or closes the phone app); it is authoritative, and anything said earlier in this conversation about which device Pocket Agent is on may be out of date.";
/// Unless PA knows Hermes can't reach its MCP server (BUG-MCP3, api/mcp_status.rs).
const PHONE_SWITCH_TOOL: &str = " The switch_device tool (pocket_agent MCP server) moves Pocket Agent between the phone and this computer.";
/// Only on a definite no; Hermes may still re-enable the server itself, so it states only what is certain.
const PHONE_SWITCH_BY_HAND: &str = " The user can switch by hand in the phone app: Connect next to this computer in its device list moves Pocket Agent to the phone, Move to computer on the phone screen moves it back.";

/// `phone_ui`: a /ui page is attached; `seen`: the phone app connected at some point in this run;
/// `mcp_usable`: Hermes may have PA's MCP tools (false only on a definite no).
fn phone_device_hint(phone_ui: bool, parked: bool, seen: bool, mcp_usable: bool) -> String {
    let state = match (phone_ui, parked) {
        (true, false) => PHONE_DRIVING_HINT,
        (true, true) => PHONE_PARKED_HINT,
        (false, _) if seen || parked => PHONE_GONE_HINT,
        (false, _) => return String::new(),
    };
    let switch = if mcp_usable { PHONE_SWITCH_TOOL } else { PHONE_SWITCH_BY_HAND };
    format!("{state}{PHONE_LIVE_STATE}{switch}")
}

fn mode_hint(mode: HermesTurnMode) -> &'static str {
    match mode {
        HermesTurnMode::Ui => DELEGATE_HINT,
        HermesTurnMode::Bridge => "",
    }
}

struct HermesTurnRequest {
    text: String,
    session_id: String,
    voice_hint: Option<String>,
    context: Option<String>,
    mode: HermesTurnMode,
    /// Optional callback for streaming TTS: called with each complete sentence as LLM streams
    on_sentence: Option<std::sync::Arc<dyn Fn(&str) + Send + Sync>>,
    /// Generation captured at turn start. The streaming loop breaks out cleanly
    /// when `TURN_GENERATION` advances past this value.
    turn_gen: u64,
    /// Audio generation owned by this UI turn. Bridge turns do not submit audio
    /// directly, so they leave this empty.
    audio_gen: Option<u64>,
}

#[derive(serde::Serialize, Clone)]
struct ChatStreamPayload {
    delta: String,
}

#[derive(serde::Serialize, Clone)]
struct TypewriterStartPayload {
    emotion: String,
    total_chars: usize,
    has_audio: bool,
}

fn tts_path(format: &str) -> String {
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    match format {
        "mp3" => std::env::temp_dir().join(format!("pocket-agent-tts-{}.mp3", id)),
        _ => std::env::temp_dir().join(format!("pocket-agent-tts-{}.wav", id)),
    }
    .to_string_lossy()
    .into_owned()
}

fn emotion_to_prosody(emotion: &str) -> (&'static str, &'static str) {
    match emotion {
        "cheerful" => ("+15%", "+30%"),
        "sad"      => ("-20%", "-20%"),
        "angry"    => ("+20%", "+40%"),
        "calm"     => ("+0%", "-5%"),
        "excited"  => ("+15%", "+35%"),
        "whisper"  => ("-15%", "-30%"),
        "serious"  => ("-5%",  "+10%"),
        "friendly" => ("+5%",  "+10%"),
        _          => ("+0%",  "+0%"),
    }
}

/// One edge-tts run may take this long; a stuck handshake otherwise holds every
/// queued sentence behind it for a minute.
const TTS_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// edge-tts talks to Microsoft's cloud service, so a single socket timeout is
/// common; retry once before dropping the sentence. `keep_going` returns false
/// once nobody wants this sentence any more (barge-in): the run is killed and
/// not retried.
fn generate_tts_to(text: &str, path: &str, voice: &str, rate: &str, volume: &str, keep_going: &dyn Fn() -> bool) -> bool {
    generate_tts_with_timeout(text, path, voice, rate, volume, TTS_TIMEOUT, keep_going)
}

fn generate_tts_with_timeout(
    text: &str, path: &str, voice: &str, rate: &str, volume: &str,
    timeout: std::time::Duration, keep_going: &dyn Fn() -> bool,
) -> bool {
    if text.trim().is_empty() { return false; }
    if generate_tts_once(text, path, voice, rate, volume, timeout, keep_going) {
        return true;
    }
    if !keep_going() {
        return false;
    }
    eprintln!("[TTS] failed, retrying in 1s...");
    std::thread::sleep(std::time::Duration::from_secs(1));
    keep_going() && generate_tts_once(text, path, voice, rate, volume, timeout, keep_going)
}

fn generate_tts_once(
    text: &str, path: &str, voice: &str, rate: &str, volume: &str,
    timeout: std::time::Duration, keep_going: &dyn Fn() -> bool,
) -> bool {
    use std::io::Read;
    eprintln!("[TTS] generating for {} chars voice={} rate={} vol={}...", text.len(), voice, rate, volume);
    let rate_arg = format!("--rate={}", rate);
    let volume_arg = format!("--volume={}", volume);
    let spawned = crate::platform::no_window(&mut Command::new(edge_tts_bin()))
        .arg("--voice").arg(voice)
        .arg("--text").arg(text)
        .arg(&rate_arg)
        .arg(&volume_arg)
        .arg("--write-media").arg(path)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(e) => {
            let _ = std::fs::remove_file(path);
            eprintln!("[TTS] error: {}", e);
            return false;
        }
    };
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if start.elapsed() >= timeout => {
                eprintln!("[TTS] timed out after {:?}, killing edge-tts", timeout);
                break None;
            }
            Ok(None) if !keep_going() => {
                eprintln!("[TTS] interrupted, killing edge-tts");
                break None;
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(e) => {
                eprintln!("[TTS] wait error: {}", e);
                break None;
            }
        }
    };
    let Some(status) = status else {
        crate::platform::kill_tree(&mut child);
        let _ = child.wait();
        let _ = std::fs::remove_file(path);
        return false;
    };
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if status.success() && bytes > 0 {
        eprintln!("[TTS] OK, {} bytes", bytes);
        true
    } else {
        // edge-tts creates the --write-media file before it can fail; remove the
        // empty leftover so the player's exists() check doesn't try to decode it.
        let _ = std::fs::remove_file(path);
        let mut stderr = String::new();
        if let Some(mut pipe) = child.stderr.take() {
            let _ = pipe.read_to_string(&mut stderr);
        }
        eprintln!("[TTS] failed: {}", stderr);
        false
    }
}


/// Split text into sentences for streaming TTS.
/// Returns complete sentences + remaining buffer.
/// Sentences end at: 。！？!? and also \n
/// The ASCII period '.' is only a sentence boundary when NOT part of a number (e.g. "2.54").
fn split_sentences(buffer: &str) -> (Vec<String>, String) {
    let mut sentences = Vec::new();
    let chars: Vec<char> = buffer.chars().collect();
    let mut last_split = 0;

    // Track whether we are inside a [CMD:...] tag so we don't split mid-tag.
    // URL periods inside CMD tags would otherwise be treated as sentence ends.
    let mut in_cmd_tag = false;

    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];

        // Detect [CMD: tag start and ] tag end
        if !in_cmd_tag {
            // Check for "[CMD:" prefix
            let remaining_str: String = chars[i..].iter().collect();
            if remaining_str.starts_with("[CMD:") {
                in_cmd_tag = true;
                // Skip past "[CMD:"
                i += 5;
                continue;
            }
        } else {
            if ch == ']' {
                in_cmd_tag = false;
            }
            i += 1;
            continue;
        }

        // Check if this is a sentence-ending char
        let is_end = matches!(ch, '。' | '！' | '？' | '!' | '?' | '\n');

        // Special handling for ASCII period: skip if it's a decimal point (digit.digit)
        let is_period = ch == '.';
        let is_decimal = if is_period {
            let prev_digit = i > 0 && chars[i - 1].is_ascii_digit();
            let next_digit = i + 1 < chars.len() && chars[i + 1].is_ascii_digit();
            prev_digit && next_digit
        } else {
            false
        };

        if (is_end || (is_period && !is_decimal)) && (i - last_split + 1) >= 2 {
            let end = i + 1;
            let sentence: String = chars[last_split..end].iter().collect();
            let trimmed = sentence.trim();
            if !trimmed.is_empty() {
                sentences.push(trimmed.to_string());
            }
            last_split = end;
        }

        i += 1;
    }

    let remaining: String = chars[last_split..].iter().collect();
    (sentences, remaining)
}

fn detect_emotion(text: &str) -> String {
    let t = text.to_lowercase();
    let t_chars: Vec<char> = t.chars().collect();
    let has_exclamation = t_chars.iter().any(|&c| c == '!' || c == '！');
    let has_question = t_chars.iter().any(|&c| c == '?' || c == '？');

    let excited_count = t_chars.iter().filter(|&&c| c == '!' || c == '！').count();
    if excited_count >= 2 || t.contains("太棒") || t.contains("搞定") || t.contains("厉害") {
        return "excited".to_string();
    }
    if t.contains("⚠") || t.contains("警告") || t.contains("危险") || t.contains("注意") {
        return "serious".to_string();
    }
    if t.contains("吗") && has_question && !has_exclamation {
        return "calm".to_string();
    }
    if t.contains("难过") || t.contains("遗憾") || t.contains("抱歉") {
        return "sad".to_string();
    }
    if has_exclamation {
        return "cheerful".to_string();
    }
    if t.len() < 20 {
        return "friendly".to_string();
    }
    "friendly".to_string()
}

/// Shared entry point: reserve queue slot + send to pipeline.
/// The speak-pipeline thread handles TTS generation, events, and playback in order.
fn speak_internal(
    app: &AppHandle,
    text: &str,
    emotion: &str,
    voice: &str,
    format: &str,
    generation: u64,
    show_text: bool,
) -> bool {
    // Wait for a queue slot (blocking) instead of dropping sentences
    let max_wait = std::time::Duration::from_secs(30);
    let start = std::time::Instant::now();
    while !audio_queue_reserve() {
        if start.elapsed() > max_wait {
            eprintln!("[SPEAK] queue wait timeout, dropping {} chars", text.chars().count());
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let _ = audio_sender().lock().unwrap().send(AudioCmd::Speak {
        text: text.to_string(),
        emotion: emotion.to_string(),
        voice: voice.to_string(),
        format: format.to_string(),
        app: app.clone(),
        generation,
        show_text,
        silent: false,
    });
    if generation == AUDIO_GENERATION.load(Ordering::SeqCst) {
        PENDING_NON_SILENT.fetch_add(1, Ordering::SeqCst);
    }
    true
}

/// POST to internal /push API so voice chat goes through the same pipeline.
fn push_to_self(text: &str, emotion: &str, voice: &str) {
    let api_key = std::env::var("API_SERVER_KEY").unwrap_or_default();
    let port = std::env::var("PA_PORT").unwrap_or_else(|_| "8650".to_string());
    let url = format!("http://127.0.0.1:{}/push", port);
    let body = format!(r#"{{"text":{},"emotion":{},"voice":{}}}"#,
        serde_json::to_string(text).unwrap_or_default(),
        serde_json::to_string(emotion).unwrap_or_default(),
        serde_json::to_string(voice).unwrap_or_default(),
    );
    std::thread::spawn(move || {
        let client = reqwest::blocking::Client::new();
        let resp = client.post(&url)
            .header("Authorization", format!("Bearer {}", api_key))
            .header("Content-Type", "application/json")
            .body(body)
            .send();
        match resp {
            Ok(r) => eprintln!("[SSE] push_to_self: {}", r.status()),
            Err(e) => eprintln!("[SSE] push_to_self failed: {}", e),
        }
    });
}

fn emit_text_without_tts(app: &AppHandle, full_response: &str, emotion: &str) {
    let cleaned = strip_all_cmd_tags(full_response);
    if cleaned.is_empty() { return; }

    // Text-only fallback: no audio plays, but UI still wants the "speaking" animation
    // while text streams. speaking-start must come first — it carries has_audio,
    // which the frontend reads when chat-audio-playing arrives to decide whether
    // to arm barge-in. Reversed, this turn would inherit the previous turn's flag.
    let _ = app.emit("chat-speaking-start", TypewriterStartPayload {
        emotion: emotion.to_string(),
        total_chars: cleaned.chars().count(),
        has_audio: false,
    });
    // Payload false = text-only fallback: keep the speaking expression and typewriter,
    // but the frontend will not animate the mouth (nothing is audible).
    let _ = app.emit("chat-audio-playing", false);
    for ch in cleaned.chars() {
        let _ = app.emit("chat-stream", ChatStreamPayload { delta: ch.to_string() });
    }
    let _ = app.emit("chat-stream-end", ());
}

async fn run_hermes_turn(
    app: &AppHandle,
    client: &HermesClient,
    request: &HermesTurnRequest,
) -> Result<String, String> {
    let mut full_response = String::new();
    let mut sentence_buffer = String::new();
    // A disconnected request may already have changed the desktop. Never replay
    // a local Hermes UI turn automatically, even before its first SSE event.
    let desktop_tools = request.mode == HermesTurnMode::Ui
        && get_api_agent().is_none()
        && super::computer::is_local_gateway(&get_api_url());
    let max_retries = if desktop_tools { 0 } else { 2 };
    let mut effective_hint = request.voice_hint.clone().unwrap_or_default();
    let use_runs = if desktop_tools {
        match super::computer::get_computer_status(Some(false)).await {
            Ok(status) if status.available => true,
            status => {
                let reason = match status { Ok(status) => status.message, Err(error) => error };
                effective_hint.push_str(&format!("\nDesktop integration is unavailable: {}. Do not use computer_use this turn. If the user requests desktop work, explain this setup issue. Ordinary conversation can continue.", reason));
                false
            }
        }
    } else { false };
    effective_hint.push_str(mode_hint(request.mode));
    if request.mode == HermesTurnMode::Ui {
        if let Some(reminder) = crate::api::subagents::before_turn(app).await {
            effective_hint.push_str(&reminder);
        }
    }
    // Registers background delegations at turn end, including superseded/early-return exits.
    let mut delegate_watch = DelegateWatch { app: app.clone(), session: request.session_id.clone(), armed: false };
    if request.turn_gen != TURN_GENERATION.load(Ordering::SeqCst) { return Ok(full_response); }
    // Event name prefix: bridge mode uses "bridge-" prefix, UI mode uses "chat-"
    let evp = |suffix: &str| -> String {
        match request.mode {
            HermesTurnMode::Bridge => format!("bridge-{}", suffix),
            HermesTurnMode::Ui => format!("chat-{}", suffix),
        }
    };

    for attempt in 0..=max_retries {
        if request.turn_gen != TURN_GENERATION.load(Ordering::SeqCst) { return Ok(full_response); }
        if attempt > 0 {
            eprintln!("[SSE] retry {}/{}", attempt, max_retries);
            std::thread::sleep(std::time::Duration::from_secs(2));
        }

        eprintln!(
            "[SSE] >>> sending to LLM [{}] (mode: {:?}, session: {})",
            chrono::Local::now().format("%H:%M:%S%.3f"),
            request.mode,
            request.session_id,
        );
        let stream_result = if use_runs {
            crate::api::runs::chat_stream(app, &request.text, Some(&effective_hint),
                request.context.as_deref(), &request.session_id).await
        } else { client
            .chat_stream(
                &request.text,
                Some(&effective_hint),
                request.context.as_deref(),
                Some(&request.session_id),
            )
            .await };
        let mut stream = match stream_result {
            Ok(s) => s,
            Err(e) => {
                if attempt < max_retries {
                    continue;
                }
                return Err(e);
            }
        };
        let mut received_data = false;
        let mut reasoning_buffer = String::new();

        if request.turn_gen != TURN_GENERATION.load(Ordering::SeqCst) {
            return Ok(full_response); // dropping the run stream requests backend stop
        }

        loop {
            let chunk = tokio::select! {
                chunk = stream.next() => match chunk { Some(chunk) => chunk, None => break },
                _ = tokio::time::sleep(std::time::Duration::from_millis(200)) => {
                    if request.turn_gen != TURN_GENERATION.load(Ordering::SeqCst) { return Ok(full_response); }
                    continue;
                }
            };
            if request.turn_gen != TURN_GENERATION.load(Ordering::SeqCst) {
                eprintln!("[SSE] turn superseded (gen={}, current={}) — exiting loop",
                    request.turn_gen, TURN_GENERATION.load(Ordering::SeqCst));
                return Ok(full_response);
            }
            match chunk {
                Ok(StreamEvent::Content(delta)) => {
                    if !reasoning_buffer.is_empty() {
                        let _ = app.emit(&evp("thinking"), reasoning_buffer.clone());
                        reasoning_buffer.clear();
                    }
                    if !received_data {
                        eprintln!("[SSE] <<< first token from LLM [{}]", chrono::Local::now().format("%H:%M:%S%.3f"));
                    }
                    received_data = true;
                    full_response.push_str(&delta);

                    // UI mode: emit chat-stream delta so frontend can display text
                    // in real-time while TTS plays in parallel via on_sentence.
                    // Bridge mode skips this — it uses bridge-* events and push_to_self.
                    if request.mode == HermesTurnMode::Ui {
                        let _ = app.emit("chat-stream", ChatStreamPayload { delta: delta.clone() });
                    }

                    // Stream TTS: split into sentences as they arrive
                    if let Some(ref cb) = request.on_sentence {
                        sentence_buffer.push_str(&delta);
                        let (sentences, leftover) = split_sentences(&sentence_buffer);
                        for s in &sentences {
                            cb(s);
                        }
                        sentence_buffer = leftover;
                    }
                }
                Ok(StreamEvent::Reasoning(text)) => {
                    if !received_data {
                        eprintln!("[SSE] <<< first reasoning from LLM [{}]: {}...", chrono::Local::now().format("%H:%M:%S%.3f"), &text[..text.len().min(60)]);
                    }
                    received_data = true;
                    reasoning_buffer.push_str(&text);
                    if reasoning_buffer.contains('\n') || reasoning_buffer.len() >= 60 {
                        let _ = app.emit(&evp("thinking"), reasoning_buffer.clone());
                        reasoning_buffer.clear();
                    }
                }
                Ok(StreamEvent::ToolCallStart { id, name, preview }) => {
                    if !reasoning_buffer.is_empty() {
                        let _ = app.emit(&evp("thinking"), reasoning_buffer.clone());
                        reasoning_buffer.clear();
                    }
                    if !received_data {
                        eprintln!("[SSE] <<< first tool call from LLM [{}]: {}", chrono::Local::now().format("%H:%M:%S%.3f"), name);
                    }
                    received_data = true;
                    // Text before a tool call is a whole utterance even without end punctuation;
                    // speak it now instead of after the tools finish.
                    if let Some(ref cb) = request.on_sentence {
                        let trimmed = sentence_buffer.trim();
                        if !trimmed.is_empty() {
                            eprintln!("[SSE] flushing sentence before tool call ({} chars)", trimmed.len());
                            cb(trimmed);
                        }
                        sentence_buffer.clear();
                    }
                    if name == "delegate_task" && request.mode == HermesTurnMode::Ui {
                        delegate_watch.armed = true;
                    }
                    let _ = app.emit(&evp("tool-call"), serde_json::json!({
                        "id": id,
                        "name": name,
                        "preview": preview
                    }).to_string());
                }
                // Not model output: leaves received_data alone so the retry rule is unchanged.
                Ok(StreamEvent::Compaction(active)) => {
                    eprintln!("[SSE] hermes compaction {}", if active { "running" } else { "done" });
                    let _ = app.emit(&evp("compacting"), active);
                }
                Err(e) => {
                    if !received_data && attempt < max_retries {
                        eprintln!("[SSE] no data received, will retry");
                        break;
                    }
                    return Err(e);
                }
            }
        }

        // Flush remaining sentence_buffer
        if let Some(ref cb) = request.on_sentence {
            let trimmed = sentence_buffer.trim();
            if !trimmed.is_empty() {
                eprintln!("[SSE] flushing last sentence ({} chars)", trimmed.len());
                cb(trimmed);
            }
            // No more sentences will be submitted for this generation — chat-audio-done
            // can now fire once the already-submitted sentences finish playing (or
            // immediately below, if they already have).
            if let Some(audio_gen) = request.audio_gen {
                SUBMISSION_DONE.store(true, Ordering::SeqCst);
                maybe_emit_audio_done(app, audio_gen);
            }
        }

        eprintln!("[SSE] <<< stream complete [{}] ({} chars)", chrono::Local::now().format("%H:%M:%S%.3f"), full_response.len());
        break;
    }

    if request.mode == HermesTurnMode::Ui {
        crate::api::subagents::dismiss(&crate::api::subagents::dismiss_ids(&full_response));
    }
    let full_response = strip_cmd_tags(&full_response);

    Ok(full_response)
}

struct DelegateWatch {
    app: AppHandle,
    session: String,
    armed: bool,
}

impl Drop for DelegateWatch {
    fn drop(&mut self) {
        if self.armed {
            let (app, session) = (self.app.clone(), std::mem::take(&mut self.session));
            tauri::async_runtime::spawn(async move {
                crate::api::subagents::after_delegate(&app, &session).await;
            });
        }
    }
}

pub async fn dispatch_bridge_message(
    app: AppHandle,
    source: String,
    session_id: String,
    text: String,
    context: Option<String>,
    show_thinking: bool,
) -> Result<(), String> {
    let api_key = get_api_key();
    let api_agent = get_api_agent();
    let client = HermesClient::new(&get_api_url(), api_key, api_agent);
    let bridge_session = build_bridge_session_key(&source, &session_id);

    if show_thinking {
        app.emit("bridge-thinking-start", ()).map_err(|e| e.to_string())?;
    }

    let _in_flight = TurnInFlight::start();
    let my_turn_gen = TURN_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;

    let request = HermesTurnRequest {
        text,
        session_id: bridge_session,
        voice_hint: None,
        context,
        mode: HermesTurnMode::Bridge,
        on_sentence: None,
        turn_gen: my_turn_gen,
        audio_gen: None,
    };

    match run_hermes_turn(&app, &client, &request).await {
        Ok(full_response) => {
            let superseded = my_turn_gen != TURN_GENERATION.load(Ordering::SeqCst);
            if superseded {
                // A newer turn (or discard_pending_turn) has bumped past us.
                // The new turn will emit its own terminal events — stay silent.
                return Ok(());
            }
            if full_response.trim().is_empty() {
                let _ = app.emit("bridge-turn-finished", ());
                return Ok(());
            }
            // Push response to internal /push endpoint to trigger TTS + display
            let cleaned = strip_all_cmd_tags(&full_response);
            if cleaned.is_empty() {
                let _ = app.emit("bridge-turn-finished", ());
                return Ok(());
            }
            let emotion = detect_emotion(&cleaned);
            push_to_self(&cleaned, &emotion, "zh-CN-XiaoxiaoNeural");
            Ok(())
        }
        Err(e) => {
            if my_turn_gen != TURN_GENERATION.load(Ordering::SeqCst) {
                return Ok(());
            }
            eprintln!("[SSE] turn failed: {}", e);
            let _ = app.emit("bridge-turn-error", e.clone());
            Err(e)
        }
    }
}

#[tauri::command]
pub async fn send_message(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    _tts_format: Option<String>,
    tts_primary_voice: Option<String>,
    tts_aux1_voice: Option<String>,
    tts_aux2_voice: Option<String>,
    user_language: Option<String>,
    fixed_lang: Option<String>,
    tts_enabled: Option<bool>,
) -> Result<(), String> {
    let primary = tts_primary_voice.unwrap_or_else(|| "zh-CN-XiaoxiaoNeural".to_string());
    let aux1 = tts_aux1_voice.unwrap_or_default();
    let aux2 = tts_aux2_voice.unwrap_or_default();
    let api_key = get_api_key();
    let api_agent = get_api_agent();
    let client = HermesClient::new(&get_api_url(), api_key, api_agent);

    let user_lang = user_language.unwrap_or_else(|| "zh".to_string());
    let fixed = fixed_lang.unwrap_or_default();
    let mut hint = build_voice_hint(&primary, &aux1, &aux2, &user_lang, &fixed);
    if get_api_agent().is_none() && super::computer::is_local_gateway(&get_api_url()) {
        hint.push_str(super::computer::COMPUTER_HINT);
    } else {
        hint.push_str(&format!(
            "\nPocket Agent has no local desktop integration with this gateway. Gateway computer tools operate on the gateway/driver host, not automatically on this {m}. Do not claim to see or control this {m}.",
            m = crate::platform::MACHINE
        ));
    }
    hint.push_str(phone_camera_hint(crate::voice::remote::is_camera_on()));
    hint.push_str(&phone_device_hint(
        crate::api::remote::ui_attached(),
        crate::voice::remote::is_parked(),
        crate::api::remote::phone_seen(),
        crate::api::mcp_status::mcp_usable(),
    ));
    if fixed.is_empty() {
        hint.push_str("

IMPORTANT: You MUST respond in the SAME language the user writes in. If the user writes in Chinese, respond in Chinese. If the user writes in English, respond in English. Never switch languages based on previous conversation context.");
    }

    let text = build_ui_turn_text(&text, &primary, &aux1, &aux2, &fixed);

    let _in_flight = TurnInFlight::start();
    let my_turn_gen = TURN_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;

    app.emit("chat-thinking-start", ()).map_err(|e| e.to_string())?;

    let base_id = state.session_id.lock().unwrap().clone();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let session_id = format!("{}-{}", base_id, today);

    let yesterday = (chrono::Local::now() - chrono::TimeDelta::days(1)).format("%Y-%m-%d").to_string();
    let summary_path = crate::platform::hermes_home().join("pa-summaries").join(format!("{}.md", yesterday));
    let daily_summary = std::fs::read_to_string(&summary_path).ok();
    if daily_summary.is_some() {
        eprintln!("[SSE] loaded daily summary from {}", summary_path.display());
    }

    // Streaming TTS: sentence-level callback
    let tts_on = tts_enabled.unwrap_or(true);

    // When TTS is on, emit speaking-start early so frontend initializes typewriter
    // and stream state BEFORE chat-stream deltas arrive from run_hermes_turn.
    // When TTS is off, emit_text_without_tts handles the full lifecycle below.
    if tts_on {
        let _ = app.emit("chat-speaking-start", TypewriterStartPayload {
            emotion: "friendly".to_string(),
            total_chars: 0,
            has_audio: true,
        });
    }

    let speak_generation = AUDIO_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    // Slots reserved by the superseded generation are never released (their
    // release is generation-gated), so without this reset they leak. Ten leaked
    // slots fill the queue and every later sentence blocks 30s then drops —
    // the assistant "goes quiet mid-reply".
    audio_queue_reset();
    begin_audio_submission();
    let speak_app = app.clone();
    let speak_format = "wav".to_string();

    // Track the first sentence's voice so subsequent sentences use the same voice.
    // This ensures consistency: if sentence 1 is Chinese, sentence 2 (even if English URL)
    // will still be read with the Chinese voice.
    let sentence_voice: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

    let on_sentence: Option<std::sync::Arc<dyn Fn(&str) + Send + Sync>> = if tts_on {
        Some(std::sync::Arc::new(move |sentence: &str| {
            // Strip [CMD:...] tags — they won't appear in chat box, so don't read them.
            // Then drop Markdown symbols so TTS doesn't read them aloud.
            let clean_sentence = speakable(&strip_all_cmd_tags(sentence));
            if clean_sentence.is_empty() { return; }

            // Use first sentence's voice for all subsequent sentences.
            // Only detect voice on the first non-empty sentence.
            let voice = {
                let mut guard = sentence_voice.lock().unwrap();
                if guard.is_none() {
                    *guard = Some(select_voice(&clean_sentence, &primary, &aux1, &aux2, &fixed, &user_lang));
                }
                guard.clone().unwrap()
            };

            let emotion = detect_emotion(&clean_sentence);
            speak_internal(&speak_app, &clean_sentence, &emotion, &voice, &speak_format, speak_generation, false);
        }))
    } else {
        None
    };

    let request = HermesTurnRequest {
        text,
        session_id,
        voice_hint: Some(hint),
        context: daily_summary,
        mode: HermesTurnMode::Ui,
        on_sentence,
        turn_gen: my_turn_gen,
        audio_gen: Some(speak_generation),
    };

    let full_response = match run_hermes_turn(&app, &client, &request).await {
        Ok(response) => response,
        Err(e) => {
            // If a newer turn superseded us, swallow the error — the new turn owns the UI.
            if my_turn_gen != TURN_GENERATION.load(Ordering::SeqCst) {
                return Ok(());
            }
            eprintln!("[SSE] turn failed: {}", e);
            app.emit("chat-stream-error", e.clone()).map_err(|emit_err| emit_err.to_string())?;
            if tts_on {
                SUBMISSION_DONE.store(true, Ordering::SeqCst);
                maybe_emit_audio_done(&app, speak_generation);
            } else {
                let _ = app.emit("chat-audio-done", speak_generation);
            }
            return Err(e);
        }
    };

    let was_interrupted = my_turn_gen != TURN_GENERATION.load(Ordering::SeqCst);

    if was_interrupted {
        // The new turn will emit its own chat-stream-end / chat-stream-error.
        // Save the partial response (if any) with the interrupted marker so history stays coherent.
        let trimmed = full_response.trim();
        let content = if trimmed.is_empty() {
            "[已被用户打断，无回复]".to_string()
        } else {
            format!("{} [已被用户打断]", trimmed)
        };
        if let Err(e) = super::history::save_message("assistant", &content) {
            eprintln!("[history] failed to save interrupted message: {}", e);
        }
        return Ok(());
    }

    if full_response.trim().is_empty() {
        let _ = app.emit("chat-stream-end", ());
        if !tts_on { let _ = app.emit("chat-audio-done", speak_generation); }
        return Ok(());
    }

    if let Err(e) = super::history::save_message("assistant", &full_response) {
        eprintln!("[history] failed to save assistant message: {}", e);
    }

    // TTS on: chat-stream deltas were emitted during run_hermes_turn, now signal end.
    // TTS off: emit_text_without_tts handles speaking-start + chat-stream + chat-stream-end.
    if tts_on {
        let _ = app.emit("chat-stream-end", ());
    } else {
        let emotion = detect_emotion(&full_response);
        emit_text_without_tts(&app, &full_response, &emotion);
        // No audio will ever play for this turn, so nothing else would emit
        // chat-audio-done — the continuous-conversation worker would sit in
        // Speaking until its 30s safety timeout.
        let _ = app.emit("chat-audio-done", speak_generation);
    }

    Ok(())
}

#[tauri::command]
pub async fn discard_pending_turn(app: AppHandle) -> Result<(), String> {
    eprintln!("[AUDIO] discard pending turn (frontend, after barge-in / cancel)");
    TURN_GENERATION.fetch_add(1, Ordering::SeqCst);
    AUDIO_GENERATION.fetch_add(1, Ordering::SeqCst);
    let result = crate::api::runs::cancel_all().await;
    if let Err(error) = &result {
        let _ = app.emit("computer-control-error", format!("{} 后台任务可能仍在运行。", error));
    }
    result
}

/// Reset the hotkey state machine's press/release toggle. Called by the frontend
/// when the user cancels the break-confirmation popup, so the next hotkey press is
/// interpreted as "start" instead of "stop".
#[tauri::command]
pub fn reset_hotkey_active_state() {
    crate::voice::hotkey::reset_active_state();
}

#[tauri::command]
pub async fn speak(_text: String) -> Result<(), String> { Ok(()) }

/// Direct TTS: speak given text without calling LLM.
/// Used by the API push endpoint to play pushed messages.
#[tauri::command]
pub async fn speak_text(
    app: AppHandle,
    text: String,
    emotion: Option<String>,
    override_voice: Option<String>,
    tts_format: Option<String>,
    tts_primary_voice: Option<String>,
    tts_aux1_voice: Option<String>,
    tts_aux2_voice: Option<String>,
    tts_enabled: Option<bool>,
) -> Result<(), String> {
    if text.trim().is_empty() { return Ok(()); }

    let tts_enabled = tts_enabled.unwrap_or(true);
    if !tts_enabled {
        // TTS disabled: show typewriter effect and speaking animation, but don't generate audio
        let emotion_str = emotion.unwrap_or_else(|| detect_emotion(&text));
        let _ = app.emit("chat-speaking-start", TypewriterStartPayload {
            emotion: emotion_str,
            total_chars: text.chars().count(),
            has_audio: false,
        });
        let _ = app.emit("chat-stream", ChatStreamPayload { delta: text.clone() });
        let _ = app.emit("chat-stream-end", ());
        return Ok(());
    }

    let format = tts_format.unwrap_or_else(|| "wav".to_string());
    let primary = tts_primary_voice.unwrap_or_else(|| "zh-CN-XiaoxiaoNeural".to_string());
    let aux1 = tts_aux1_voice.unwrap_or_default();
    let aux2 = tts_aux2_voice.unwrap_or_default();
    let generation = AUDIO_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    begin_audio_submission();

    let voice = override_voice.unwrap_or_else(|| select_voice(&text, &primary, &aux1, &aux2, "", ""));
    let emotion_str = emotion.unwrap_or_else(|| detect_emotion(&text));

    speak_internal(&app, &text, &emotion_str, &voice, &format, generation, true);
    // Single-shot: the one (and only) sentence has already been submitted above.
    SUBMISSION_DONE.store(true, Ordering::SeqCst);
    maybe_emit_audio_done(&app, generation);

    Ok(())
}

/// Play a voice sample from the settings window without emitting chat events
/// or changing the saved configuration.
#[tauri::command]
pub async fn preview_voice(
    voice: String,
    tts_format: Option<String>,
    volume: Option<f32>,
) -> Result<(), String> {
    if voice.is_empty()
        || !voice.ends_with("Neural")
        || !voice.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err("invalid preview voice".to_string());
    }
    let format = tts_format.unwrap_or_else(|| "wav".to_string());
    if !matches!(format.as_str(), "wav" | "mp3") {
        return Err("invalid preview audio format".to_string());
    }
    let playback_volume = volume.unwrap_or(0.8).clamp(0.0, 1.0);

    tauri::async_runtime::spawn_blocking(move || {
        let text = if voice.starts_with("zh-HK-") {
            "你好，我係你嘅語音智能助手，好高興可以同你一齊交流。"
        } else if voice.starts_with("zh-TW-") {
            "你好，我是你的語音智慧助理，很高興能和你一起交流。"
        } else if voice.starts_with("zh-") {
            "你好，我是你的语音智能助手，很高兴能和你一起交流。"
        } else if voice.starts_with("ja-") {
            "こんにちは、私はあなたの音声AIアシスタントです。あなたとお話しできてうれしいです。"
        } else if voice.starts_with("ko-") {
            "안녕하세요. 저는 당신의 음성 인공지능 비서입니다. 함께 이야기하게 되어 기쁩니다."
        } else if voice.starts_with("fr-") {
            "Bonjour, je suis votre assistant vocal intelligent. Je suis ravi de pouvoir échanger avec vous."
        } else if voice.starts_with("de-") {
            "Hallo, ich bin Ihr intelligenter Sprachassistent. Ich freue mich, mit Ihnen zu sprechen."
        } else if voice.starts_with("es-") {
            "Hola, soy tu asistente de voz inteligente. Me alegra mucho poder hablar contigo."
        } else {
            "Hello, I'm your intelligent voice assistant. I'm very happy to talk with you."
        };
        let path = tts_path(&format);
        if !generate_tts_to(text, &path, &voice, "+0%", "+0%", &|| true) {
            return Err("voice preview generation failed".to_string());
        }

        let (stream, stream_handle) =
            rodio::OutputStream::try_default().map_err(|e| format!("audio output: {e}"))?;
        let sink = rodio::Sink::try_new(&stream_handle)
            .map_err(|e| format!("audio preview sink: {e}"))?;
        sink.set_volume(playback_volume);
        let file = std::fs::File::open(&path)
            .map_err(|e| format!("open voice preview: {e}"))?;
        let source = rodio::Decoder::new(std::io::BufReader::new(file))
            .map_err(|e| format!("decode voice preview: {e}"))?;
        sink.append(source);
        sink.sleep_until_end();
        drop(stream);
        let _ = std::fs::remove_file(path);
        Ok(())
    })
    .await
    .map_err(|e| format!("voice preview task failed: {e}"))?
}

/// Speak a short status announcement (e.g. "正在思考", "查询 weather").
/// Differs from `speak_text`:
///   - Does NOT emit chat-speaking-start/chat-stream/chat-stream-end, so the
///     text never appears in the chat box (status stays in the StatusPanel only).
///   - Does NOT bump AUDIO_GENERATION; uses the current one so the in-flight
///     response audio captured by `send_message` is not invalidated.
///   - Non-blocking: drops the announcement if the queue is full.
#[tauri::command]
pub async fn speak_status(
    app: AppHandle,
    text: String,
    override_voice: Option<String>,
    tts_format: Option<String>,
    tts_primary_voice: Option<String>,
    tts_aux1_voice: Option<String>,
    tts_aux2_voice: Option<String>,
    tts_enabled: Option<bool>,
) -> Result<(), String> {
    if text.trim().is_empty() { return Ok(()); }
    if !tts_enabled.unwrap_or(true) { return Ok(()); }

    let format = tts_format.unwrap_or_else(|| "wav".to_string());
    let primary = tts_primary_voice.unwrap_or_else(|| "zh-CN-XiaoxiaoNeural".to_string());
    let aux1 = tts_aux1_voice.unwrap_or_default();
    let aux2 = tts_aux2_voice.unwrap_or_default();

    let generation = AUDIO_GENERATION.load(Ordering::SeqCst);

    if !audio_queue_reserve() {
        eprintln!("[STATUS-TTS] queue full, skipping {} chars", text.chars().count());
        return Ok(());
    }

    let voice = override_voice
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| select_voice(&text, &primary, &aux1, &aux2, "", ""));
    let _ = audio_sender().lock().unwrap().send(AudioCmd::Speak {
        text: text.clone(),
        emotion: "neutral".to_string(),
        voice,
        format,
        app: app.clone(),
        generation,
        show_text: false,
        silent: true,
    });

    Ok(())
}

/// Strip [CMD:...] tags from text without executing them.
fn strip_cmd_tags(text: &str) -> String {
    let re = regex::Regex::new(r#"\[CMD:[^\]]+\]|\[SUBAGENT_DONE:[^\]]*\]"#).unwrap();
    let clean = re.replace_all(text, "").to_string();
    let space_re = regex::Regex::new(r"  +").unwrap();
    space_re.replace_all(&clean.trim(), " ").to_string()
}

/// Comprehensive CMD filter for streaming deltas and TTS input.
/// Covers: [LOCAL_CMD ...], [CMD:...], residual "CMD]...", and
/// orphaned lines starting with executing:/OK/ERROR/FAILED.
/// Returns cleaned text with multi-space collapsed.
fn strip_all_cmd_tags(text: &str) -> String {
    let full_re = regex::Regex::new(r#"\[LOCAL_CMD[\s\S]*?\]"#).unwrap();
    let cmd_re = regex::Regex::new(r#"\[CMD:[^\]]*\]|\[SUBAGENT_DONE:[^\]]*\]"#).unwrap();
    let resid_re = regex::Regex::new(r#"CMD\][^\n]*"#).unwrap();
    let kw_re = regex::Regex::new(r#"(?m)^(executing:|OK|ERROR|FAILED)\s[^\n]*\n?"#).unwrap();

    let s = full_re.replace_all(text, "").to_string();
    let s = cmd_re.replace_all(&s, "").to_string();
    let s = resid_re.replace_all(&s, "").to_string();
    let s = kw_re.replace_all(&s, "").to_string();

    let space_re = regex::Regex::new(r"  +").unwrap();
    let blank_re = regex::Regex::new(r"\n{3,}").unwrap();
    let s = space_re.replace_all(&s, " ").to_string();
    let s = blank_re.replace_all(&s, "\n\n").to_string();
    s.trim().to_string()
}

/// Turn Markdown-ish text into plain speech for TTS so edge-tts doesn't read
/// `*`, `_`, `#`, list markers, backticks, table pipes or emoji aloud.
/// Only affects what is spoken; the chat box still renders the original.
/// Bare URLs are left untouched.
fn speakable(text: &str) -> String {
    let link_re = regex::Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").unwrap();
    let fence_re = regex::Regex::new(r"```[A-Za-z0-9_+-]*").unwrap();
    let table_sep_re = regex::Regex::new(r"(?m)^\s*\|?\s*:?-{3,}:?\s*(?:\|\s*:?-{3,}:?\s*)*\|?\s*$").unwrap();
    let marker_re = regex::Regex::new(r"(?m)^\s*(?:(?:#{1,6}|>|[-*+•]|\d+[.)])(?:\s+|$))+").unwrap();
    let url_re = regex::Regex::new(r"https?://\S+").unwrap();

    let s = link_re.replace_all(text, "$1").to_string();
    let s = fence_re.replace_all(&s, "").replace('`', "");
    let s = table_sep_re.replace_all(&s, "").to_string();
    let s = marker_re.replace_all(&s, "").to_string();

    // Inline symbols are cleaned only outside bare URLs.
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for m in url_re.find_iter(&s) {
        out.push_str(&speakable_inline(&s[last..m.start()]));
        out.push_str(m.as_str());
        last = m.end();
    }
    out.push_str(&speakable_inline(&s[last..]));

    let space_re = regex::Regex::new(r"[ \t]+").unwrap();
    let punct_re = regex::Regex::new(r"[ \t]+([，。！？、；：）])").unwrap();
    let s = space_re.replace_all(&out, " ").to_string();
    let s = punct_re.replace_all(&s, "$1").to_string();
    s.trim().to_string()
}

fn speakable_inline(text: &str) -> String {
    let pipe_edge_re = regex::Regex::new(r"(?m)^[ \t]*\||\|[ \t]*$").unwrap();
    let pipe_re = regex::Regex::new(r"[ \t]*\|[ \t]*").unwrap();
    let times_re = regex::Regex::new(r"(\d)[ \t]*\*[ \t]*(\d)").unwrap();
    let emoji_re = regex::Regex::new(r"[\p{Extended_Pictographic}\u{FE0F}\u{200D}\u{20E3}\u{1F3FB}-\u{1F3FF}]").unwrap();

    let s = pipe_edge_re.replace_all(text, "").to_string();
    let s = pipe_re.replace_all(&s, "，").to_string();
    let s = times_re.replace_all(&s, "${1}×${2}").to_string();
    let s = s.replace('*', "").replace("~~", "").replace('_', " ");
    emoji_re.replace_all(&s, "").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_tts_prefers_override_then_venv_then_path() {
        let dir = tempfile::tempdir().unwrap();
        let venv_bin = dir.path().join("edge-tts");
        assert_eq!(pick_edge_tts_bin(None, &venv_bin), "edge-tts");
        std::fs::write(&venv_bin, "").unwrap();
        assert_eq!(pick_edge_tts_bin(None, &venv_bin), venv_bin.to_string_lossy());
        assert_eq!(pick_edge_tts_bin(Some(" ".into()), &venv_bin), venv_bin.to_string_lossy());
        assert_eq!(pick_edge_tts_bin(Some("/opt/edge-tts".into()), &venv_bin), "/opt/edge-tts");
    }

    #[test]
    fn subagent_done_marker_is_never_shown_or_spoken() {
        let reply = "子代理已经结束了。[SUBAGENT_DONE:deleg_ab12]";
        assert_eq!(strip_cmd_tags(reply), "子代理已经结束了。");
        assert_eq!(strip_all_cmd_tags(reply), "子代理已经结束了。");
        let (sentences, rest) = split_sentences("好的。[SUBAGENT_DONE:deleg_ab12] 还有呢？");
        assert!(rest.is_empty());
        assert_eq!(speakable(&strip_all_cmd_tags(&sentences[1])), "还有呢？");
    }

    #[test]
    fn delegate_hint_is_for_ui_turns_only() {
        assert!(mode_hint(HermesTurnMode::Bridge).is_empty());
        let hint = mode_hint(HermesTurnMode::Ui);
        assert!(hint.contains("delegate_task") && hint.contains("computer_use") && hint.contains("pocket-agent skill"));
    }

    #[test]
    fn phone_device_hint_states_where_pa_is_now_once_a_phone_connected() {
        for mcp in [true, false] {
            assert!(phone_device_hint(false, false, false, mcp).is_empty(), "desktop alone: unchanged");
            for (ui, parked, seen) in [(true, false, true), (true, true, true), (false, false, true), (false, true, true)] {
                let hint = phone_device_hint(ui, parked, seen, mcp);
                assert!(hint.contains("Right now (as of this message)") && hint.contains("live state"));
                assert!(hint.contains("authoritative"));
                let lower = hint.to_lowercase();
                assert!(!lower.contains("should") && !lower.contains("must"), "states a fact, gives no advice");
            }
            assert!(phone_device_hint(true, false, true, mcp).contains("on the user's phone"));
            assert!(phone_device_hint(true, true, true, mcp).contains("on this computer; its phone app is connected and on standby"));
            assert!(phone_device_hint(false, false, true, mcp).contains("on this computer; its phone app is not connected"));
            assert!(phone_device_hint(false, true, true, mcp).contains("not connected"), "parked page gone");
        }
    }

    #[test]
    fn phone_device_hint_offers_switch_device_unless_hermes_cannot_have_it() {
        for (ui, parked, seen) in [(true, false, true), (true, true, true), (false, false, true)] {
            let with = phone_device_hint(ui, parked, seen, true);
            let without = phone_device_hint(ui, parked, seen, false);
            assert!(with.contains("switch_device") && !with.contains("Move to computer"));
            assert!(!without.contains("switch_device") && !without.contains("MCP"));
            assert!(!without.to_lowercase().contains("no tool"), "PA may just not know: no claim either way");
            assert!(without.contains("Connect") && without.contains("Move to computer"));
            // The device fact itself is the same either way.
            assert_eq!(with.strip_suffix(PHONE_SWITCH_TOOL), without.strip_suffix(PHONE_SWITCH_BY_HAND));
        }
    }

    #[test]
    fn phone_camera_hint_is_a_fact_only_while_the_camera_is_open() {
        assert!(phone_camera_hint(false).is_empty());
        let hint = phone_camera_hint(true);
        assert!(hint.contains("phone_camera_snapshot"));
        assert!(!hint.to_lowercase().contains("should"), "states a fact, gives no advice");
    }

    #[test]
    fn bridge_session_keys_are_namespaced() {
        assert_eq!(build_bridge_session_key("chess-app", "game-001"), "bridge:chess-app:game-001");
    }

    #[test]
    fn ui_turn_text_appends_detected_language_instruction() {
        let text = build_ui_turn_text(
            "hello world",
            "zh-CN-XiaoxiaoNeural",
            "",
            "",
            "",
        );
        assert_eq!(text, "hello world Please reply in English.");
    }

    #[test]
    fn speakable_drops_markdown_symbols() {
        assert_eq!(speakable("**好的**，已打开 `foo_bar`"), "好的，已打开 foo bar");
        assert_eq!(speakable("- 买菜"), "买菜");
        assert_eq!(speakable("2. 写周报"), "写周报");
        assert_eq!(speakable("## 今天的安排"), "今天的安排");
        assert_eq!(speakable("> 引用一句话"), "引用一句话");
        assert_eq!(speakable("详见[官方文档](https://example.com/a_b)。"), "详见官方文档。");
        assert_eq!(speakable("| 项目 | 状态 |"), "项目，状态");
        assert_eq!(speakable("|---|:---:|"), "");
        assert_eq!(speakable("搞定了🎉👍🏻"), "搞定了");
        assert_eq!(speakable("```rust"), "");
        assert_eq!(speakable("~~旧方案~~ 不用了"), "旧方案 不用了");
    }

    #[test]
    fn speakable_keeps_plain_text_and_urls() {
        let zh = "今天天气不错，我们出去走走吧。";
        assert_eq!(speakable(zh), zh);
        let url = "地址是 https://example.com/foo_bar?a=1*2";
        assert_eq!(speakable(url), url);
        assert_eq!(speakable("3*4 等于 12"), "3×4 等于 12");
        assert_eq!(speakable("C++ 和 Rust"), "C++ 和 Rust");
    }

    #[cfg(unix)]
    #[test]
    fn failed_or_empty_tts_leaves_no_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("pa-tts-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Fake edge-tts: touch the --write-media path (like the real client does
        // before its handshake), then write `body` into it and exit with `code`.
        let fake = |name: &str, body: &str, code: i32| {
            let bin = dir.join(name);
            std::fs::write(&bin, format!(
                "#!/bin/sh\nwhile [ \"$1\" != \"--write-media\" ]; do shift; done\n: > \"$2\"\nprintf '{}' > \"$2\"\nexit {}\n",
                body, code
            )).unwrap();
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
            bin
        };
        let out = dir.join("out.mp3");
        let out = out.to_str().unwrap();

        for (bin, expect) in [
            (fake("fail.sh", "", 1), false),
            (fake("empty.sh", "", 0), false),
            (fake("ok.sh", "ID3", 0), true),
        ] {
            std::env::set_var("EDGE_TTS_BIN", &bin);
            assert_eq!(generate_tts_to("hi", out, "en-US-AriaNeural", "+0%", "+0%", &|| true), expect, "{:?}", bin);
            assert_eq!(Path::new(out).exists(), expect, "{:?}", bin);
            let _ = std::fs::remove_file(out);
        }

        // Flaky edge-tts: first run fails (like a socket timeout), second succeeds.
        let runs = dir.join("runs");
        let flaky = dir.join("flaky.sh");
        std::fs::write(&flaky, format!(
            "#!/bin/sh\necho x >> \"{}\"\nwhile [ \"$1\" != \"--write-media\" ]; do shift; done\n: > \"$2\"\n[ $(wc -l < \"{}\") -ge 2 ] || exit 1\nprintf 'ID3' > \"$2\"\n",
            runs.display(), runs.display()
        )).unwrap();
        std::fs::set_permissions(&flaky, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("EDGE_TTS_BIN", &flaky);
        assert!(generate_tts_to("hi", out, "en-US-AriaNeural", "+0%", "+0%", &|| true));
        assert!(Path::new(out).exists());
        assert_eq!(std::fs::read_to_string(&runs).unwrap().lines().count(), 2);
        let _ = std::fs::remove_file(out);

        // Interrupted during the first (failing) run: no retry.
        let _ = std::fs::remove_file(&runs);
        std::fs::write(&flaky, format!(
            "#!/bin/sh\necho x >> \"{}\"\nexit 1\n", runs.display()
        )).unwrap();
        assert!(!generate_tts_to("hi", out, "en-US-AriaNeural", "+0%", "+0%", &|| !runs.exists()));
        assert_eq!(std::fs::read_to_string(&runs).unwrap().lines().count(), 1);

        // Hung edge-tts (stuck handshake): each run is killed at the timeout,
        // the retry hangs too, the half-written file is removed.
        let hang = dir.join("hang.sh");
        std::fs::write(&hang,
            "#!/bin/sh\nwhile [ \"$1\" != \"--write-media\" ]; do shift; done\nprintf 'ID3' > \"$2\"\nexec sleep 30\n"
        ).unwrap();
        std::fs::set_permissions(&hang, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("EDGE_TTS_BIN", &hang);
        let start = std::time::Instant::now();
        let timeout = std::time::Duration::from_millis(500);
        assert!(!generate_tts_with_timeout("hi", out, "en-US-AriaNeural", "+0%", "+0%", timeout, &|| true));
        assert!(start.elapsed() < std::time::Duration::from_secs(5), "{:?}", start.elapsed());
        assert!(!Path::new(out).exists());

        // Barge-in while hung: killed right away, not after the timeout.
        let start = std::time::Instant::now();
        assert!(!generate_tts_with_timeout("hi", out, "en-US-AriaNeural", "+0%", "+0%", TTS_TIMEOUT, &|| false));
        assert!(start.elapsed() < std::time::Duration::from_secs(2), "{:?}", start.elapsed());
        assert!(!Path::new(out).exists());
        std::env::remove_var("EDGE_TTS_BIN");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
