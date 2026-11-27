<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { get } from 'svelte/store';
  import { invoke, isRemote, listen, type UnlistenFn } from './lib/ipc';
  import { getCurrentWindow, LogicalPosition, LogicalSize } from '@tauri-apps/api/window';

  import AvatarIcon from './lib/components/AvatarIcon.svelte';
  import DynamicIsland from './lib/components/DynamicIsland.svelte';
  import MobileLayout from './lib/components/mobile/MobileLayout.svelte';
  import Icon from './lib/components/Icon.svelte';
  import ChatPanel from './lib/components/ChatPanel.svelte';
  import StatusPanel from './lib/components/StatusPanel.svelte';
  import SttPanel from './lib/components/SttPanel.svelte';
  import ReasoningPanel from './lib/components/ReasoningPanel.svelte';
  import BreakConfirmModal from './lib/components/BreakConfirmModal.svelte';
  import ComputerApproval from './lib/components/ComputerApproval.svelte';

  import { characterState } from './lib/stores/character';
  import { chatStore, statusVisible } from './lib/stores/chat';
  import { settingsStore } from './lib/stores/settings';
  import { layoutStore } from './lib/stores/layout';
  import { onBackgroundSubagents, onSpeechDetected, onTurnEnd, onTurnStart, onTurnStep, refreshComputerStatus, settleSubagents } from './lib/stores/status';
  import { STATUS_PHRASES, langFromVoice, detectLang, convLabelsLang, type LangKey } from './lib/i18n';
  import { wakeErrorMessage } from './lib/wakeErrors';
  import { createSetupSequencer, type SetupSnapshot } from './lib/voiceSetup';
  import { PRESET_AVATAR_IMAGE, PRESET_AVATAR_GIF } from './lib/avatarPresets';

  // Remote mode (phone WebView over /ui) has no native window.
  const appWindow = isRemote ? null : getCurrentWindow();

  // ─── Drag (avatar only) ───
  function handleAvatarDragStart(e: MouseEvent) {
    const target = e.target as HTMLElement;
    if (target.closest('button, input, select, [role="textbox"]')) return;
    appWindow?.startDragging();
  }

  // ─── Chat send ───
  async function handleSendMessage(text: string, userLanguage?: string) {
    if (isTurnActive()) {
      requestNewTurn(() => { handleSendMessageImpl(text, userLanguage); });
      return;
    }
    return handleSendMessageImpl(text, userLanguage);
  }

  /** `silent`: PA's own turn (background result report) — no user bubble, not saved as the user's words. */
  async function handleSendMessageImpl(text: string, userLanguage?: string, silent = false) {
    if (silent) {
      userLanguage = currentInputLang;
    } else {
      // The user's own turn carries any finished background result; no separate report.
      cancelPendingReport();
      // Update current input language for status TTS (explicit param from STT wins,
      // otherwise detect from typed text).
      currentInputLang = (userLanguage as LangKey | undefined) ?? detectLang(text);

      chatStore.addUserMessage(text);
      // Save user message to history
      invoke('save_chat_message', { role: 'user', content: text }).catch(e => console.error('Failed to save user message:', e));
    }

    chatStore.clearThinkingSteps();
    chatStore.startStream();
    characterState.toThinking();
    islandMode = 'thinking';
    spiritPhase = 2;
    firstStreamDelta = false;
    try {
      await invoke('send_message', {
        text,
        ttsFormat: get(settingsStore).tts_format,
        ttsPrimaryVoice: get(settingsStore).tts_primary_voice,
        ttsAux1Voice: get(settingsStore).tts_aux1_voice,
        ttsAux2Voice: get(settingsStore).tts_aux2_voice,
        userLanguage: userLanguage || 'zh',
        fixedLang: get(settingsStore).fixed_lang || '',
        ttsEnabled: get(settingsStore).tts_enabled,
      });
    } catch (e) {
      chatStore.setError(ui().requestFailed(String(e)));
      onTurnEnd();
      characterState.toIdle();
      spiritPhase = 0;
    }
  }

  // ─── Background subagent finished: PA starts the reporting turn once idle ───
  let pendingReport = false;
  let pendingReportTimer: ReturnType<typeof setInterval> | null = null;

  function isIdleForReport(): boolean {
    // characterState too: chat-stream-end sets islandMode idle while the last sentences still play.
    return !conversationActive && !showBreakConfirm && !isTurnActive() && get(characterState) === 'idle'
      && (islandMode === 'idle' || islandMode === 'waiting_for_wake');
  }

  function cancelPendingReport() {
    pendingReport = false;
    if (pendingReportTimer) { clearInterval(pendingReportTimer); pendingReportTimer = null; }
  }

  function tryDeliverReport() {
    if (!pendingReport || !isIdleForReport()) return;
    cancelPendingReport();
    const text = currentInputLang === 'zh'
      ? '[Pocket Agent] 后台任务已完成，请把结果告诉用户。'
      : '[Pocket Agent] A background task has finished. Tell the user the result.';
    handleSendMessageImpl(text, undefined, true);
  }

  function onSubagentDelivered() {
    pendingReport = true;
    tryDeliverReport();
    if (pendingReport && !pendingReportTimer) pendingReportTimer = setInterval(tryDeliverReport, 1000);
  }

  // ─── Context menu ───
  let islandMode: "idle" | "recording" | "thinking" | "speaking" | "waiting_for_wake" | "verifying_speaker" = "idle";
  let spiritPhase = 0;
  let audioLevel = 0;
  let audioLevelTimer: ReturnType<typeof setInterval> | null = null;
  // Counts down how long the utterance being recorded may still run.
  let utteranceTimer: ReturnType<typeof setInterval> | null = null;
  let firstStreamDelta = false;
  let lastSpeakingHadAudio = true;
  let avatarEmotion: string | null = null;
  // Mouth follows per-sentence audio truth: on while a sentence plays, brief linger between sentences.
  let mouthActive = false;
  let mouthLingerTimer: ReturnType<typeof setTimeout> | null = null;
  let bridgeThinkingActive = false;
  // Custom .mavatar lives outside AppConfig (it can be megabytes), so it is fetched on its own.
  // undefined until the first read settles, so the bundled avatar doesn't flash before a custom one.
  let meshCustom: string | null | undefined = undefined;
  let meshCustomRequest = 0;

  async function refreshMeshCustom() {
    const request = ++meshCustomRequest;
    try {
      const data = await invoke<string | null>('get_setting_asset', { key: 'mesh_avatar' });
      // Only the latest request applies, and an unchanged file must not reload the avatar.
      if (request === meshCustomRequest && data !== meshCustom) meshCustom = data;
    } catch (e) {
      console.warn('[avatar] custom mesh avatar read failed:', e);
      if (meshCustom === undefined) meshCustom = null;
    }
  }

  // ─── Media skins: avatar content per state ───
  // Unset pictures fall back to the bundled presets; a custom static picture
  // without a custom animation keeps showing while thinking / speaking.
  $: labels = convLabelsLang($settingsStore.ui_lang);
  $: avatarImage = $settingsStore.avatar_image ?? PRESET_AVATAR_IMAGE;
  $: avatarAnimation = $settingsStore.avatar_gif ?? $settingsStore.avatar_image ?? PRESET_AVATAR_GIF;
  $: mediaSkins = {
    listening: 'user_input.gif',
    thinking: avatarAnimation,
    speaking: avatarAnimation,
  };
  let promptAudio: HTMLAudioElement | null = null;

  async function playPromptSound() {
    try {
      // 每次创建新的 Audio element，避免 Web Audio API sourceNode 只能用一次的问题
      promptAudio = new Audio('user_input.mp3');
      promptAudio.volume = 1;
      await promptAudio.play();
      console.log('[prompt] playing');
    } catch (e) {
      console.warn('[prompt] error:', e);
    }
  }
  // ─── Continuous conversation mode ───
  let conversationActive = false;
  let bridgeFallbackTimer: ReturnType<typeof setTimeout> | null = null;
  let conversationCueEpoch = 0;
  let interruptedReply = false;
  // Hermes compacts the session context before some turns (can take a couple of minutes).
  // Kept so the step can be removed even if ui_lang changed since it was added.
  let compactingStep = '';
  let compactingThisTurn = false;
  // Long turns: after 45s with no sound, say "still working" (at most once per 90s).
  let lastSoundAt = 0;
  let lastStillWorkingAt = 0;
  let lastUserSpeechAt = 0;

  function startTurnProgress() {
    lastSoundAt = Date.now();
    lastStillWorkingAt = 0;
    onTurnStart(checkStillWorking);
  }

  function checkStillWorking(elapsedSec: number) {
    const now = Date.now();
    if (islandMode === 'recording' || islandMode === 'speaking' || now - lastUserSpeechAt < 5000) return;
    if (now - lastSoundAt < 45000 || now - lastStillWorkingAt < 90000) return;
    lastStillWorkingAt = now;
    speakStatus({ kind: 'stillWorking', min: Math.max(1, Math.round(elapsedSec / 60)) });
  }

  async function cueDurationMs(audio: HTMLAudioElement): Promise<number> {
    if (Number.isFinite(audio.duration) && audio.duration > 0) {
      return Math.ceil(audio.duration * 1000);
    }
    return await new Promise<number>((resolve) => {
      const cleanup = () => {
        clearTimeout(timeout);
        audio.removeEventListener('loadedmetadata', loaded);
      };
      const loaded = () => {
        cleanup();
        resolve(Number.isFinite(audio.duration) && audio.duration > 0 ? Math.ceil(audio.duration * 1000) : 700);
      };
      const timeout = setTimeout(() => {
        cleanup();
        resolve(700);
      }, 300);
      audio.addEventListener('loadedmetadata', loaded, { once: true });
    });
  }

  async function playReadyCue(onStarted: (durationMs: number) => Promise<void>): Promise<void> {
    const audio = new Audio('user_input.mp3');
    promptAudio?.pause();
    promptAudio = audio;
    const durationMs = await cueDurationMs(audio);
    await audio.play();
    await onStarted(Math.min(durationMs + 30, 5000));
    await new Promise<void>((resolve, reject) => {
      const timeout = setTimeout(() => { audio.pause(); reject(new Error('Cue timeout')); }, 5000);
      audio.onended = () => { clearTimeout(timeout); resolve(); };
      audio.onerror = () => { clearTimeout(timeout); reject(new Error('Cue playback failed')); };
    });
  }

  function showSetupStatus() {
    if (!get(layoutStore).expanded) void layoutStore.expand();
  }

  // Setup states apply in backend order. Entering installing / error opens the
  // panel once — not on every pip line, so a user who collapses it stays collapsed.
  const applySetup = createSetupSequencer((s) => {
    const entering = get(chatStore).voiceSetupState !== s.state;
    chatStore.setVoiceSetup({ voiceSetupState: s.state, voiceSetupPhase: s.phase, voiceSetupDetail: s.detail });
    if (entering && (s.state === 'installing' || s.state === 'error')) showSetupStatus();
  });

  /// Start or stop a continuous conversation. Shared by fn-key-down and
  /// fn-key-up: the hotkey state machine alternates which of the two it emits,
  /// so treating either as the toggle keeps one press = one action regardless
  /// of which half of the cycle the key is currently on.
  function toggleContinuousConversation() {
    const cfg = get(settingsStore);
    if (conversationActive) {
      invoke('stop_continuous_conversation').catch(console.error);
      conversationActive = false;
      ++conversationCueEpoch;
      promptAudio?.pause();
      chatStore.setVoiceStatus(null);
      islandMode = 'idle';
      spiritPhase = 0;
      characterState.toIdle();
      return;
    }
    requestNewTurn(() => {
      conversationActive = true;
      interruptedReply = false;
      islandMode = 'recording';
      spiritPhase = 0;
      firstStreamDelta = false;
      chatStore.clear({ keepTranscript: true });
      chatStore.setVoiceStatus(voiceListeningText());
      characterState.toListening();
      invoke('start_continuous_conversation', {
        silenceTimeoutSecs: cfg.silence_timeout_secs,
        pauseToleranceMs: cfg.pause_tolerance_ms,
        speechRmsThreshold: cfg.speech_rms_threshold,
        bargeInRmsThreshold: cfg.barge_in_rms_threshold,
        wakeWordThreshold: cfg.wake_word_threshold,
        bargeInEnabled: cfg.barge_in_enabled,
      })
        .catch((e) => {
          console.error('[continuous] start failed', e);
          conversationActive = false;
          characterState.toIdle();
          islandMode = 'idle';
          chatStore.setError(ui().conversationStartFailed(String(e)));
        });
    });
  }

  // Labels in the current UI language, read when the text is shown.
  function ui() {
    return convLabelsLang(get(settingsStore).ui_lang);
  }

  function voiceListeningText(): string {
    return `🎤 ${ui().voiceListening}`;
  }

  function stopUtteranceCountdown() {
    if (utteranceTimer) { clearInterval(utteranceTimer); utteranceTimer = null; }
  }

  // The backend sends the utterance anyway when this runs out.
  function startUtteranceCountdown(maxMs: number) {
    stopUtteranceCountdown();
    const endAt = Date.now() + maxMs;
    const tick = () => {
      const left = Math.max(0, Math.ceil((endAt - Date.now()) / 1000));
      chatStore.setVoiceStatus(`🎤 ${ui().voiceListeningLeft(left)}`);
      if (left === 0) stopUtteranceCountdown();
    };
    tick();
    utteranceTimer = setInterval(tick, 250);
  }

  function clearBridgeFallbackTimer() {
    if (bridgeFallbackTimer) {
      clearTimeout(bridgeFallbackTimer);
      bridgeFallbackTimer = null;
    }
  }

  function stopBridgeThinking(message?: string) {
    clearBridgeFallbackTimer();
    if (!bridgeThinkingActive) return;
    bridgeThinkingActive = false;
    islandMode = 'idle';
    spiritPhase = 0;
    cancelPendingStatusSpeech();
    lastSpokenStatus = null;
    chatStore.clearThinkingSteps();
    characterState.toIdle();
    if (message) {
      chatStore.setError(message);
    }
  }

  function startBridgeThinking() {
    bridgeThinkingActive = true;
    clearBridgeFallbackTimer();
    enterThinkingVisuals();
    chatStore.clearThinkingSteps();
    chatStore.clearReasoning();
    chatStore.addThinkingStep(ui().thinkingStep);
    cancelPendingStatusSpeech();
    pendingStatusSpeech = setTimeout(() => speakStatus({ kind: 'thinking' }), 250);
    bridgeFallbackTimer = setTimeout(() => {
      stopBridgeThinking(ui().bridgeNoReply);
    }, 30000);
  }

  function enterThinkingVisuals() {
    islandMode = 'thinking';
    spiritPhase = Math.max(spiritPhase, 2);
    firstStreamDelta = false;
    characterState.toThinking();
  }

  // Mid-turn thinking / tool calls must not cut off speech that is still playing;
  // chat-audio-idle switches to thinking once the queue drains.
  function enterMidTurnThinking() {
    if (get(characterState) === 'speaking') {
      firstStreamDelta = false;
      return;
    }
    enterThinkingVisuals();
  }

  // Shows Hermes' own tool preview (e.g. the terminal command) so the user can see what it is doing.
  function toolStepLabel(toolName: string, preview: unknown): string {
    const text = typeof preview === 'string'
      ? preview.replace(/\s+/g, ' ').trim().replace(/(\.\.\.|…)$/, '')
      : '';
    if (!text) return ui().toolStep(toolName);
    return `🔧 ${toolName}: ${[...text].slice(0, 60).join('')}...`;
  }

  function finishThinkingVisualsForReply() {
    chatStore.finishThinkingPhase();
    if (get(characterState) === 'thinking') {
      characterState.toIdle();
      islandMode = 'idle';
      spiritPhase = 0;
    }
  }

  const DEBUG_UI_STATE = String(import.meta.env.VITE_PA_DEBUG_UI || '').toLowerCase() === 'true';
  function debugState(event: string, extra?: Record<string, unknown>) {
    if (!DEBUG_UI_STATE) return;
    const now = new Date().toISOString().slice(11, 23);
    console.debug(`[PA-UI][${now}] ${event}`, {
      islandMode,
      spiritPhase,
      firstStreamDelta,
      bridgeThinkingActive,
      characterState: get(characterState),
      chatStreaming: $chatStore.isStreaming,
      messageCount: $chatStore.messages.length,
      ...(extra || {}),
    });
  }

  // When typewriter finishes (isStreaming→false) with no audio, stop SPEAKING animation
  $: if (!$chatStore.isStreaming && $chatStore.messages.length > 0 && !lastSpeakingHadAudio) {
    const cs = get(characterState);
    if (cs === 'speaking') {
      characterState.transition('speaking', 'idle');
      spiritPhase = 0;
      lastSpeakingHadAudio = true;  // reset guard
    }
  }

  // Grow only up to the status panel's scroll cap; additional tool history scrolls inside it.
  const STATUS_BASE_H = 173;     // layout.ts CHAT_H minus the 15px the expanded avatar row dropped
  const STATUS_LINE_H = 17;      // 10.5 px font * 1.45 line-height ≈ 15 + 2 px gap
  const STATUS_BLOCK_PAD = 18;   // 6+6 content padding + 6 .status-row margin-top
  const STATUS_MAX_EXTRA_H = 94; // 88 px scroll area + 6 px row margin
  const STATUS_EXPANDED_W = 400; // 108 (AVATAR_W) + 12 (GAP) + 280 (CHAT_W)
  // The mouth no longer waits for the speaking state (status speech plays during thinking),
  // so no path that leaves the turn may leave it open.
  $: if ($characterState === 'idle' || $characterState === 'listening') mouthActive = false;
  // A new listen drops the previous reasoning; the user's last utterance stays on screen
  // (the next stt-result replaces it) until the idle wipe below.
  $: if ($characterState === 'listening') chatStore.clearReasoning();
  // Privacy: 5 min after PA goes idle, what both sides said leaves the screen.
  const IDLE_WIPE_MS = 5 * 60_000;
  let idleWipeTimer: ReturnType<typeof setTimeout> | null = null;
  $: scheduleIdleWipe($characterState === 'idle');
  function scheduleIdleWipe(idle: boolean) {
    if (idleWipeTimer) { clearTimeout(idleWipeTimer); idleWipeTimer = null; }
    if (idle) idleWipeTimer = setTimeout(() => { idleWipeTimer = null; chatStore.clear(); }, IDLE_WIPE_MS);
  }
  // Voice setup rows: header + phase, or header + an error detail that wraps
  // (~40 chars per line at the panel width).
  $: setupLines = $chatStore.voiceSetupState === 'installing'
    ? ($chatStore.voiceSetupPhase ? 2 : 1)
    : $chatStore.voiceSetupState === 'error'
      ? 1 + Math.ceil($chatStore.voiceSetupDetail.length / 40)
      : 0;
  $: statusLines = $chatStore.thinkingSteps.length + setupLines;
  $: extraStatusH = statusLines === 0
    ? 0
    : Math.min(STATUS_MAX_EXTRA_H, STATUS_BLOCK_PAD + statusLines * STATUS_LINE_H);
  // Measured: 0 while no STT text, else 6 px row padding + panel (content capped at 88 px).
  let sttRowH = 0;
  // Same as sttRowH, for the reasoning row below the status panel.
  $: reasoningVisible = $settingsStore.show_reasoning && $statusVisible && $chatStore.reasoningText.trim() !== '';
  let reasoningRowH = 0;
  $: if ($layoutStore.expanded && !$layoutStore.resizing) {
    const targetH = STATUS_BASE_H + sttRowH + extraStatusH + reasoningRowH;
    queueMicrotask(() => {
      appWindow?.setSize(new LogicalSize(STATUS_EXPANDED_W, targetH)).catch(() => {});
    });
  }

  async function openChatHistory() {
    if (isRemote) return; // a Mac window — not reachable from the phone
    try {
      await invoke('open_chat_history');
    } catch (e) {
      console.error('Failed to open chat history:', e);
    }
  }

  // ─── Accessibility guide ───
  let showAccessibilityGuide = false;

  // ─── Event listeners ───
  let unlisten: UnlistenFn[] = [];

  // ─── Status TTS ───
  let pendingStatusSpeech: ReturnType<typeof setTimeout> | null = null;
  let lastSpokenStatus: string | null = null;
  // Most-recent user-input language; status TTS uses this so spoken phrases
  // match the language the user is actually using.
  let currentInputLang: LangKey = 'zh';

  function cancelPendingStatusSpeech() {
    if (pendingStatusSpeech) { clearTimeout(pendingStatusSpeech); pendingStatusSpeech = null; }
  }

  // ─── Wake-word state (FEAT-C4) ───
  // Bumped by every disarm. An arm owns the epoch it started in; once the
  // epoch moves or the switch is off, its awaits resolve into a world where
  // the user already said "stop" — it must not start the mic or write status.
  let wakeEpoch = 0;
  let wakeArmInFlightEpoch: number | null = null;
  // The voiceStatus text the wake path last wrote, so wake can clear its own
  // stale error on recovery without wiping a conversation prompt.
  let wakeOwnedStatus: string | null = null;

  function setWakeStatus(text: string) {
    wakeOwnedStatus = text;
    chatStore.setVoiceStatus(text);
  }

  function clearWakeStatus() {
    if (wakeOwnedStatus !== null && get(chatStore).voiceStatus === wakeOwnedStatus) {
      chatStore.setVoiceStatus(null);
    }
    wakeOwnedStatus = null;
  }

  // stt-server starts on a background thread and is not ready at app mount
  // (venv check + Whisper model load + token file write). Until it answers on
  // :8651 the KWS session cannot be opened, so the first attempts fail with
  // "Voice service is not ready" or "Wake service: ... Connection refused".
  // Retry so wake comes up automatically once the server is healthy, without
  // forcing the user to toggle the switch.
  async function armWakeListenerIfEnabled() {
    const s = get(settingsStore);
    if (!s.wake_word_enabled) return;
    if (!appReady) return;
    const epoch = wakeEpoch;
    if (wakeArmInFlightEpoch === epoch) return;
    wakeArmInFlightEpoch = epoch;
    const stale = () => epoch !== wakeEpoch || !get(settingsStore).wake_word_enabled;
    const labels = convLabelsLang(s.ui_lang);
    try {
      // A missing wake phrase is a settled fact, not a race: the KWS session
      // would be rejected on every one of the retries below. Say so instead.
      if (!s.wake_phrase.trim()) {
        if (!conversationActive) setWakeStatus(labels.wakeNeedsPhrase);
        return;
      }
      const MAX_ATTEMPTS = 20;
      let modelConfirmed = false;
      for (let i = 0; i < MAX_ATTEMPTS; i++) {
        // "Can't check" and "checked, not ready" are different answers. Only
        // the latter is a config gap; a throw means stt-server isn't up yet,
        // which is exactly what the retry loop below exists for. Stop asking
        // once answered — the check costs a 5 s-timeout request per attempt.
        if (!modelConfirmed) {
          try {
            const model = await invoke<{ ready: boolean; error?: { code: string; params: Record<string, string> } | null }>('wake_model_status');
            if (stale()) return;
            if (!model.ready) {
              // An engine error (e.g. macOS too old) is not fixed by downloading the model.
              const reason = model.error
                ? labels.wakeStartFailed(wakeErrorMessage(s.ui_lang, JSON.stringify({ wake_error: model.error.code, params: model.error.params })))
                : labels.wakeNeedsModel;
              if (!conversationActive) setWakeStatus(reason);
              return;
            }
            modelConfirmed = true;
          } catch { /* not ready to answer — let the start attempt drive the retry */ }
          if (stale()) return;
        }
        try {
          await invoke('start_wake_word_listening', { threshold: s.wake_word_threshold, speakerName: s.last_enrolled_speaker || 'Me' });
          if (stale()) {
            // The start landed after the user turned wake off: undo it. If the
            // switch is back on, a newer arm owns the listener — leave it.
            if (!get(settingsStore).wake_word_enabled) {
              await invoke('stop_wake_word_listening').catch((err) => console.warn('[wake] late stop failed', err));
            }
            return;
          }
          if (!conversationActive) {
            chatStore.setVoiceStatus(null);
            wakeOwnedStatus = null;
            if (islandMode === 'idle') islandMode = 'waiting_for_wake';
          }
          return;
        } catch (e) {
          if (stale()) return;
          const msg = String(e ?? '');
          // Idempotent ignore: "already active" races on conversation-ended.
          // The backend is listening, so the indicator must say so.
          if (msg.includes('already active')) {
            if (!conversationActive && islandMode === 'idle') islandMode = 'waiting_for_wake';
            return;
          }
          // Everything else is retried. The two settled-config answers (no
          // phrase / model not ready) already returned above, so a failure
          // here is almost always stt-server still coming up or capture still
          // held by the previous owner. Matching on error text is what rotted
          // when the wake transport changed — retry by default instead.
          if (i === MAX_ATTEMPTS - 1) {
            console.warn('[wake] arm gave up after retries:', msg);
            if (!conversationActive) setWakeStatus(labels.wakeStartFailed(wakeErrorMessage(s.ui_lang, msg)));
            return;
          }
          await new Promise((r) => setTimeout(r, 500));
          if (stale()) return;
        }
      }
    } finally {
      if (wakeArmInFlightEpoch === epoch) wakeArmInFlightEpoch = null;
    }
  }

  async function disarmWakeListener() {
    const epoch = ++wakeEpoch;
    if (!conversationActive) clearWakeStatus();
    try {
      await invoke('stop_wake_word_listening');
    } catch (e) {
      console.warn('[wake] disarm failed', e);
    }
    // A slow stop reply must not dim a listener the user already re-enabled.
    // Re-enabling reuses this epoch, so the switch itself is checked too.
    if (epoch !== wakeEpoch || get(settingsStore).wake_word_enabled || conversationActive) return;
    if (islandMode === 'waiting_for_wake') islandMode = 'idle';
  }


  // ─── Break / interrupt current turn ───
  let showBreakConfirm = false;
  let pendingBreakAction: (() => void) | null = null;

  function isTurnActive(): boolean {
    const s = get(chatStore);
    return s.isStreaming || s.thinkingSteps.length > 0 || bridgeThinkingActive;
  }

  function requestNewTurn(action: () => void) {
    if (!isTurnActive()) { action(); return; }
    const s = get(settingsStore);
    if (s.continuous_conversation && s.skip_interrupt_confirmation) {
      // Skip confirm popup; immediately break and run action.
      confirmBreakSilently(action);
      return;
    }
    pendingBreakAction = action;
    showBreakConfirm = true;
  }

  async function confirmBreakSilently(action: () => void) {
    cancelPendingStatusSpeech();
    lastSpokenStatus = null;
    try { await invoke('discard_pending_turn'); } catch (e) { console.error(e); }
    onTurnEnd();
    chatStore.endStream();
    chatStore.clearThinkingSteps();
    bridgeThinkingActive = false;
    clearBridgeFallbackTimer();
    islandMode = 'idle';
    spiritPhase = 0;
    characterState.toIdle();
    action();
  }

  async function confirmBreak() {
    showBreakConfirm = false;
    cancelPendingStatusSpeech();
    lastSpokenStatus = null;
    try { await invoke('discard_pending_turn'); } catch (e) { console.error(e); }
    onTurnEnd();
    chatStore.endStream();
    chatStore.clearThinkingSteps();
    bridgeThinkingActive = false;
    clearBridgeFallbackTimer();
    islandMode = 'idle';
    spiritPhase = 0;
    characterState.toIdle();
    const action = pendingBreakAction;
    pendingBreakAction = null;
    action?.();
  }

  async function cancelBreak() {
    showBreakConfirm = false;
    pendingBreakAction = null;
    // The hotkey thread already flipped is_active=true before the popup showed,
    // so reset it here — otherwise the next press is interpreted as "stop".
    try { await invoke('reset_hotkey_active_state'); } catch (e) { console.error(e); }
  }

  function autoCloseBreakConfirm() {
    if (showBreakConfirm) cancelBreak();
  }

  // Resolve which language status TTS should use this turn.
  // Forced language wins; otherwise fall back to whatever the user just typed/said.
  function getStatusLang(): LangKey {
    const s = get(settingsStore);
    if (s.fixed_lang === 'primary' && s.tts_primary_voice) return langFromVoice(s.tts_primary_voice);
    if (s.fixed_lang === 'aux1' && s.tts_aux1_voice) return langFromVoice(s.tts_aux1_voice);
    if (s.fixed_lang === 'aux2' && s.tts_aux2_voice) return langFromVoice(s.tts_aux2_voice);
    return currentInputLang;
  }

  // Pick a configured voice that matches the target language; undefined → backend auto-picks.
  function pickVoiceForLang(lang: LangKey): string | undefined {
    const s = get(settingsStore);
    for (const v of [s.tts_primary_voice, s.tts_aux1_voice, s.tts_aux2_voice]) {
      if (v && langFromVoice(v) === lang) return v;
    }
    return undefined;
  }

  type StatusKind = { kind: 'thinking' } | { kind: 'querying'; name: string } | { kind: 'executing' } | { kind: 'compacting' } | { kind: 'stillWorking'; min: number };
  function speakStatus(kind: StatusKind) {
    cancelPendingStatusSpeech();
    const s = get(settingsStore);
    if (!s.tts_enabled) return;
    const lang = getStatusLang();
    const p = STATUS_PHRASES[lang] ?? STATUS_PHRASES.zh;
    const text = kind.kind === 'thinking' ? p.thinking
               : kind.kind === 'executing' ? p.executing
               : kind.kind === 'compacting' ? p.compacting
               : kind.kind === 'stillWorking' ? p.stillWorking(kind.min)
               : p.querying(kind.name);
    if (!text || text === lastSpokenStatus) return;
    lastSpokenStatus = text;
    invoke("speak_status", {
      text,
      overrideVoice: pickVoiceForLang(lang),
      ttsFormat: s.tts_format,
      ttsPrimaryVoice: s.tts_primary_voice,
      ttsAux1Voice: s.tts_aux1_voice,
      ttsAux2Voice: s.tts_aux2_voice,
      ttsEnabled: s.tts_enabled,
    }).catch(console.error);
  }

  async function setupListeners() {
    unlisten = await Promise.all([
      listen('chat-thinking-start', () => {
        compactingThisTurn = false;
        startTurnProgress();
        enterThinkingVisuals();
        chatStore.clearThinkingSteps();
        chatStore.clearReasoning();
        chatStore.addThinkingStep(ui().thinkingStep);
        cancelPendingStatusSpeech();
        pendingStatusSpeech = setTimeout(() => speakStatus({ kind: 'thinking' }), 250);
        debugState('chat-thinking-start');
      }),
      listen<{ emotion: string; total_chars: number; has_audio: boolean }>('chat-speaking-start', (e) => {
        cancelPendingStatusSpeech();
        debugState('chat-speaking-start', e.payload as unknown as Record<string, unknown>);
        lastSpeakingHadAudio = e.payload.has_audio;
        avatarEmotion = e.payload.emotion;
        if (!$chatStore.isStreaming) {
          chatStore.startStream();
        }
        chatStore.startTypewriter(e.payload.emotion);
        if (!e.payload.has_audio && !$layoutStore.expanded) {
          layoutStore.toggle();
        }
      }),
      listen<boolean | undefined>('chat-audio-playing', (e) => {
        if (interruptedReply) return;
        lastSoundAt = Date.now();
        cancelPendingStatusSpeech();
        lastSpokenStatus = null;
        debugState('chat-audio-playing');
        islandMode = 'speaking';
        characterState.toSpeaking();
        chatStore.finishThinkingPhase();
        spiritPhase = 3;
        // Payload carries has_audio: animate the mouth only for real audio, not the text-only fallback.
        if (e.payload === true) {
          if (mouthLingerTimer) { clearTimeout(mouthLingerTimer); mouthLingerTimer = null; }
          mouthActive = true;
        } else {
          mouthActive = false;
        }
        // Arm barge-in only once audio is actually playing. chat-speaking-start
        // fires before the LLM request, so arming there burns the 600ms warmup
        // during thinking and lets ambient speech kill a reply that never played.
        if (conversationActive && lastSpeakingHadAudio) {
          invoke('notify_conversation_tts_started').catch(console.error);
        }
      }),
      listen('chat-status-audio-playing', () => {
        if (interruptedReply) return;
        lastSoundAt = Date.now();
        // Status speech plays during thinking: open the mouth only, leave turn state alone.
        if (mouthLingerTimer) { clearTimeout(mouthLingerTimer); mouthLingerTimer = null; }
        mouthActive = true;
      }),
      listen('chat-audio-sentence-end', () => {
        if (interruptedReply) return;
        lastSoundAt = Date.now();
        // Sentence finished; next sentence's TTS may still be generating. Close the
        // mouth after a short linger so brief gaps look natural but long ones don't flap.
        if (mouthLingerTimer) clearTimeout(mouthLingerTimer);
        mouthLingerTimer = setTimeout(() => { mouthActive = false; }, 300);
      }),
      listen<{ delta: string }>('chat-stream', (e) => {
        if (interruptedReply) return;
        cancelPendingStatusSpeech();
        if (!firstStreamDelta) debugState('chat-stream:first-delta', { deltaPreview: e.payload.delta.slice(0, 40) });
        if (!firstStreamDelta) {
          finishThinkingVisualsForReply();
        }
        chatStore.appendDelta(e.payload.delta);
        if (!firstStreamDelta) {
          firstStreamDelta = true;
          spiritPhase = Math.max(spiritPhase, 2);
        }
      }),
      listen('chat-stream-end', () => {
        if (interruptedReply) return;
        cancelPendingStatusSpeech();
        lastSpokenStatus = null;
        debugState('chat-stream-end');
        islandMode = 'idle';
        chatStore.endStream();
        if (!lastSpeakingHadAudio) {
          chatStore.clearThinkingSteps();
          onTurnEnd();
        } else {
          // An empty reply gets no chat-audio-done; drop 🤔 so it can't pin the turn active.
          chatStore.finishThinkingPhase();
        }
        // If audio is expected, let chat-audio-playing / chat-audio-done drive the transition.
        if (!lastSpeakingHadAudio && get(characterState) !== 'speaking') {
          characterState.toIdle();
          spiritPhase = 0;
        }
        autoCloseBreakConfirm();
      }),
      listen<number>('chat-audio-done', (e) => {
        settleSubagents();
        onTurnEnd();
        avatarEmotion = null;
        mouthActive = false;
        if (mouthLingerTimer) { clearTimeout(mouthLingerTimer); mouthLingerTimer = null; }
        if (interruptedReply) return;
        debugState('chat-audio-done');
        chatStore.endStream();
        chatStore.finishTypewriterNow();
        chatStore.clearThinkingSteps();
        if (conversationActive) {
          // Hand control back to the conversation worker; it drives characterState via
          // conversation-state events. Skip the toIdle transition here.
          invoke('notify_conversation_tts_done', { generation: e.payload }).catch(console.error);
          spiritPhase = 0;
        } else {
          // chat-audio-idle may have moved speaking → thinking just before the turn ended.
          if (get(characterState) === 'thinking') characterState.toIdle();
          else characterState.transition('speaking', 'idle');
          spiritPhase = 0;
          islandMode = 'idle';
          armWakeListenerIfEnabled();
        }
        autoCloseBreakConfirm();
      }),
      // Everything queued has played but the turn is still running (tools / next part).
      listen<number>('chat-audio-idle', () => {
        if (interruptedReply) return;
        mouthActive = false;
        if (mouthLingerTimer) { clearTimeout(mouthLingerTimer); mouthLingerTimer = null; }
        debugState('chat-audio-idle');
        if (get(characterState) === 'speaking') {
          characterState.toThinking();
          islandMode = 'thinking';
          spiritPhase = 2;
        }
      }),

      // Hermes compaction status: announce once per turn; heartbeats repeat `true`.
      listen<boolean>('chat-compacting', (e) => {
        if (interruptedReply) return;
        debugState('chat-compacting', { active: e.payload });
        if (e.payload) {
          if (compactingThisTurn) return;
          compactingThisTurn = true;
          compactingStep = ui().compactingStep;
          chatStore.addThinkingStep(compactingStep);
          speakStatus({ kind: 'compacting' });
        } else {
          compactingThisTurn = false;
          chatStore.removeThinkingStep(compactingStep);
        }
      }),

      // LLM intermediate thinking/reasoning updates (appended to ReasoningPanel)
      listen<string>('chat-thinking', (e) => {
        enterMidTurnThinking();
        chatStore.appendReasoning(e.payload);
      }),

      // Tool call start notification
      listen<string>('chat-tool-call', (e) => {
        onTurnStep();
        enterMidTurnThinking();
        chatStore.endReasoningSegment();
        cancelPendingStatusSpeech();
        try {
          const payload = JSON.parse(e.payload);
          // Clean up tool name: strip common prefixes
          let toolName = payload.name
            .replace(/^mcp_tradingview_/, '')
            .replace(/^mcp_/, '')
            .replace(/_/g, ' ')
            .trim();
          chatStore.addThinkingStep(toolStepLabel(toolName, payload.preview));
          if (toolName) speakStatus({ kind: 'querying', name: toolName });
        } catch {
          chatStore.addThinkingStep(ui().executingStep);
          speakStatus({ kind: 'executing' });
        }
      }),
      listen<string>('chat-stream-error', (e) => {
        settleSubagents();
        onTurnEnd();
        cancelPendingStatusSpeech();
        lastSpokenStatus = null;
        debugState('chat-stream-error', { error: e.payload });
        islandMode = 'idle';
        chatStore.setError(e.payload);
        characterState.toIdle();
        spiritPhase = 0;
        autoCloseBreakConfirm();
      }),

      listen('bridge-thinking-start', () => {
        debugState('bridge-thinking-start');
        startBridgeThinking();
      }),
      listen<{ count: number }>('background-subagents', (e) => {
        onBackgroundSubagents(e.payload.count);
      }),
      listen<{ count: number }>('subagent-delivered', (e) => {
        debugState('subagent-delivered', { count: e.payload.count });
        onSubagentDelivered();
      }),
      listen('conv-speech-detected', () => {
        lastUserSpeechAt = Date.now();
        onSpeechDetected();
      }),
      listen('bridge-push-received', () => {
        debugState('bridge-push-received');
        // Full cleanup: clear timer + all UI state (same as stopBridgeThinking but silent)
        clearBridgeFallbackTimer();
        if (!bridgeThinkingActive) return;
        bridgeThinkingActive = false;
        islandMode = 'idle';
        spiritPhase = 0;
        cancelPendingStatusSpeech();
        lastSpokenStatus = null;
        chatStore.clearThinkingSteps();
        characterState.toIdle();
      }),

      // Bridge-mode intermediate events (reasoning + tool calls from Hermes via bridge)
      listen<string>("bridge-thinking", (e) => {
        enterMidTurnThinking();
        // Without bridge-thinking-start (show_thinking=false) the panel was never cleared.
        if (bridgeThinkingActive) chatStore.appendReasoning(e.payload);
      }),
      listen<string>("bridge-tool-call", (e) => {
        enterMidTurnThinking();
        chatStore.endReasoningSegment();
        cancelPendingStatusSpeech();
        try {
          const payload = JSON.parse(e.payload);
          let toolName = payload.name
            .replace(/^mcp_tradingview_/, "")
            .replace(/^mcp_/, "")
            .replace(/_/g, " ")
            .trim();
          chatStore.addThinkingStep(toolStepLabel(toolName, payload.preview));
          if (toolName) speakStatus({ kind: 'querying', name: toolName });
        } catch {
          chatStore.addThinkingStep(ui().executingStep);
          speakStatus({ kind: 'executing' });
        }
      }),
      listen('bridge-turn-finished', () => {
        debugState('bridge-turn-finished');
        if (bridgeThinkingActive) {
          stopBridgeThinking(ui().bridgeNoReply);
        }
        autoCloseBreakConfirm();
      }),
      listen<string>('bridge-turn-error', (e) => {
        debugState('bridge-turn-error', { error: e.payload });
        stopBridgeThinking(ui().bridgeFailed(e.payload));
        autoCloseBreakConfirm();
      }),

      listen('fn-key-down', () => {
        debugState('fn-key-down');
        const cfg = get(settingsStore);
        const setupState = get(chatStore).voiceSetupState;
        if (setupState === 'installing' || setupState === 'error') {
          chatStore.setError(ui().voiceSetupNotReady);
          return;
        }
        if (cfg.continuous_conversation) {
          toggleContinuousConversation();
          return;
        }
        requestNewTurn(() => {
          playPromptSound();
          islandMode = 'recording';
          spiritPhase = 0;
          firstStreamDelta = false;
          characterState.toListening();
          chatStore.clear({ keepTranscript: true });
          conversationActive = true;
          invoke('start_continuous_conversation', {
            silenceTimeoutSecs: cfg.silence_timeout_secs,
            pauseToleranceMs: cfg.pause_tolerance_ms,
            speechRmsThreshold: cfg.speech_rms_threshold,
            bargeInRmsThreshold: cfg.barge_in_rms_threshold,
        wakeWordThreshold: cfg.wake_word_threshold,
            bargeInEnabled: cfg.barge_in_enabled,
            singleShot: true,
          }).catch((e) => {
            console.error('[single-shot] start failed', e);
            conversationActive = false;
            characterState.toIdle();
            islandMode = 'idle';
            chatStore.setError(ui().recordStartFailed(String(e)));
          });
        });
      }),
      listen('fn-key-up', () => {
        debugState('fn-key-up');
        if (get(settingsStore).continuous_conversation) {
          // Continuous mode: every press is a toggle, whichever event it emits.
          toggleContinuousConversation();
          return;
        }
        // Single-shot mode: stop conversation worker and reset state immediately.
        // The conv worker may have already exited (single_shot break), but
        // conversationActive must be cleared here so chat-audio-done won't
        // call notify_conversation_tts_done on a dead worker.
        conversationActive = false;
        islandMode = 'thinking';
        spiritPhase = 1;
        characterState.toThinking();
        if (audioLevelTimer) { clearInterval(audioLevelTimer); audioLevelTimer = null; }
        invoke('stop_continuous_conversation').then(() => {
          armWakeListenerIfEnabled();
        }).catch((e) => {
          console.warn('[stop_voice_recording]', e);
          islandMode = 'idle';
          spiritPhase = 0;
          characterState.toIdle();
          chatStore.setError(ui().recordStopFailed(String(e)));
        });
      }),
      listen('voice-cancel', () => {
        debugState('voice-cancel');
        islandMode = 'idle';
        spiritPhase = 0;
        mouthActive = false;
        if (mouthLingerTimer) { clearTimeout(mouthLingerTimer); mouthLingerTimer = null; }
        characterState.toIdle();
        chatStore.clearThinkingSteps();
        chatStore.setVoiceStatus(null);
        if (audioLevelTimer) { clearInterval(audioLevelTimer); audioLevelTimer = null; }
        invoke('cancel_voice_recording').catch(console.error);
      }),
      listen<{ text: string; language: string }>('stt-result', (e) => {
        debugState('stt-result', { language: e.payload.language, len: e.payload.text.length });
        islandMode = 'thinking';
        if (e.payload.text.trim()) {
          chatStore.setSttText(e.payload.text.trim());
          handleSendMessage(e.payload.text, e.payload.language);
        } else if (conversationActive) {
          // Empty result in continuous mode: worker stays Listening, just ignore.
          islandMode = 'recording';
        } else {
          spiritPhase = 0;
          characterState.toIdle();
          chatStore.setError(ui().sttEmpty);
          if (audioLevelTimer) { clearInterval(audioLevelTimer); audioLevelTimer = null; }
        }
      }),
      listen<{ error: string }>('stt-error', (e) => {
        debugState('stt-error', { error: e.payload.error });
        islandMode = 'idle';
        spiritPhase = 0;
        console.warn('[STT]', e.payload.error);
        chatStore.setSttText(null);
        chatStore.setError(ui().sttFailed(e.payload.error));
        characterState.toIdle();
        if (audioLevelTimer) { clearInterval(audioLevelTimer); audioLevelTimer = null; }
      }),

      // ─── Continuous conversation events ───
      listen<string>('conversation-state', (e) => {
        const s = e.payload as 'listening' | 'transcribing' | 'speaking';
        debugState('conversation-state', { state: s });
        stopUtteranceCountdown();
        if (!conversationActive) return;
        if (s === 'listening') {
          chatStore.setVoiceStatus(voiceListeningText());
          characterState.toListening();
          islandMode = 'recording';
          spiritPhase = 0;
        } else if (s === 'transcribing') {
          interruptedReply = false;
          chatStore.setVoiceStatus(null);
          characterState.toThinking();
          islandMode = 'thinking';
          spiritPhase = 1;
        } else if (s === 'speaking') {
          // Transition to speaking visuals is driven by chat-audio-playing, not by
          // backend Speaking state — the backend flips to Speaking right after the STT
          // result returns (before TTS actually plays), which would otherwise skip the
          // thinking animation. Only clear the voice-status row here.
          chatStore.setVoiceStatus(null);
        }
      }),
      listen<number>('conv-utterance-start', (e) => {
        if (conversationActive) startUtteranceCountdown(e.payload);
      }),
      listen('conversation-ended', () => {
        debugState('conversation-ended');
        stopUtteranceCountdown();
        conversationActive = false;
        ++conversationCueEpoch;
        promptAudio?.pause();
        chatStore.setVoiceStatus(null);
        // In single-shot mode, the LLM pipeline is still running (thinking → TTS).
        // Don't clobber islandMode — chat-audio-done will clean up and re-arm wake.
        if (!get(settingsStore).continuous_conversation && islandMode === 'thinking') {
          return;
        }
        islandMode = 'idle';
        spiritPhase = 0;
        characterState.toIdle();
        armWakeListenerIfEnabled();
      }),

      // ─── Wake-word linkage (FEAT-C4) ───
      // Rust emits fn-key-down directly on wake match, so all hotkey logic
      // (single-shot / continuous / owner transitions) is reused automatically.
      // This listener is kept for debug logging only.
      listen<{ score: number }>('wake-word-detected', (e) => {
        debugState('wake-word-detected', { score: e.payload.score });
      }),
      // The indicator must follow the backend, not the last thing this window
      // asked for: the settings window saves wake fields by having Rust stop
      // and restart the listener on its own (commands/config.rs), and the
      // worker can also die on its own. Both only reach us as these events.
      listen('wake-listener-started', () => {
        if (conversationActive) return;
        // A backend-side restart (settings save) is a recovery this window
        // never asked for — drop wake's own stale "not ready / failed" text.
        clearWakeStatus();
        if (islandMode === 'idle') islandMode = 'waiting_for_wake';
      }),
      listen('wake-listener-stopped', () => {
        if (islandMode === 'waiting_for_wake' || islandMode === 'verifying_speaker') islandMode = 'idle';
      }),
      listen<{ error: string }>('wake-listener-error', (e) => {
        console.warn('[wake] listener error:', e.payload.error);
        // The worker is gone on this path and emits no 'stopped' — turn the
        // light off here or it keeps breathing over a dead listener.
        if (islandMode === 'waiting_for_wake' || islandMode === 'verifying_speaker') islandMode = 'idle';
        if (!conversationActive) {
          const lang = get(settingsStore).ui_lang;
          setWakeStatus(convLabelsLang(lang).wakeStartFailed(wakeErrorMessage(lang, e.payload.error)));
        }
      }),
      // Wake check in-progress: dot 3 turns red while /wake/check HTTP call is running
      listen('wake-checking', () => {
        if (islandMode === 'waiting_for_wake') islandMode = 'verifying_speaker';
      }),
      listen('wake-check-done', () => {
        if (islandMode === 'verifying_speaker') islandMode = 'waiting_for_wake';
      }),
      listen<number>('conversation-ready-prompt', async (e) => {
        if (!conversationActive) return;
        const epoch = ++conversationCueEpoch;
        try {
          // Explicit remote stop completes (or visibly fails) before accepting a
          // new command. Local generations/sink were already stopped in Rust.
          // A failed remote cancel is shown by the backend (computer-control-error)
          // and must not end the conversation: the user already stopped PA locally.
          if (interruptedReply) {
            try { await invoke('discard_pending_turn'); } catch (error) { console.error('[conversation] discard failed', error); }
          }
          if (!conversationActive || epoch !== conversationCueEpoch) return;
          let acknowledged = false;
          await playReadyCue(async (readyDelayMs) => {
            if (!conversationActive || epoch !== conversationCueEpoch) return;
            await invoke('acknowledge_conversation_ready', {
              id: e.payload,
              played: true,
              readyDelayMs,
            });
            acknowledged = true;
          });
          if (!acknowledged || !conversationActive || epoch !== conversationCueEpoch) return;
        } catch (error) {
          console.error('[conversation] readiness failed', error);
          await invoke('acknowledge_conversation_ready', { id: e.payload, played: false });
        }
      }),
      listen('conversation-barge-in', () => {
        debugState('conversation-barge-in');
        interruptedReply = true;
        onTurnEnd();
        avatarEmotion = null;
        // sentence-end is ignored while interrupted, so close the mouth here.
        mouthActive = false;
        if (mouthLingerTimer) { clearTimeout(mouthLingerTimer); mouthLingerTimer = null; }
        cancelPendingStatusSpeech();
        // TTS was cut; kill typewriter immediately so text stops mid-sentence.
        chatStore.abortTypewriter();
        chatStore.clearThinkingSteps();
        chatStore.setVoiceStatus(null);
        spiritPhase = 0;
      }),

      // ─── First-launch PA venv bootstrap (~/.pocket-agent/venv) ───
      // The status panel only renders in the expanded layout; open it so a
      // first-run install or a voice failure is visible.
      listen<{ seq: number }>('venv-setup-ready', (e) => {
        applySetup({ seq: e.payload.seq, state: 'ready', phase: '', detail: '' });
      }),
      listen<{ seq: number }>('venv-setup-started', (e) => {
        applySetup({ seq: e.payload.seq, state: 'installing', phase: '', detail: '' });
      }),
      listen<{ seq: number; phase: string; detail: string }>('venv-setup-progress', (e) => {
        applySetup({ seq: e.payload.seq, state: 'installing', phase: e.payload.phase, detail: e.payload.detail ?? '' });
      }),
      listen<{ seq: number }>('venv-setup-done', (e) => {
        applySetup({ seq: e.payload.seq, state: 'ready', phase: '', detail: '' });
      }),
      listen<{ seq: number; phase: string; message: string }>('venv-setup-error', (e) => {
        applySetup({ seq: e.payload.seq, state: 'error', phase: e.payload.phase, detail: e.payload.message ?? '' });
      }),
      // stt-server after setup: slow first start (model download), up, or exited.
      listen<{ seq: number; state: 'starting' | 'ready' | 'failed'; message: string }>('voice-service-status', (e) => {
        const { seq, state, message } = e.payload;
        if (state === 'starting') {
          applySetup({ seq, state: 'installing', phase: 'starting-service', detail: '' });
        } else if (state === 'failed') {
          applySetup({ seq, state: 'error', phase: 'voice-service', detail: message ?? '' });
        } else {
          applySetup({ seq, state: 'ready', phase: '', detail: '' });
        }
      }),

      listen('accessibility-permission-required', () => {
        showAccessibilityGuide = true;
      }),
      listen('settings-changed', () => {
        settingsStore.load();
        void refreshMeshCustom();
        void refreshComputerStatus();
      }),
      listen('tray-open-history', () => {
        openChatHistory();
      }),

      // API push: external message pushed to PA (e.g. from Hermes cron)
      // Only call speak_text — text display is handled by the speak_text
      // Rust side which emits chat-speaking-start (typewriter) + chat-stream (delta).
      listen<{ text: string; emotion: string; voice: string | null }>("api-push", (e) => {
        debugState('api-push', { emotion: e.payload.emotion, hasVoice: !!e.payload.voice, len: e.payload.text.length });
        const { text, emotion, voice } = e.payload;
        if (!text.trim()) return;
        avatarEmotion = emotion;
        currentInputLang = voice ? langFromVoice(voice) : detectLang(text);
        clearBridgeFallbackTimer();
        bridgeThinkingActive = false;
        spiritPhase = 3;
        firstStreamDelta = false;
        invoke("speak_text", {
          text,
          emotion,
          overrideVoice: voice || undefined,
          ttsFormat: get(settingsStore).tts_format,
          ttsPrimaryVoice: get(settingsStore).tts_primary_voice,
          ttsAux1Voice: get(settingsStore).tts_aux1_voice,
          ttsAux2Voice: get(settingsStore).tts_aux2_voice,
          ttsEnabled: get(settingsStore).tts_enabled,
        }).catch(console.error);
      }),
    ]);
  }

  // ─── Save window position on drag + on close ───
  let posDragTimer: ReturnType<typeof setTimeout> | null = null;

  async function saveCurrentPosition() {
    if (!appWindow) return;
    let pos, scale;
    try {
      pos = await appWindow.outerPosition();
      scale = await appWindow.scaleFactor();
    } catch { return; }
    if (scale <= 0) return;
    const layout = get(layoutStore);
    let avatarX = pos.x / scale;
    if (layout.expanded && layout.avatarSide === 'right') {
      avatarX = pos.x / scale + (layoutStore.EXPANDED_W - layoutStore.AVATAR_W);
    }
    try {
      await invoke('save_window_position', {
        x: Math.round(avatarX),
        y: Math.round(pos.y / scale),
      });
    } catch {}
  }

  // ─── Listen for window drag + save on close ───
  async function setupWindowPositionSave() {
    if (!appWindow) return;
    // Debounced save on window move (fires during drag)
    const unlistenMove = await appWindow.onMoved(() => {
      if (posDragTimer) clearTimeout(posDragTimer);
      posDragTimer = setTimeout(() => saveCurrentPosition(), 500);
    });
    unlisten.push(unlistenMove);

    // Final save on close
    await appWindow.onCloseRequested(async () => {
      if (posDragTimer) clearTimeout(posDragTimer);
      await saveCurrentPosition();
    });
  }

  // ─── Restore window position on mount ───
  async function restoreWindowPosition() {
    const settings = get(settingsStore);
    if (appWindow && settings.window_x !== null && settings.window_y !== null) {
      try {
        await appWindow.setPosition(new LogicalPosition(settings.window_x, settings.window_y));
      } catch (e) { console.warn('[POS] restore failed:', e); }
    }
  }

  // Track wake_word_enabled across settings changes so a settings-window save
  // updates the main PA runtime without requiring a restart.
  let prevWakeEnabled = false;
  let unsubSettings: (() => void) | null = null;
  // Set on app-ready. Before it, :8651 may still be a server left by an
  // earlier PA that is about to be replaced: a listener opened there dies with
  // it, so arming waits and app-ready arms instead.
  let appReady = false;
  // Own handle: setupListeners() replaces the `unlisten` array.
  let unlistenAppReady: UnlistenFn | null = null;

  onMount(async () => {
// 启动音效 + 窗口显示：后端所有服务就绪后才显示窗口并播放声效
    const playStartSound = async () => {
      console.log("[app] all services ready, showing window + playing start sound");
      try { await appWindow?.show(); } catch (e) { console.warn("[app] show failed:", e); }
      // The phone page mounts while Android is switching to communication mode and recalibrating
      // the speaker; sound played in that first second or so is swallowed (Pixel 2), so wait it out.
      if (isRemote) await new Promise((resolve) => setTimeout(resolve, 1500));
      try {
        const audio = new Audio("app_start.mp3");
        audio.volume = 0.3;
        await audio.play();
      } catch (e) {
        console.warn("[app] start sound error:", e);
      }
    };
    // 先查状态：如果后端已经 ready，直接播放；否则监听事件
    const onAppReady = (arm: boolean) => {
      if (appReady) return;
      appReady = true;
      playStartSound();
      // Wake waits for this (see appReady). The arm at the end of onMount
      // covers readiness found during mount, once settings are loaded.
      if (arm) armWakeListenerIfEnabled();
    };
    if (await invoke<boolean>('is_app_ready')) {
      onAppReady(false);
    } else {
      // app-ready is emitted once: subscribe first, then ask again, so an
      // event fired before the subscription existed is not lost.
      try {
        unlistenAppReady = await listen('app-ready', () => onAppReady(true));
      } catch (e) {
        console.error(e);
      }
      if (await invoke<boolean>('is_app_ready')) onAppReady(false);
    }
    // Phone attached or left: Rust stopped wake on the old source; listen on the new one.
    listen('audio-source-changed', () => armWakeListenerIfEnabled()).catch(console.error);

    const settingsLoaded = await settingsStore.load();
    void refreshMeshCustom();
    if (!settingsLoaded) {
      chatStore.setError('Settings database is unavailable. Pocket Agent is using safe defaults.');
    }
    // Apply double-click mode setting to hotkey listener
    const s = $settingsStore;
    if (s.double_click_to_record) {
      await invoke('set_double_click_mode', { enabled: true });
    }
    await restoreWindowPosition();
    await setupListeners();
    // Setup events sent before the listeners existed are lost: read the latest state.
    await invoke<SetupSnapshot>('voice_setup_status').then(applySetup).catch(console.error);
    await setupWindowPositionSave();
    prevWakeEnabled = s.wake_word_enabled;
    unsubSettings = settingsStore.subscribe((cur) => {
      if (cur.wake_word_enabled === prevWakeEnabled) return;
      prevWakeEnabled = cur.wake_word_enabled;
      if (cur.wake_word_enabled) {
        armWakeListenerIfEnabled();
      } else {
        disarmWakeListener();
      }
    });
    await armWakeListenerIfEnabled();
  });

  onDestroy(() => {
    unlistenAppReady?.();
    stopUtteranceCountdown();
    if (idleWipeTimer) clearTimeout(idleWipeTimer);
    unlisten.forEach((fn) => fn());
    if (audioLevelTimer) clearInterval(audioLevelTimer);
    clearBridgeFallbackTimer();
    onTurnEnd();
    cancelPendingReport();
    if (unsubSettings) unsubSettings();
    if (conversationActive) {
      invoke('stop_continuous_conversation').catch(() => {});
    }
  });
</script>

<!-- svelte-ignore a11y-no-noninteractive-element-interactions -->
<main
  class="app-root"
  class:remote={isRemote}
  class:expanded={$layoutStore.expanded}
  class:avatar-right={$layoutStore.avatarSide === 'right'}
  role="application"
  aria-label="Pocket Agent"
>
  {#if isRemote}
  <MobileLayout
    {islandMode}
    {audioLevel}
    {reasoningVisible}
    avatar={{
      avatarImage,
      mediaSkins,
      emotion: avatarEmotion,
      interrupted: interruptedReply,
      mouthActive,
      meshEnabled: $settingsStore.mesh_avatar_enabled,
      meshExpressions: $settingsStore.mesh_avatar_expressions,
      meshEmotions: $settingsStore.mesh_avatar_emotions,
      meshCustom,
      bgColors: $settingsStore.avatar_bg_colors,
    }}
  />
  {:else}
  <div class="main-row">
    <!-- Chat panel on LEFT (when avatar is on the right side of screen) -->
    {#if $layoutStore.expanded && $layoutStore.avatarSide === 'right'}
      <ChatPanel
        side="left"
        onCollapse={() => layoutStore.toggle()}
      />
      <div class="gap"></div>
    {/if}

    <!-- Avatar icon (always visible, handles drag) -->
    <!-- svelte-ignore a11y-no-static-element-interactions -->
    <div
      class="avatar-zone"
      on:mousedown={handleAvatarDragStart}
    >
      <AvatarIcon
        {avatarImage}
        spiritPhase={spiritPhase}
        mediaSkins={mediaSkins}
        emotion={avatarEmotion}
        interrupted={interruptedReply}
        mouthActive={mouthActive}
        meshEnabled={$settingsStore.mesh_avatar_enabled}
        meshScale={$settingsStore.mesh_avatar_scale}
        meshOffsetX={$settingsStore.mesh_avatar_offset_x}
        meshOffsetY={$settingsStore.mesh_avatar_offset_y}
        meshExpressions={$settingsStore.mesh_avatar_expressions}
        meshEmotions={$settingsStore.mesh_avatar_emotions}
        bgColors={$settingsStore.avatar_bg_colors}
        {meshCustom}
        on:expand={() => layoutStore.toggle()}
        on:contextmenu={() => { if (!isRemote) invoke('open_settings_window'); }}
      />
      <DynamicIsland mode={islandMode} audioLevel={audioLevel} />
    </div>

    <!-- Chat panel on RIGHT (default, when avatar is on the left side of screen) -->
    {#if $layoutStore.expanded && $layoutStore.avatarSide === 'left'}
      <div class="gap"></div>
      <ChatPanel
        side="right"
        onCollapse={() => layoutStore.toggle()}
      />
    {/if}
  </div>

  <!-- Status panel: spans avatar + chat width, only when expanded -->
  {#if $layoutStore.expanded}
    <div class="stt-row" class:empty={$chatStore.sttText === null} bind:offsetHeight={sttRowH}><SttPanel /></div>
    <div class="status-row"><StatusPanel /></div>
    <div class="reasoning-row" class:empty={!reasoningVisible} bind:offsetHeight={reasoningRowH}><ReasoningPanel visible={reasoningVisible} /></div>
  {/if}
  {/if}


  <!-- Break confirm modal: shown when user triggers a new turn while one is in progress -->
  <BreakConfirmModal
    visible={showBreakConfirm}
    onbreak={confirmBreak}
    oncancel={cancelBreak}
  />
  <ComputerApproval />

  <!-- Accessibility guide overlay -->
  {#if showAccessibilityGuide}
    <div class="permission-guide" role="alert">
      <p class="guide-title"><Icon name="alert-triangle" size={14} color="rgba(255, 200, 80, 0.95)" /> {labels.a11yTitle}</p>
      <p class="guide-body">
        {labels.a11yPath}<br />
        {labels.a11yAction}
      </p>
      <button class="guide-btn" on:click={() => (showAccessibilityGuide = false)}>
        {labels.gotIt}
      </button>
    </div>
  {/if}
</main>

<style>
  :global(*, *::before, *::after) { box-sizing: border-box; }
  :global(body) {
    margin: 0;
    padding: 0;
    background: transparent;
    overflow: hidden;
    font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', 'Microsoft YaHei UI', sans-serif;
    -webkit-font-smoothing: antialiased;
  }
  :global(:root) {
    --primary: #A0A8FF;
    --primary-rgb: 160, 168, 255;
    --bg-panel: rgba(14, 14, 26, 0.94);
    --text: rgba(232, 232, 240, 0.92);
  }

  .app-root {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    background: transparent;
    position: relative;
  }

  .main-row {
    display: flex;
    flex-direction: row;
    align-items: center;
    width: 100%;
  }

  .avatar-zone {
    width: 108px;
    height: 146px;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: flex-start;
    flex-shrink: 0;
    position: relative;
    overflow: visible;
  }

  /* Vertical centering: avatar is 112px (incl. label), panel is 120px */
  .app-root.expanded .avatar-zone {
    align-self: flex-start;
    /* 115px avatar + 16px island. The collapsed 146px left 15px empty under the island. */
    height: 131px;
    /* margin-top: calc((120px - 126px) / 2); */
  }

  .gap {
    width: 12px;
    flex-shrink: 0;
  }

  /* ─── Accessibility guide ─── */
  .permission-guide {
    position: fixed;
    inset: 12px;
    z-index: 50;
    background: rgba(14, 14, 26, 0.97);
    border: 1px solid rgba(255, 180, 50, 0.4);
    border-radius: 14px;
    padding: 18px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    box-shadow: 0 8px 32px rgba(0, 0, 0, 0.7);
  }
  .guide-title {
    margin: 0;
    font-size: 13px;
    font-weight: 600;
    color: rgba(255, 200, 80, 0.95);
  }
  .guide-body {
    margin: 0;
    font-size: 12px;
    line-height: 1.7;
    color: rgba(232, 232, 240, 0.75);
  }
  .guide-btn {
    align-self: flex-end;
    padding: 5px 16px;
    background: rgba(160, 168, 255, 0.2);
    border: 1px solid rgba(160, 168, 255, 0.4);
    border-radius: 8px;
    color: #d0dcff;
    font-size: 12px;
    cursor: pointer;
    transition: background 0.1s;
  }
  .guide-btn:hover { background: rgba(160, 168, 255, 0.35); }
  .status-row { margin-top: 6px; width: 100%; flex-shrink: 0; }
  /* Padding, not margin, so bind:offsetHeight covers the gap. Empty collapses the row
     instead of unmounting the panel, so its backdrop-filter never toggles. */
  .stt-row { padding-top: 6px; width: 100%; flex-shrink: 0; }
  .stt-row.empty { height: 0; padding-top: 0; overflow: hidden; }
  .reasoning-row { padding-top: 6px; width: 100%; flex-shrink: 0; }
  .reasoning-row.empty { height: 0; padding-top: 0; overflow: hidden; }

  /* Phone (remote /ui): MobileLayout fills the screen; the overlays sit above it. */
  .app-root.remote {
    height: 100dvh;
    overflow: hidden;
    background: #0b0c18;
  }
</style>
