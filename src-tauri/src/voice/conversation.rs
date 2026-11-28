// conversation.rs — Continuous-conversation state machine
//
// Drives multi-turn voice ↔ TTS interaction:
//   start → Listening (energy-threshold VAD on streaming PCM)
//        → segment-end (≥700ms silence after ≥600ms speech)
//        → Transcribing (POST /transcribe in a worker thread)
//        → emit "stt-result" → Speaking
//        → on TtsDone (signalled from the frontend) → Listening
//        → if Listening idle for `silence_timeout_s` → emit "conversation-ended" → Idle
//
// During Speaking, check overlapping audio windows for the enrolled wake phrase.
// A match enters Acknowledging: old output is invalidated, the frontend plays
// the cue, and only a matching completion opens a fresh Listening buffer.
// Wake audio and cue audio are never used as command pre-roll.
//
// With `conversation_owner_only`, every Listening utterance must match the
// selected voiceprint before STT; mismatches and check errors are dropped
// silently (fail closed) and listening resumes.
//
// All cross-thread coordination flows through a single mpsc channel into the
// worker thread, so the worker is the sole owner of mutable state — no shared
// locks beyond the channel itself and the active-flag atomic.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use hound::{SampleFormat as HoundSampleFormat, WavSpec, WavWriter};
use tauri::{AppHandle, Emitter};

use crate::voice::record::{
    current_owner, start_streaming_capture, stop_streaming_capture, StreamingHandle,
    OWNER_CONVERSATION, OWNER_NONE, OWNER_WAKE,
};
use crate::voice::stt::{transcribe_until, CancelToken, SttResult};

/// Fallback default for the per-utterance silence flush window. The live value
/// comes from `pause_tolerance_ms` passed in by the frontend; this constant is
/// only used when the frontend omits it. Keep low enough that an unconfigured
/// install still feels responsive.
const SEGMENT_END_SILENCE_MS: u64 = 1500;
/// Minimum speech for the Stop flush to send buffered audio to STT. The
/// Listening silence flush deliberately ignores it (see `should_flush`).
const MIN_UTTERANCE_MS: u64 = 300;
const MAX_UTTERANCE_S: f32 = 30.0;
/// Listening floor RMS (normalized to [0, 1]). ~ -36 dBFS. Tuned for typical
/// laptop built-in mic at conversational distance. Combined with an adaptive
/// noise-floor EMA (see worker_loop) so background noise can't keep the
/// segment-end-silence detector permanently armed.
const SPEECH_RMS_THRESHOLD: f32 = 0.015;
/// Multiplier applied to the rolling noise-floor EMA when computing the
/// effective speech threshold. Effective = max(SPEECH_RMS_THRESHOLD,
/// noise_floor * N).min(CAP). Kept light so speech still triggers easily.
const NOISE_FLOOR_MARGIN: f32 = 1.6;
/// Hard ceiling on the effective speech threshold — prevents runaway adaptive
/// floor from making the mic effectively deaf in noisy rooms.
const EFFECTIVE_THRESHOLD_CAP: f32 = 0.03;
/// Hysteresis release floor: once we're in a speech burst, RMS must drop below
/// this to exit the burst. Set well above the captured ambient noise floor
/// (~0.0005) but below typical voice-valley RMS (~0.004-0.012), so consonant→
/// vowel transitions don't drop us out of speech mid-word.
const SPEECH_RELEASE_RMS_THRESHOLD: f32 = 0.003;
/// Release-threshold companion to NOISE_FLOOR_MARGIN: the effective release
/// also scales with noise so a noisy room doesn't trap us in burst=true.
const RELEASE_NOISE_FLOOR_MARGIN: f32 = 1.2;
const TICK_MS: u64 = 100;
/// Max consecutive empty STT results before auto-ending the conversation.
/// Each empty result means VAD detected sound but Silero/Whisper found no human speech
/// (birds, clicks, background noise). After this many in a row, end the conversation
/// and return to wake/Fn-key idle state. Kept at 3 so a single cough / "嗯"
/// filtered by hallucination-suppression doesn't kill the session — the real
/// session end is the silence_timeout_s idle deadline.
const MAX_CONSECUTIVE_EMPTY_STT: u32 = 3;

// Use the user-configured silence_timeout_s everywhere — no hardcoded override.

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Listening,
    Transcribing,
    Speaking,
    Acknowledging,
}

enum Msg {
    AudioChunk(Vec<i16>, u32, Instant),
    /// Turn, result, latency in ms, whether PA's audio was playing when the window was taken,
    /// loudest 100 ms frame RMS of the submitted window.
    WakeResult(u64, Result<crate::voice::sherpa_wake::WakeCheckResult, String>, u64, bool, f64),
    Ready(u64, bool, Duration),
    SttResult(Result<SttResult, String>),
    SpeakerRejected(f32),
    TtsStarted,
    TtsDone(u64),
    Stop,
}

/// Slot holds the current worker's generation id + sender. Generation increments on
/// every `start_conversation` so a late-exiting worker can detect when its slot has
/// already been replaced and skip cleanup.
static WORKER_TX: OnceLock<Mutex<Option<(u64, Sender<Msg>)>>> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);
static READY_ID: AtomicU64 = AtomicU64::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn worker_tx_slot() -> &'static Mutex<Option<(u64, Sender<Msg>)>> {
    WORKER_TX.get_or_init(|| Mutex::new(None))
}

fn send_msg(msg: Msg) -> bool {
    if let Ok(guard) = worker_tx_slot().lock() {
        if let Some((_, tx)) = guard.as_ref() {
            return tx.send(msg).is_ok();
        }
    }
    false
}

pub fn is_active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

pub fn on_tts_started() {
    let _ = send_msg(Msg::TtsStarted);
}

pub fn on_tts_done(generation: u64) {
    let _ = send_msg(Msg::TtsDone(generation));
}

pub fn acknowledge_ready(id: u64, played: bool, ready_delay_ms: Option<u64>) {
    let delay = Duration::from_millis(ready_delay_ms.unwrap_or(0).min(5_000));
    let _ = send_msg(Msg::Ready(id, played, delay));
}

pub fn stop_conversation() {
    let _ = send_msg(Msg::Stop);
}

pub fn start_conversation(
    app: AppHandle,
    silence_timeout_s: Option<u64>,
    pause_tolerance_ms: Option<u64>,
    speech_rms_threshold: Option<f32>,
    single_shot: Option<bool>,
    wake_word_threshold: Option<f32>,
    barge_in_enabled: Option<bool>,
) -> Result<(), String> {
    if ACTIVE
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("conversation already active".into());
    }

    // The gate picks a sample for the current source; checked again once the
    // capture has started (see below).
    let gate_epoch = crate::voice::remote::source_epoch();
    let owner_gate = match owner_gate() {
        Ok(gate) => gate,
        Err(e) => {
            ACTIVE.store(false, Ordering::Release);
            return Err(e);
        }
    };

    // Owner-transition gate (record.rs file-header doc):
    //   SINGLE_SHOT  → CONVERSATION  ✗ refused (different active flow)
    //   WAKE         → CONVERSATION  ✓ pre-empt: stop wake, frontend re-arms
    //   NONE         → CONVERSATION  ✓
    //   CONVERSATION → CONVERSATION  ✗ already caught by ACTIVE check above
    match current_owner() {
        OWNER_WAKE => {
            crate::voice::sherpa_wake::stop_wake_listener();
            // stop_wake_listener joins the worker, but the audio-streaming
            // thread releases the capture device asynchronously via Drop.
            // Spin briefly until it's done so start_streaming_capture won't
            // hit "capture busy: wake".
            for _ in 0..50 {
                if current_owner() == OWNER_NONE {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
        OWNER_NONE | OWNER_CONVERSATION => {}
        _ => {
            ACTIVE.store(false, Ordering::Release);
            return Err("单次录音进行中，无法启动连续对话".into());
        }
    }

    let (tx, rx) = mpsc::channel::<Msg>();
    let tx_for_cpal = tx.clone();

    let stream_handle = match start_streaming_capture(OWNER_CONVERSATION, move |samples, sr| {
        let _ = tx_for_cpal.send(Msg::AudioChunk(samples.to_vec(), sr, Instant::now()));
    }) {
        Ok(h) => h,
        Err(e) => {
            ACTIVE.store(false, Ordering::Release);
            return Err(format!("streaming capture failed: {}", e));
        }
    };
    // A switch between the gate and the capture would start a live session
    // on the new source with the old source's sample.
    if crate::voice::remote::source_epoch() != gate_epoch {
        stop_streaming_capture(stream_handle);
        ACTIVE.store(false, Ordering::Release);
        return Err("音频源刚刚切换，请重试".into());
    }

    // Reserve a fresh generation id; the worker uses it to scope its cleanup so a
    // late-exiting old worker can't clobber the slot of a newly-started session.
    let my_gen = GENERATION.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    {
        let mut guard = worker_tx_slot()
            .lock()
            .map_err(|_| "worker tx poisoned".to_string())?;
        *guard = Some((my_gen, tx.clone()));
    }

    let timeout = silence_timeout_s.unwrap_or(5).clamp(2, 30);
    let pause_tolerance = pause_tolerance_ms
        .unwrap_or(SEGMENT_END_SILENCE_MS)
        .clamp(500, 5000);
    let speech_threshold = speech_rms_threshold
        .unwrap_or(SPEECH_RMS_THRESHOLD)
        .clamp(0.003, 0.030);
    let wake_threshold = wake_word_threshold.unwrap_or(0.35).clamp(0.1, 1.0);
    let app_clone = app.clone();

    std::thread::Builder::new()
        .name("conversation-worker".into())
        .spawn(move || {
            worker_loop(
                app_clone,
                rx,
                tx,
                stream_handle,
                timeout,
                pause_tolerance,
                speech_threshold,
                single_shot.unwrap_or(false),
                wake_threshold,
                barge_in_enabled.unwrap_or(true),
                owner_gate,
            );
            // Only clear shared state if our generation still owns the slot.
            // Otherwise, a newer start_conversation has already taken over.
            if let Ok(mut guard) = worker_tx_slot().lock() {
                let still_mine = guard.as_ref().map(|(g, _)| *g == my_gen).unwrap_or(false);
                if still_mine {
                    *guard = None;
                    ACTIVE.store(false, Ordering::Release);
                    // Sessions can end without a key press (idle timeout,
                    // single-shot break, Stop). Clear the hotkey toggle so the
                    // next press starts a session — but only while we still own
                    // the slot, or a late exit would clobber a newer session's
                    // active state and reintroduce the press/release mismatch.
                    crate::voice::hotkey::set_active_state(false);
                    // A fallback transcription of this session has no one to report to.
                    crate::voice::stt::cancel_fallback();
                }
            }
        })
        .map_err(|e| {
            // Spawn failed: roll back the slot we just reserved.
            if let Ok(mut guard) = worker_tx_slot().lock() {
                if guard.as_ref().map(|(g, _)| *g == my_gen).unwrap_or(false) {
                    *guard = None;
                }
            }
            ACTIVE.store(false, Ordering::Release);
            format!("worker spawn: {}", e)
        })?;

    eprintln!(
        "[conv] started — initial wait {}s, post-empty wait {}s, pause tolerance {}ms, mic sensitivity {:.4}",
        timeout, timeout, pause_tolerance, speech_threshold
    );
    Ok(())
}

fn worker_loop(
    app: AppHandle,
    rx: std::sync::mpsc::Receiver<Msg>,
    tx: Sender<Msg>,
    stream_handle: StreamingHandle,
    silence_timeout_s: u64,
    pause_tolerance_ms: u64,
    speech_rms_threshold: f32,
    single_shot: bool,
    wake_threshold: f32,
    barge_in_enabled: bool,
    owner_gate: Option<(OwnerSample, f32)>,
) {
    let device_channels = stream_handle.channels.max(1);
    let mut mode = if single_shot {
        Mode::Listening
    } else {
        Mode::Acknowledging
    };
    let mut utter_buf: Vec<i16> = Vec::with_capacity(48_000);
    let mut utter_sr: u32 = stream_handle.sample_rate;
    let mut silence_run_ms: u64 = 0;
    let mut accumulated_speech_ms: u64 = 0;
    let mut listening_idle_ms: u64 = 0;
    // When the current Listening turn began (start, cue end, reply end).
    let mut no_progress_since = Instant::now();
    // Active idle deadline — uses silence_timeout_s from user settings.
    let mut current_idle_target_ms: u64 = silence_timeout_s * 1000;
    // Rolling EMA of RMS during quiet Listening — adapts threshold to room noise.
    let mut noise_floor: f32 = 0.0;
    let mut consecutive_empty_stt: u32 = 0;
    let mut wake_window = crate::voice::wake_window::WakeWindow::default();
    let mut wake_epoch: u64 = 0;
    let mut wake_pending = false;
    // Interruption checks of the current Speaking turn (None outside Speaking).
    let mut barge_stats: Option<BargeStats> = None;
    let mut ready_id = READY_ID.fetch_add(1, Ordering::Relaxed) + 1;
    let mut accept_after = Instant::now();
    let mut ready_since = Instant::now();
    // Hysteresis state: once an above-threshold chunk flips this true, we stay
    // "in speech" through vowel valleys until RMS drops below effective_release.
    // Without this, single-threshold VAD misses inter-syllable dips and the
    // accumulated_speech_ms tally never reaches MIN_UTTERANCE_MS.
    let mut in_speech_burst: bool = false;
    // Listening-mode diagnostics: emit logs only on speech edges, not every tick.
    let mut listening_speech_active: bool = false;
    let mut listening_speech_run_ms: u64 = 0;
    let mut listening_speech_peak_rms: f32 = 0.0;

    let emit_state = |s: &str| {
        let _ = app.emit("conversation-state", s);
    };

    if single_shot {
        emit_state("listening");
    } else {
        let _ = app.emit("conversation-ready-prompt", ready_id);
    }

    loop {
        if stream_handle.is_stale() {
            // Phone attached or left: this capture's audio no longer arrives.
            eprintln!("[conv] audio source switched, ending conversation");
            let _ = app.emit("conversation-ended", ());
            break;
        }
        if mode == Mode::Acknowledging && ready_since.elapsed() > Duration::from_secs(30) {
            let _ = app.emit("stt-error", serde_json::json!({"error": "等待确认音效超时，请重新开始对话"}));
            let _ = app.emit("conversation-ended", ());
            break;
        }
        match rx.recv_timeout(Duration::from_millis(TICK_MS)) {
            Ok(Msg::Stop) => {
                // Flush any buffered speech before stopping.
                if !utter_buf.is_empty() && accumulated_speech_ms >= MIN_UTTERANCE_MS {
                    let flushed = std::mem::take(&mut utter_buf);
                    eprintln!(
                        "[conv] Stop: flushing {} samples ({}ms speech)",
                        flushed.len(),
                        accumulated_speech_ms
                    );
                    // Don't break yet — let the SttResult handler do it
                    // for single-shot, or transition to Speaking for continuous.
                    spawn_transcribe(flushed, utter_sr, tx.clone(), owner_gate.clone());
                    mode = Mode::Transcribing;
                    emit_state("transcribing");
                    // Continue the loop so SttResult can be processed.
                    // A second Stop will be a hard break.
                    continue;
                }
                let _ = app.emit("conversation-ended", ());
                break;
            }

            Ok(Msg::AudioChunk(samples, sr, captured_at)) => {
                if mode == Mode::Acknowledging || captured_at < accept_after {
                    continue;
                }
                if samples.is_empty() {
                    continue;
                }
                // Downmix to mono if needed, in-place into a scratch buffer.
                let mono = downmix_to_mono(&samples, device_channels);
                let chunk_ms = (mono.len() as u64 * 1000) / sr.max(1) as u64;
                let rms = rms_i16(&mono);
                // Effective speech bar adapts to room noise: max of the static
                // floor and a margin above the rolling noise EMA, then capped so
                // a runaway floor can't make the mic effectively deaf.
                let effective_threshold = speech_rms_threshold
                    .max(noise_floor * NOISE_FLOOR_MARGIN)
                    .min(EFFECTIVE_THRESHOLD_CAP);
                let effective_release =
                    SPEECH_RELEASE_RMS_THRESHOLD.max(noise_floor * RELEASE_NOISE_FLOOR_MARGIN);
                if rms > effective_threshold {
                    in_speech_burst = true;
                } else if rms < effective_release {
                    in_speech_burst = false;
                }
                let is_speech = in_speech_burst;

                match mode {
                    Mode::Listening => {
                        // Hard cap: sound that keeps going without ever becoming
                        // text (TV, birds, other speakers) cannot hold the
                        // conversation open. Reset only by a recognised turn.
                        // An utterance being recorded is never cut: it ends at
                        // MAX_UTTERANCE_S at the latest and is transcribed first.
                        if accumulated_speech_ms == 0
                            && no_progress_since.elapsed() >= no_progress_limit(silence_timeout_s)
                        {
                            let _ = app.emit("conversation-ended", ());
                            eprintln!(
                                "[conv] no recognised utterance for {}s, ending",
                                no_progress_limit(silence_timeout_s).as_secs()
                            );
                            break;
                        }
                        if is_speech {
                            listening_speech_run_ms =
                                listening_speech_run_ms.saturating_add(chunk_ms);
                            listening_speech_peak_rms = listening_speech_peak_rms.max(rms);
                            if !listening_speech_active {
                                listening_speech_active = true;
                                eprintln!(
                                    "[conv] speech detected: rms={:.4} start={:.4} rel={:.4} floor={:.4}",
                                    rms, effective_threshold, effective_release, noise_floor
                                );
                                // Status strip pulses its speech dot on each burst start.
                                let _ = app.emit("conv-speech-detected", ());
                            }
                        } else if listening_speech_active {
                            eprintln!(
                                "[conv] speech ended: duration={}ms peak_rms={:.4}",
                                listening_speech_run_ms, listening_speech_peak_rms
                            );
                            listening_speech_active = false;
                            listening_speech_run_ms = 0;
                            listening_speech_peak_rms = 0.0;
                        }

                        if is_speech {
                            if accumulated_speech_ms == 0 {
                                // The frontend counts down how long this utterance may run.
                                let _ = app.emit(
                                    "conv-utterance-start",
                                    (MAX_UTTERANCE_S * 1000.0) as u64,
                                );
                            }
                            utter_buf.extend_from_slice(&mono);
                            utter_sr = sr;
                            accumulated_speech_ms += chunk_ms;
                            silence_run_ms = 0;
                        } else {
                            // Quiet chunk outside an active utterance — feed the
                            // noise-floor EMA so we adapt to the room's baseline.
                            // Gate on rms well below threshold so quiet speech that
                            // sits just under the bar can't be absorbed as noise
                            // (which would raise effective_threshold and lock us out).
                            if accumulated_speech_ms == 0 && rms < speech_rms_threshold * 0.4 {
                                noise_floor = 0.95 * noise_floor + 0.05 * rms;
                            }
                            // Padding silence inside an active utterance still
                            // gets buffered (so trailing silence reaches Whisper).
                            if accumulated_speech_ms > 0 {
                                utter_buf.extend_from_slice(&mono);
                                silence_run_ms += chunk_ms;

                                let total_secs = utter_buf.len() as f32 / utter_sr.max(1) as f32;
                                if should_flush(silence_run_ms, pause_tolerance_ms, total_secs) {
                                    if listening_speech_active {
                                        eprintln!(
                                            "[conv] speech ended: duration={}ms peak_rms={:.4}",
                                            listening_speech_run_ms, listening_speech_peak_rms
                                        );
                                        listening_speech_active = false;
                                        listening_speech_run_ms = 0;
                                        listening_speech_peak_rms = 0.0;
                                    }
                                    let flushed = std::mem::take(&mut utter_buf);
                                    accumulated_speech_ms = 0;
                                    silence_run_ms = 0;
                                    mode = Mode::Transcribing;
                                    emit_state("transcribing");
                                    spawn_transcribe(flushed, utter_sr, tx.clone(), owner_gate.clone());
                                }
                            } else {
                                // Only true silence counts toward the idle
                                // timeout. Sounds do not reset it, and neither
                                // does an empty or rejected result: it restarts
                                // only when a new Listening turn begins.
                                listening_idle_ms += chunk_ms;
                                if listening_idle_ms >= current_idle_target_ms {
                                    let _ = app.emit("conversation-ended", ());
                                    eprintln!(
                                        "[conv] idle {}s, ending",
                                        current_idle_target_ms / 1000
                                    );
                                    break;
                                }
                            }
                        }
                    }
                    Mode::Transcribing => {
                        // Hold off accumulating during STT round-trip; samples
                        // captured here would belong to the model's response
                        // window, not the user turn.
                        listening_speech_active = false;
                        listening_speech_run_ms = 0;
                        listening_speech_peak_rms = 0.0;
                    }
                    Mode::Speaking => {
                        let playing = crate::commands::chat::local_audio_playing();
                        if let (Some(stats), true) = (barge_stats.as_mut(), playing) {
                            stats.playing_ms += chunk_ms;
                        }
                        if barge_in_enabled {
                            if let Some(window) = wake_window.push(&mono, sr, !wake_pending) {
                                wake_pending = true;
                                let peak_rms = crate::voice::wake_window::peak_frame_rms(&window, sr as usize / 10);
                                let tx = tx.clone();
                                let epoch = wake_epoch;
                                std::thread::spawn(move || {
                                    let started = Instant::now();
                                    let result = crate::voice::sherpa_wake::check_interrupt_wake(
                                        &window,
                                        sr,
                                        wake_threshold,
                                    );
                                    let latency_ms = started.elapsed().as_millis() as u64;
                                    let _ = tx.send(Msg::WakeResult(epoch, result, latency_ms, playing, peak_rms));
                                });
                            }
                        }
                    }
                    Mode::Acknowledging => {}
                }
            }

            Ok(Msg::SttResult(result)) => {
                let had_text = match &result {
                    Ok(r) => !r.text.is_empty(),
                    Err(_) => false,
                };
                match result {
                    Ok(r) => {
                        eprintln!("[conv] stt-result: {:?} ({})", r.text, r.language);
                        let _ = app.emit(
                            "stt-result",
                            serde_json::json!({
                                "text": r.text,
                                "language": r.language,
                            }),
                        );
                    }
                    Err(e) => {
                        eprintln!("[conv] stt-error: {}", e);
                        let _ = app.emit("stt-error", serde_json::json!({ "error": e }));
                    }
                }
                if had_text {
                    // Real utterance → expect a TTS response next.
                    consecutive_empty_stt = 0;
                    if single_shot {
                        // Single-shot mode: emit result and exit immediately.
                        // Frontend handles STT → LLM pipeline.
                        eprintln!("[conv] single-shot: stt done, exiting");
                        let _ = app.emit("conversation-ended", ());
                        break;
                    }
                    mode = Mode::Speaking;
                    wake_epoch = wake_epoch.wrapping_add(1);
                    if let Some(stats) = barge_stats.take() {
                        stats.finish(wake_window.gated, false);
                    }
                    wake_window.clear();
                    if barge_in_enabled {
                        barge_stats = Some(BargeStats::new(wake_epoch));
                    }
                    in_speech_burst = false;
                    emit_state("speaking");
                } else {
                    // Empty result (VAD false-positive from birds/noise).
                    consecutive_empty_stt += 1;
                    eprintln!(
                        "[conv] empty STT result ({}/{})",
                        consecutive_empty_stt, MAX_CONSECUTIVE_EMPTY_STT
                    );
                    if consecutive_empty_stt >= MAX_CONSECUTIVE_EMPTY_STT {
                        eprintln!(
                            "[conv] {} consecutive empty results, ending conversation",
                            consecutive_empty_stt
                        );
                        let _ = app.emit("conversation-ended", ());
                        break;
                    }
                    // Back to Listening; the idle clock keeps running.
                    mode = Mode::Listening;
                    silence_run_ms = 0;
                    accumulated_speech_ms = 0;
                    utter_buf.clear();

                    in_speech_burst = false;
                    emit_state("listening");
                }
            }

            Ok(Msg::SpeakerRejected(score)) => {
                eprintln!("[conv] speaker rejected: score={:.3}", score);
                if single_shot {
                    let _ = app.emit("conversation-ended", ());
                    break;
                }
                // Counts as an empty result (user decision 2026-11-27): noise
                // and other speakers end the conversation like empty STT does.
                // The idle clock keeps running.
                consecutive_empty_stt += 1;
                eprintln!(
                    "[conv] rejected counts as empty ({}/{})",
                    consecutive_empty_stt, MAX_CONSECUTIVE_EMPTY_STT
                );
                if consecutive_empty_stt >= MAX_CONSECUTIVE_EMPTY_STT {
                    eprintln!(
                        "[conv] {} consecutive empty or rejected results, ending conversation",
                        consecutive_empty_stt
                    );
                    let _ = app.emit("conversation-ended", ());
                    break;
                }
                mode = Mode::Listening;
                silence_run_ms = 0;
                accumulated_speech_ms = 0;
                utter_buf.clear();
                in_speech_burst = false;
                emit_state("listening");
            }

            Ok(Msg::WakeResult(epoch, result, latency_ms, playing, peak_rms)) => {
                wake_pending = false;
                if mode != Mode::Speaking || epoch != wake_epoch {
                    continue;
                }
                // Errors fail closed (no interruption) but are always logged.
                let matched = match (&result, barge_stats.as_mut()) {
                    (_, None) => false,
                    (r, Some(stats)) => stats.record(r, latency_ms, wake_threshold, playing, peak_rms),
                };
                if !matched {
                    continue;
                }
                if let Some(stats) = barge_stats.take() {
                    stats.finish(wake_window.gated, true);
                }
                crate::commands::chat::stop_audio_queue("barge-in wake");
                mode = Mode::Acknowledging;
                ready_since = Instant::now();
                wake_epoch = wake_epoch.wrapping_add(1);
                wake_window.clear();
                utter_buf.clear();
                accumulated_speech_ms = 0;
                silence_run_ms = 0;
                in_speech_burst = false;
                ready_id = READY_ID.fetch_add(1, Ordering::Relaxed) + 1;
                let _ = app.emit("conversation-barge-in", ());
                let _ = app.emit("conversation-ready-prompt", ready_id);
            }
            Ok(Msg::Ready(id, played, ready_delay)) => {
                if mode != Mode::Acknowledging || id != ready_id {
                    continue;
                }
                if !played {
                    let _ = app.emit(
                        "stt-error",
                        serde_json::json!({"error": "确认音效播放失败，请重新开始对话"}),
                    );
                    let _ = app.emit("conversation-ended", ());
                    break;
                }
                // Timestamp on capture, not processing: queued cue samples cannot leak.
                // The frontend sends this as soon as the cue starts, with a delay that
                // expires at the cue's end, so there is no post-cue IPC gap.
                accept_after = Instant::now() + ready_delay;
                mode = Mode::Listening;
                listening_idle_ms = 0;
                no_progress_since = Instant::now();
                utter_buf.clear();
                accumulated_speech_ms = 0;
                silence_run_ms = 0;
                in_speech_burst = false;
                emit_state("listening");
            }
            Ok(Msg::TtsStarted) => {
                // Speaking already covers generation and playback. Sentence boundaries
                // must not reset keyword windows or reopen a completed interruption.
            }
            Ok(Msg::TtsDone(generation)) => {
                if mode != Mode::Speaking || generation != crate::commands::chat::audio_generation()
                {
                    continue;
                }
                wake_epoch = wake_epoch.wrapping_add(1);
                if let Some(stats) = barge_stats.take() {
                    stats.finish(wake_window.gated, false);
                }
                wake_window.clear();
                // Same cue as after wake or barge-in, so the user hears that PA
                // is done and listening; Msg::Ready then switches to Listening.
                mode = Mode::Acknowledging;
                ready_since = Instant::now();
                current_idle_target_ms = silence_timeout_s * 1000;
                silence_run_ms = 0;
                utter_buf.clear();
                accumulated_speech_ms = 0;
                in_speech_burst = false;
                ready_id = READY_ID.fetch_add(1, Ordering::Relaxed) + 1;
                let _ = app.emit("conversation-ready-prompt", ready_id);
            }
            Err(RecvTimeoutError::Timeout) => {}

            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    if let Some(stats) = barge_stats.take() {
        stats.finish(wake_window.gated, false);
    }
    stop_streaming_capture(stream_handle);
    eprintln!("[conv] worker exit");
}

/// Wake-phrase interruption checks during one Speaking turn. Keyword hits,
/// errors and a summary when the turn ends go to stderr and to
/// `~/.pocket-agent/logs/barge-in.log`; plain misses are only counted.
struct BargeStats {
    turn: u64,
    started: Instant,
    checks: u32,
    /// Checks of windows taken while PA's audio was playing on this computer.
    checks_playing: u32,
    /// Time PA's audio was actually playing (the rest is waiting for Hermes/TTS).
    playing_ms: u64,
    keyword_hits: u32,
    speaker_rejects: u32,
    errors: u32,
    max_latency_ms: u64,
}

impl BargeStats {
    fn new(turn: u64) -> Self {
        BargeStats {
            turn,
            started: Instant::now(),
            checks: 0,
            checks_playing: 0,
            playing_ms: 0,
            keyword_hits: 0,
            speaker_rejects: 0,
            errors: 0,
            max_latency_ms: 0,
        }
    }

    /// Count one check; true when it should interrupt.
    fn record(
        &mut self,
        result: &Result<crate::voice::sherpa_wake::WakeCheckResult, String>,
        latency_ms: u64,
        threshold: f32,
        playing: bool,
        peak_rms: f64,
    ) -> bool {
        self.checks += 1;
        if playing {
            self.checks_playing += 1;
        }
        self.max_latency_ms = self.max_latency_ms.max(latency_ms);
        match result {
            Err(e) => {
                self.errors += 1;
                barge_log(&format!("[conv] barge-in error: {e} latency={latency_ms}ms"));
                false
            }
            Ok(r) if !r.keyword_match => {
                // KWS returns no text on a miss; log the window's loudness so
                // missed attempts can be told apart from silence.
                barge_log(&format!(
                    "[conv] barge-in miss: peak_rms={peak_rms:.4} latency={latency_ms}ms playing={playing}"
                ));
                false
            }
            Ok(r) => {
                self.keyword_hits += 1;
                barge_log(&format!(
                    "[conv] barge-in check: kw=\"{}\" speaker_match={} score={:.2} threshold={:.2} start={}ms peak_rms={:.4} latency={}ms playing={}",
                    r.keyword_text, r.speaker_match, r.score, threshold, r.start_ms, peak_rms, latency_ms, playing
                ));
                let interrupts = r.interrupts();
                if !interrupts {
                    self.speaker_rejects += 1;
                }
                interrupts
            }
        }
    }

    fn finish(self, gated: u32, interrupted: bool) {
        barge_log(&format!(
            "[conv] barge-in summary: turn={} speaking={:.1}s playing={:.1}s checks={} checks_playing={} too_quiet={} keyword_hits={} speaker_rejects={} errors={} max_latency={}ms interrupted={}",
            self.turn,
            self.started.elapsed().as_secs_f32(),
            self.playing_ms as f32 / 1000.0,
            self.checks,
            self.checks_playing,
            gated,
            self.keyword_hits,
            self.speaker_rejects,
            self.errors,
            self.max_latency_ms,
            interrupted
        ));
    }
}

fn barge_log(line: &str) {
    eprintln!("{line}");
    #[cfg(not(test))]
    append_barge_log(line);
}

#[cfg(not(test))]
fn append_barge_log(line: &str) {
    use std::io::Write;
    const MAX_BYTES: u64 = 1024 * 1024;
    let Some(dir) = dirs::home_dir().map(|h| h.join(".pocket-agent").join("logs")) else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("barge-in.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(&path, dir.join("barge-in.log.1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let _ = writeln!(f, "{ts} {line}");
    }
}

/// The owner's sample for the current audio source, and the threshold, when
/// every utterance must match. A source switch ends the conversation, so the
/// sample picked here holds for the whole session.
fn owner_gate() -> Result<Option<(OwnerSample, f32)>, String> {
    use crate::voice::sherpa_wake::{effective_voiceprint, voiceprints_dir, VoiceSource};
    let config = crate::commands::settings_repository::load()?;
    if !config.conversation_owner_only {
        return Ok(None);
    }
    let Some(sample) = effective_voiceprint(&voiceprints_dir(), &config.last_enrolled_speaker, VoiceSource::current())
    else {
        return Err("已开启「连续对话仅识别本人」，请先录制声纹".into());
    };
    Ok(Some((sample, config.wake_word_threshold)))
}

type OwnerSample = (crate::voice::sherpa_wake::VoiceSource, std::path::PathBuf);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OwnerDecision {
    Pass,
    Reject,
    Error,
}

impl OwnerDecision {
    fn as_str(self) -> &'static str {
        match self {
            OwnerDecision::Pass => "pass",
            OwnerDecision::Reject => "reject",
            OwnerDecision::Error => "error",
        }
    }
}

fn evaluate_owner_gate(
    outcome: &Result<crate::voice::sherpa_wake::OwnerScore, String>,
    threshold: f32,
) -> OwnerDecision {
    match outcome {
        Err(_) => OwnerDecision::Error,
        // Speech-only score: the voiceprint is enrolled from speech only, and
        // a clip without speech (trimmed missing) is never the owner.
        Ok(s) => match s.trimmed {
            Some(t) if t.is_finite() && threshold.is_finite() && t >= threshold => OwnerDecision::Pass,
            _ => OwnerDecision::Reject,
        },
    }
}

fn format_owner_gate_log(
    decision: OwnerDecision,
    outcome: &Result<crate::voice::sherpa_wake::OwnerScore, String>,
    threshold: f32,
    audio_secs: f32,
    sample_source: &str,
) -> String {
    let sanitize = |s: &str| s.replace(['\r', '\n'], " ");
    let (score_s, trimmed_s, speech_s, err_s) = match outcome {
        Ok(s) => (
            format!("{:.3}", s.score),
            s.trimmed
                .filter(|v| v.is_finite())
                .map(|v| format!("{:.3}", v))
                .unwrap_or_else(|| "-".into()),
            s.speech_s
                .filter(|v| v.is_finite())
                .map(|v| format!("{:.2}s", v))
                .unwrap_or_else(|| "-".into()),
            s.trim_error
                .as_deref()
                .map(sanitize)
                .unwrap_or_else(|| "-".into()),
        ),
        Err(e) => ("-".into(), "-".into(), "-".into(), sanitize(e)),
    };
    format!(
        "[conv] owner gate: result={} score={} trimmed={} speech={} audio={:.2}s threshold={:.2} sample={} err={}",
        decision.as_str(),
        score_s,
        trimmed_s,
        speech_s,
        audio_secs,
        threshold,
        sample_source,
        err_s
    )
}

fn spawn_transcribe(
    samples: Vec<i16>,
    sample_rate: u32,
    tx: Sender<Msg>,
    owner_gate: Option<(OwnerSample, f32)>,
) {
    // Taken on the worker, while the session is live: ending the session
    // cancels this transcription in any stage, including the speaker check.
    let token = CancelToken::new();
    std::thread::Builder::new()
        .name("conv-transcribe".into())
        .spawn(move || {
            let path = std::env::temp_dir()
                .join(format!(
                    "pocket-agent-conversation-{}-{}.wav",
                    std::process::id(),
                    READY_ID.fetch_add(1, Ordering::Relaxed)
                ))
                .to_string_lossy()
                .into_owned();
            let wav_result = write_wav(&samples, sample_rate, &path);
            let wav_path = match wav_result {
                Ok(()) => path.as_str(),
                Err(e) => {
                    let _ = tx.send(Msg::SttResult(Err(e)));
                    return;
                }
            };

            if let Some((sample, threshold)) = owner_gate {
                let audio_secs = samples.len() as f32 / sample_rate.max(1) as f32;
                let outcome = crate::voice::sherpa_wake::owner_similarity(wav_path, &sample);
                let decision = evaluate_owner_gate(&outcome, threshold);
                barge_log(&format_owner_gate_log(
                    decision,
                    &outcome,
                    threshold,
                    audio_secs,
                    sample.0.as_str(),
                ));
                if decision != OwnerDecision::Pass {
                    let _ = std::fs::remove_file(&path);
                    let rejected_score = outcome.as_ref().ok().and_then(|s| s.trimmed).unwrap_or(0.0);
                    let _ = tx.send(Msg::SpeakerRejected(rejected_score));
                    return;
                }
            }

            let result = transcribe_until(wav_path, token);
            let _ = std::fs::remove_file(&path);
            let _ = tx.send(Msg::SttResult(result));
        })
        .ok();
}

fn write_wav(samples: &[i16], sample_rate: u32, path: &str) -> Result<(), String> {
    let spec = WavSpec {
        channels: 1,
        sample_rate,
        bits_per_sample: 16,
        sample_format: HoundSampleFormat::Int,
    };
    let mut writer = WavWriter::create(path, spec).map_err(|e| format!("wav create: {}", e))?;
    for &s in samples {
        writer
            .write_sample(s)
            .map_err(|e| format!("wav write: {}", e))?;
    }
    writer
        .finalize()
        .map_err(|e| format!("wav finalize: {}", e))
}

fn downmix_to_mono(samples: &[i16], channels: u16) -> Vec<i16> {
    if channels <= 1 {
        return samples.to_vec();
    }
    let ch = channels as usize;
    let frames = samples.len() / ch;
    let mut out = Vec::with_capacity(frames);
    for i in 0..frames {
        let base = i * ch;
        let mut sum: i32 = 0;
        for c in 0..ch {
            sum += samples[base + c] as i32;
        }
        out.push((sum / ch as i32) as i16);
    }
    out
}

/// Whether an utterance in progress should go to STT. No minimum-speech check:
/// a quiet speaker can register under MIN_UTTERANCE_MS of bursts, and with
/// speech > 0 the idle deadline is paused, so requiring it left the session
/// stuck until noise or MAX_UTTERANCE_S. Noise flushes come back as empty STT
/// results, which MAX_CONSECUTIVE_EMPTY_STT already bounds.
fn should_flush(silence_run_ms: u64, pause_tolerance_ms: u64, total_secs: f32) -> bool {
    silence_run_ms >= pause_tolerance_ms || total_secs >= MAX_UTTERANCE_S
}

/// Longest a Listening turn may go without a recognised utterance, silence or
/// not: three idle timeouts, at least 20 s.
fn no_progress_limit(silence_timeout_s: u64) -> Duration {
    Duration::from_secs(silence_timeout_s.saturating_mul(3).max(20))
}

fn rms_i16(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let f = s as f64 / i16::MAX as f64;
            f * f
        })
        .sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_quiet_speech_flushes_after_pause() {
        // 264ms of bursts (< MIN_UTTERANCE_MS), then a full pause: must flush.
        assert!(should_flush(2500, 2500, 3.0));
    }

    #[test]
    fn no_flush_before_pause_tolerance() {
        assert!(!should_flush(2400, 2500, 3.0));
    }

    #[test]
    fn flushes_at_max_utterance_length() {
        assert!(should_flush(0, 2500, MAX_UTTERANCE_S));
    }

    #[test]
    fn no_progress_limit_is_three_idle_timeouts_at_least_20s() {
        assert_eq!(no_progress_limit(5), Duration::from_secs(20));
        assert_eq!(no_progress_limit(10), Duration::from_secs(30));
    }

    fn check(keyword: bool, speaker: bool) -> Result<crate::voice::sherpa_wake::WakeCheckResult, String> {
        Ok(crate::voice::sherpa_wake::WakeCheckResult {
            keyword_match: keyword,
            speaker_match: speaker,
            keyword_text: if keyword { "pocky pocky".into() } else { String::new() },
            score: 0.3,
            start_ms: 0,
        })
    }

    #[test]
    fn barge_stats_count_every_outcome_and_only_full_matches_interrupt() {
        let mut stats = BargeStats::new(1);
        assert!(!stats.record(&check(false, false), 30, 0.4, true, 0.02));
        assert!(!stats.record(&check(true, false), 45, 0.4, true, 0.02));
        assert!(!stats.record(&Err("503".into()), 10, 0.4, false, 0.02));
        assert!(stats.record(&check(true, true), 20, 0.4, false, 0.02));
        assert_eq!(
            (stats.checks, stats.checks_playing, stats.keyword_hits, stats.speaker_rejects, stats.errors, stats.max_latency_ms),
            (4, 2, 2, 1, 1, 45)
        );
    }

    fn owner_score(score: f32, trimmed: Option<f32>, speech_s: Option<f32>, trim_error: Option<&str>) -> crate::voice::sherpa_wake::OwnerScore {
        crate::voice::sherpa_wake::OwnerScore {
            score,
            trimmed,
            speech_s,
            trim_error: trim_error.map(String::from),
        }
    }

    #[test]
    fn owner_gate_decision_is_fail_closed_and_uses_speech_only_score() {
        // Pass uses the speech-only score even when the full clip scores low.
        assert_eq!(
            evaluate_owner_gate(&Ok(owner_score(0.20, Some(0.50), Some(1.0), None)), 0.50),
            OwnerDecision::Pass
        );
        // Reject on the speech-only score even when the full clip scores high.
        assert_eq!(
            evaluate_owner_gate(&Ok(owner_score(0.85, Some(0.49), Some(1.0), None)), 0.50),
            OwnerDecision::Reject
        );
        // No speech (or trimming failed) rejects, whatever the full score.
        assert_eq!(evaluate_owner_gate(&Ok(owner_score(0.90, None, Some(0.0), None)), 0.50), OwnerDecision::Reject);
        assert_eq!(
            evaluate_owner_gate(&Ok(owner_score(0.90, None, None, Some("VAD model not loaded"))), 0.50),
            OwnerDecision::Reject
        );
        // Non-finite score or threshold must reject.
        assert_eq!(evaluate_owner_gate(&Ok(owner_score(0.9, Some(f32::NAN), None, None)), 0.50), OwnerDecision::Reject);
        assert_eq!(evaluate_owner_gate(&Ok(owner_score(0.9, Some(f32::INFINITY), None, None)), 0.50), OwnerDecision::Reject);
        assert_eq!(evaluate_owner_gate(&Ok(owner_score(0.9, Some(0.90), None, None)), f32::NAN), OwnerDecision::Reject);
        assert_eq!(evaluate_owner_gate(&Ok(owner_score(0.9, Some(0.90), None, None)), f32::INFINITY), OwnerDecision::Reject);
        // Error outcome fails closed.
        assert_eq!(evaluate_owner_gate(&Err("embed failed".into()), 0.50), OwnerDecision::Error);
    }

    #[test]
    fn owner_gate_log_matches_audit_format() {
        let pass = Ok(owner_score(0.512, Some(0.43), Some(1.24), None));
        assert_eq!(
            format_owner_gate_log(OwnerDecision::Pass, &pass, 0.50, 3.80, "desktop"),
            "[conv] owner gate: result=pass score=0.512 trimmed=0.430 speech=1.24s audio=3.80s threshold=0.50 sample=desktop err=-"
        );
        let no_trim = Ok(owner_score(0.410, None, None, Some("VAD model not loaded")));
        assert_eq!(
            format_owner_gate_log(OwnerDecision::Reject, &no_trim, 0.50, 2.50, "phone"),
            "[conv] owner gate: result=reject score=0.410 trimmed=- speech=- audio=2.50s threshold=0.50 sample=phone err=VAD model not loaded"
        );
        let err: Result<crate::voice::sherpa_wake::OwnerScore, String> = Err("dim mismatch".into());
        assert_eq!(
            format_owner_gate_log(OwnerDecision::Error, &err, 0.50, 1.00, "desktop"),
            "[conv] owner gate: result=error score=- trimmed=- speech=- audio=1.00s threshold=0.50 sample=desktop err=dim mismatch"
        );
    }
}
