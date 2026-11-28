<script lang="ts">
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import {
    SETTINGS_DEFAULTS,
    AVATAR_BG_DEFAULTS,
    MESH_AVATAR_STATES,
    MESH_AVATAR_EXPRESSIONS,
    PA_EMOTIONS,
    MESH_AVATAR_EMOTIONS,
    type AppSettings,
  } from './lib/stores/settings';
  import type { CharacterState } from './lib/stores/character';
  import MeshFace, { MESH_SUPPORTED } from './lib/components/MeshFace.svelte';
  import Icon from './lib/components/Icon.svelte';
  import { avatarGradient } from './lib/avatarColors';
  import Field from './lib/components/settings/Field.svelte';
  import Toggle from './lib/components/settings/Toggle.svelte';
  import RangeField from './lib/components/settings/RangeField.svelte';
  import VoiceField from './lib/components/settings/VoiceField.svelte';
  import AssetCard from './lib/components/settings/AssetCard.svelte';
  import {
    SETTINGS_LANGS,
    settingsText,
    wakeSettingsText,
    meshSettingsText,
    phoneSettingsText,
    voiceprintSettingsText,
    type SettingsLang,
  } from './lib/settingsI18n';
  import { convLabelsLang } from './lib/i18n';
  import { PRESET_AVATAR_IMAGE, PRESET_AVATAR_GIF } from './lib/avatarPresets';
  import { parseWakeError, wakeErrorMessage, wakeSaveNotice } from './lib/wakeErrors';

  type Section = 'general' | 'avatar' | 'voice' | 'conversation' | 'interruption' | 'voiceprint' | 'wake' | 'phones';
  type VoiceSource = 'desktop' | 'phone';
  type VoiceSample = { source: VoiceSource; recorded_at: string };
  type VoiceprintTest = { scores: { source: VoiceSource; score: number }[]; used: VoiceSource | null; threshold: number; passed: boolean };
  type PairingQr = { svg: string; expires_in: number; generation: number };
  type PairedPhone = { phone_id: string; name: string; created_at: string; last_seen_at: string | null; online: boolean };
  type McpStatus =
    | { state: 'ready' | 'rejected' }
    | { state: 'not_registered'; config: string }
    | { state: 'server_down'; port: number }
    | { state: 'unknown'; reason: string };
  type SaveResponse = { config: AppSettings; revision: number; wake_error?: string };
  type WakeModelStatus = { ready: boolean; error?: { code: string; params: Record<string, string> } | null };
  type SettingsBootstrap = { config?: AppSettings; error?: string };

  declare global {
    interface Window {
      __PA_SETTINGS_BOOTSTRAP__?: SettingsBootstrap;
      __TAURI_INTERNALS__?: unknown;
    }
  }

  // Dynamic Tauri webviews do not consistently expose __TAURI_INTERNALS__ at
  // component initialization. The Rust-injected bootstrap is the reliable
  // marker for the real settings window.
  const isTauri = !!window.__PA_SETTINGS_BOOTSTRAP__ || !!window.__TAURI_INTERNALS__;
  const appWindow = isTauri ? getCurrentWindow() : null;
  const bootstrap = window.__PA_SETTINGS_BOOTSTRAP__
    ?? (!isTauri ? { config: SETTINGS_DEFAULTS } : undefined);
  const languageNames: Record<SettingsLang, string> = {
    zh: '中文', en: 'English', ja: '日本語', ko: '한국어',
    fr: 'Français', de: 'Deutsch', es: 'Español',
  };
  const voices = [
    ['zh-CN-XiaoxiaoNeural', '晓晓 · 中文'], ['zh-CN-XiaoyiNeural', '晓伊 · 中文'],
    ['zh-CN-YunxiNeural', '云希 · 中文'], ['zh-CN-YunjianNeural', '云健 · 中文'],
    ['zh-CN-YunyangNeural', '云扬 · 中文'], ['zh-CN-liaoning-XiaobeiNeural', '小北 · 东北话'],
    ['zh-CN-shaanxi-XiaoniNeural', '小妮 · 陕西话'], ['zh-HK-HiuGaaiNeural', '曉佳 · 粵語'],
    ['zh-HK-WanLungNeural', '雲龍 · 粵語'], ['zh-TW-HsiaoChenNeural', '曉臻 · 台灣'],
    ['zh-TW-YunJheNeural', '宥哲 · 台灣'], ['ja-JP-NanamiNeural', 'ななみ · 日本語'],
    ['ja-JP-KeitaNeural', 'けいた · 日本語'], ['en-US-AvaNeural', 'Ava · English US'],
    ['en-US-AndrewNeural', 'Andrew · English US'], ['en-US-JennyNeural', 'Jenny · English US'],
    ['en-GB-SoniaNeural', 'Sonia · English UK'], ['en-GB-LibbyNeural', 'Libby · English UK'],
    ['en-GB-MaisieNeural', 'Maisie · English UK'], ['en-GB-RyanNeural', 'Ryan · English UK'],
    ['en-GB-ThomasNeural', 'Thomas · English UK'],
    ['ko-KR-SunHiNeural', '선히 · 한국어'], ['ko-KR-InJoonNeural', '인준 · 한국어'],
    ['fr-FR-DeniseNeural', 'Denise · Français'], ['fr-FR-HenriNeural', 'Henri · Français'],
    ['de-DE-KatjaNeural', 'Katja · Deutsch'], ['de-DE-ConradNeural', 'Conrad · Deutsch'],
    ['es-ES-ElviraNeural', 'Elvira · Español'], ['es-ES-AlvaroNeural', 'Álvaro · Español'],
  ] as const;

  let active = $state<Section>('general');
  let local = $state<AppSettings | null>(bootstrap?.config ? { ...SETTINGS_DEFAULTS, ...bootstrap.config } : null);
  // Stringify the merged copy, not bootstrap.config: Rust's json! sorts keys
  // alphabetically, so the raw snapshot never string-matches `local`.
  let baseline = $state(local ? JSON.stringify(local) : '');
  let loading = $state(!bootstrap);
  let saving = $state(false);
  let notice = $state('');
  let error = $state(bootstrap?.error
    ? `${settingsText('en').loadError}: ${bootstrap.error}`
    : '');
  let avatarImageChanged = false;
  let avatarGifChanged = false;
  // The custom .mavatar is an asset, not part of AppConfig.
  let meshAvatar = $state<string | null>(null);
  let meshAvatarChanged = $state(false);
  let meshPreviewState = $state<CharacterState>('idle');
  let meshPreviewStatus = $state<'loading' | 'ready' | 'failed'>('loading');
  let meshInput = $state<HTMLInputElement>(undefined!);
  let capturing = $state(false);
  let captureTimer = $state<ReturnType<typeof setInterval> | null>(null);
  let enrolling = $state(false);
  let enrollCountdown = $state(0);
  let variantCount = $state(0);
  let wakeWords = $state<string[]>([]);
  let pendingWakeDeletes = $state<string[]>([]);
  let previewingField = $state<'primary' | 'aux1' | 'aux2' | null>(null);
  let fileInput = $state<HTMLInputElement>(undefined!);
  let gifInput = $state<HTMLInputElement>(undefined!);

  let modelReady = $state(false);
  let modelLoading = $state(false);
  // Engine-level failure (e.g. macOS too old): downloading the model cannot fix it.
  let modelError = $state('');
  let wakeTestResult = $state('');
  let wakeText = $derived(wakeSettingsText(local?.ui_lang ?? 'en'));
  let meshText = $derived(meshSettingsText(local?.ui_lang ?? 'en'));
  let phoneText = $derived(phoneSettingsText(local?.ui_lang ?? 'en'));
  let vpText = $derived(voiceprintSettingsText(local?.ui_lang ?? 'en'));

  // Voiceprint: one sample per microphone for the one speaker PA knows. The
  // phone sample is recorded through the phone, so only while it is the
  // audio source (audio-source-changed keeps this current).
  const VOICE_SOURCES: VoiceSource[] = ['desktop', 'phone'];
  const speakerName = $derived(local?.last_enrolled_speaker || 'Me');
  let samples = $state<VoiceSample[]>([]);
  let hasVoiceprint = $derived(samples.length > 0);
  let phoneIsSource = $state(false);
  let recordingWhat = $state<VoiceSource | 'test' | null>(null);
  let voiceprintTestResult = $state('');
  async function refreshSamples(name: string) {
    if (!isTauri) return;
    try { samples = await invoke<VoiceSample[]>('voiceprint_samples', { name }); }
    catch (e) { console.warn('[settings] voiceprint samples:', e); samples = []; }
  }
  $effect(() => { void refreshSamples(speakerName); });
  if (isTauri) {
    let sourceEventSeen = false;
    void listen<{ remote: boolean }>('audio-source-changed', (e) => { sourceEventSeen = true; phoneIsSource = e.payload.remote; });
    invoke<boolean>('audio_source_is_phone')
      .then((phone) => { if (!sourceEventSeen) phoneIsSource = phone; })
      .catch((e) => console.warn('[settings] audio source:', e));
  }

  // Devices (FEAT-MP2 / FEAT-QR1). 「添加手机」 shows a QR code (desktop-only
  // command); pairing-ended (paired, voided, cancelled) takes it down if it
  // is for the code on screen (a late one for an older code is ignored),
  // pairing-changed (list / online) only refreshes the list.
  let pairing = $state<PairingQr | null>(null);
  let pairedPhones = $state<PairedPhone[]>([]);
  let pairingTicker: ReturnType<typeof setInterval> | null = null;
  async function refreshPhones() {
    if (!isTauri) return;
    try {
      pairedPhones = await invoke<PairedPhone[]>('list_paired_phones');
    } catch (e) {
      console.warn('[settings] phones:', e);
    }
  }
  // Phone / MCP status (BUG-MCP2): read when the Devices section opens or on demand.
  let mcpStatus = $state<McpStatus | null>(null);
  async function refreshMcp() {
    if (!isTauri) return;
    try {
      mcpStatus = await invoke<McpStatus>('get_mcp_status');
    } catch (e) {
      console.warn('[settings] mcp status:', e);
    }
  }
  $effect(() => {
    if (active === 'phones') void refreshMcp();
  });
  function mcpText(status: McpStatus): string {
    switch (status.state) {
      case 'ready': return phoneText.mcpReady;
      case 'rejected': return phoneText.mcpRejected;
      case 'not_registered': return phoneText.mcpNotRegistered(status.config);
      case 'server_down': return phoneText.mcpServerDown(status.port);
      case 'unknown': return phoneText.mcpUnknown;
    }
  }
  function closeQr() {
    if (pairingTicker) clearInterval(pairingTicker);
    pairingTicker = null;
    pairing = null;
  }
  async function startPairing() {
    try {
      const qr = await invoke<PairingQr>('start_pairing');
      closeQr();
      pairing = qr;
      pairingTicker = setInterval(() => {
        if (!pairing) return;
        if (pairing.expires_in <= 1) closeQr(); // PA voids it at the same moment
        else pairing = { ...pairing, expires_in: pairing.expires_in - 1 };
      }, 1000);
    } catch (e) {
      error = String(e) === 'no LAN address' ? phoneText.noLan : String(e);
    }
  }
  async function cancelPairing() {
    const generation = pairing?.generation;
    closeQr();
    if (generation === undefined) return;
    try { await invoke('cancel_pairing', { generation }); } catch (e) { error = String(e); }
  }
  // WKWebView has no window.confirm: the first click arms the button, the second removes.
  let removing = $state<string | null>(null);
  async function removePhone(phone: PairedPhone) {
    if (removing !== phone.phone_id) {
      removing = phone.phone_id;
      setTimeout(() => { if (removing === phone.phone_id) removing = null; }, 4000);
      return;
    }
    removing = null;
    try { await invoke('remove_paired_phone', { phoneId: phone.phone_id }); }
    catch (e) { error = String(e); }
    void refreshPhones();
  }
  if (isTauri) {
    void refreshPhones();
    void listen('pairing-changed', () => void refreshPhones());
    void listen<{ generation: number }>('pairing-ended', (e) => {
      if (pairing?.generation === e.payload.generation) closeQr();
      void refreshPhones();
    });
  }
  function applyModelStatus(status: WakeModelStatus) {
    modelReady = status.ready;
    modelError = status.error
      ? wakeErrorMessage(lang(), JSON.stringify({ wake_error: status.error.code, params: status.error.params }))
      : '';
  }
  async function refreshWakeModel() {
    if (!isTauri) return;
    try { applyModelStatus(await invoke<WakeModelStatus>('wake_model_status')); }
    catch (e) { error = wakeErrorMessage(lang(), e); }
  }
  async function downloadWakeModel() {
    modelLoading = true; error = '';
    try { applyModelStatus(await invoke<WakeModelStatus>('install_wake_model')); }
    catch (e) { error = wakeErrorMessage(lang(), e); }
    finally { modelLoading = false; }
  }
  function lang() { return local?.ui_lang ?? 'en'; }

  // What the detector listens for: a word missing from its dictionary is
  // spelled with dictionary pieces ("hey pock-y"). Reads only the phrase and
  // modelReady; a late reply for an older phrase is dropped by seq. Preview
  // errors only replace the line, never `error` or saving.
  let wakePronounced = $state<{ spelled: string; tokens: string } | null>(null);
  let wakePronounceError = $state('');
  let pronounceSeq = 0;
  // A derived value only notifies when it changes, so replacing `local` with
  // the same phrase (asset load, save) does not refetch.
  const wakePhraseTrimmed = $derived(local?.wake_phrase.trim() ?? '');
  $effect(() => {
    const phrase = wakePhraseTrimmed;
    const ready = modelReady;
    const seq = ++pronounceSeq;
    wakePronounced = null;
    wakePronounceError = '';
    if (!phrase || !isTauri || !ready) return;
    const timer = setTimeout(async () => {
      try {
        const r = await invoke<{ text: string; tokens: string[] }>('wake_pronunciation', { phrase });
        if (seq !== pronounceSeq) return;
        const spelled = r.text.toLowerCase().replace(/\+/g, '-');
        wakePronounced = {
          spelled: spelled === phrase.toLowerCase().replace(/\s+/g, ' ') ? '' : spelled,
          tokens: r.tokens.join(' '),
        };
      } catch (e) {
        if (seq !== pronounceSeq) return;
        const code = parseWakeError(e)?.code;
        if (code === 'wake_phrase_unpronounceable' || code === 'wake_phrase_invalid') {
          wakePronounceError = wakeErrorMessage(lang(), e);
        }
      }
    }, 350);
    return () => clearTimeout(timer);
  });
  async function testWakePhrase() {
    if (!local || enrolling) return;
    if (!local.wake_phrase.trim()) { error = wakeText.required; return; }
    enrolling = true; wakeTestResult = ''; error = ''; enrollCountdown = 4;
    try {
      await invoke('stop_wake_word_listening');
      await invoke('start_enroll_recording');
      for (let i = 4; i > 0; i--) { enrollCountdown = i; await new Promise(r => setTimeout(r, 1000)); }
      const audioPath = await invoke<string>('stop_enroll_recording');
      const result = await invoke<{keyword_match: boolean; speaker_match: boolean}>('test_wake_word', {audioPath, config: local});
      wakeTestResult = !result.keyword_match ? wakeText.notDetected : !result.speaker_match ? wakeText.rejected : local.wake_owner_only ? wakeText.passed : wakeText.keywordOnly;
    } catch (e) { error = wakeErrorMessage(lang(), e); }
    finally { enrolling = false; enrollCountdown = 0; await resumeSavedWake(); }
  }
  // Restart wake from the *saved* config after a test or enrollment paused it.
  async function resumeSavedWake() {
    try {
      const current = await invoke<AppSettings>('get_config');
      if (!current.wake_word_enabled) return;
      // An empty saved phrase is a settled config gap: say so, don't ask the backend.
      if (!current.wake_phrase.trim()) {
        if (!error) error = convLabelsLang(current.ui_lang).wakeNeedsPhrase;
        return;
      }
      // Saving a new speaker already restarted the listener in the backend.
      if (await invoke<boolean>('is_wake_word_active')) return;
      await invoke('start_wake_word_listening', {threshold: current.wake_word_threshold, speakerName: current.last_enrolled_speaker});
    } catch (e) { if (!error) error = wakeErrorMessage(lang(), e); }
  }
  void refreshWakeModel();

  let text = $derived(settingsText(local?.ui_lang ?? 'en'));
  let dirty = $derived((!!local && JSON.stringify(local) !== baseline) || pendingWakeDeletes.length > 0 || meshAvatarChanged);
  let sections = $derived([
    { id: 'general' as Section, icon: '⚙', label: text.general },
    { id: 'avatar' as Section, icon: '◉', label: text.avatar },
    { id: 'voice' as Section, icon: '◖', label: text.voice },
    { id: 'conversation' as Section, icon: '◫', label: text.conversation },
    { id: 'interruption' as Section, icon: '↯', label: text.interruption },
    { id: 'voiceprint' as Section, icon: '◍', label: vpText.section },
    { id: 'wake' as Section, icon: '◎', label: text.wake },
    { id: 'phones' as Section, icon: '▯', label: phoneText.section },
  ]);

  async function loadSettings() {
    loading = true;
    error = '';
    try {
      const config = await Promise.race([
        invoke<AppSettings>('get_config'),
        new Promise<never>((_, reject) => {
          setTimeout(() => reject(new Error('get_config timed out after 8 seconds')), 8000);
        }),
      ]);
      local = config;
      baseline = JSON.stringify(config);
      await loadAssets();
      await refreshVariantCount();
    } catch (e) {
      error = `${settingsText('en').loadError}: ${String(e)}`;
    } finally {
      loading = false;
    }
  }

  async function loadAssets() {
    if (!isTauri || !local) return;
    try {
      const [avatarImage, avatarGif, meshFile] = await Promise.all([
        invoke<string | null>('get_setting_asset', { key: 'avatar_image' }),
        invoke<string | null>('get_setting_asset', { key: 'avatar_gif' }),
        invoke<string | null>('get_setting_asset', { key: 'mesh_avatar' }),
      ]);
      if (!local) return;
      if (!meshAvatarChanged) meshAvatar = meshFile;
      const base = JSON.parse(baseline || JSON.stringify(local)) as AppSettings;
      if (!avatarImageChanged) {
        local = { ...local, avatar_image: avatarImage };
        base.avatar_image = avatarImage;
      }
      if (!avatarGifChanged) {
        local = { ...local, avatar_gif: avatarGif };
        base.avatar_gif = avatarGif;
      }
      baseline = JSON.stringify(base);
    } catch (e) {
      console.warn('[settings] avatar load failed:', e);
    }
  }

  if (bootstrap?.config) {
    void (async () => { await loadAssets(); await refreshVariantCount(); })();
  } else if (!bootstrap) {
    void loadSettings();
  }

  async function save() {
    if (!local || saving) return;
    saving = true; error = ''; notice = '';
    try {
      const avatarImage = local.avatar_image;
      const avatarGif = local.avatar_gif;
      const result = await invoke<SaveResponse>('save_settings_page_config', { config: local });
      if (avatarImageChanged) {
        if (avatarImage) await invoke('save_setting_asset', { key: 'avatar_image', dataUri: avatarImage });
        else await invoke('delete_setting_asset', { key: 'avatar_image' });
      }
      if (avatarGifChanged) {
        if (avatarGif) await invoke('save_setting_asset', { key: 'avatar_gif', dataUri: avatarGif });
        else await invoke('delete_setting_asset', { key: 'avatar_gif' });
      }
      if (meshAvatarChanged) {
        if (meshAvatar) await invoke('save_setting_asset', { key: 'mesh_avatar', dataUri: meshAvatar });
        else await invoke('delete_setting_asset', { key: 'mesh_avatar' });
        meshAvatarChanged = false;
      }
      local = { ...result.config, avatar_image: avatarImage, avatar_gif: avatarGif };
      avatarImageChanged = false;
      avatarGifChanged = false;
      if (pendingWakeDeletes.length && local.last_enrolled_speaker) {
        for (const w of pendingWakeDeletes) {
          wakeWords = await invoke<string[]>('remove_wake_word', { name: local.last_enrolled_speaker, word: w });
        }
        variantCount = wakeWords.length;
        pendingWakeDeletes = [];
      }
      baseline = JSON.stringify(local);
      if (result.wake_error) error = wakeSaveNotice(lang(), result.wake_error);
      else notice = text.saved;
    } catch (e) {
      error = `${text.saveError}: ${String(e)}`;
    } finally {
      saving = false;
    }
  }

  // Unsaved changes need a second click (WKWebView has no window.confirm).
  let discarding = $state(false);
  async function cancel() {
    if (dirty && !discarding) {
      discarding = true;
      error = ''; notice = text.dirtyConfirm;
      setTimeout(() => { discarding = false; if (notice === text.dirtyConfirm) notice = ''; }, 4000);
      return;
    }
    discarding = false;
    pendingWakeDeletes = [];
    baseline = local ? JSON.stringify(local) : '';
    if (!appWindow) {
      error = `${text.actionError}: settings window handle is unavailable`;
      return;
    }
    try {
      await appWindow.close();
    } catch (e) {
      error = `${text.actionError}: ${String(e)}`;
    }
  }

  async function persistImmediate(partial: Partial<AppSettings>) {
    if (!local) throw new Error(text.loadError);
    const result = await invoke<SaveResponse>('save_settings_page_config', {
      config: { ...JSON.parse(baseline || JSON.stringify(local)), ...partial },
    });
    if (local) local = { ...local, ...partial };
    const base = JSON.parse(baseline || JSON.stringify(local)) as AppSettings;
    baseline = JSON.stringify({ ...base, ...partial });
    return result;
  }

  async function captureHotkey() {
    if (capturing) return;
    error = ''; notice = ''; capturing = true;
    try {
      await invoke('start_capture');
    } catch (e) {
      capturing = false; error = `${text.actionError}: ${String(e)}`; return;
    }
    let attempts = 0;
    captureTimer = setInterval(async () => {
      attempts++;
      try {
        const result = await invoke<[number, string] | null>('poll_capture');
        if (result) {
          if (captureTimer) clearInterval(captureTimer);
          captureTimer = null;
          await persistImmediate({ hotkey_code: result[0], hotkey_name: result[1] });
          capturing = false;
          notice = text.saved;
        } else if (attempts > 75) {
          if (captureTimer) clearInterval(captureTimer);
          captureTimer = null; capturing = false;
        }
      } catch (e) {
        if (captureTimer) clearInterval(captureTimer);
        captureTimer = null; capturing = false; error = `${text.actionError}: ${String(e)}`;
      }
    }, 80);
  }

  async function previewVoice(voice: string, field: 'primary' | 'aux1' | 'aux2') {
    if (!local || !voice || previewingField) return;
    previewingField = field;
    error = '';
    notice = '';
    try {
      await invoke('preview_voice', {
        voice,
        ttsFormat: local.tts_format,
        volume: local.volume,
      });
    } catch (e) {
      error = `${text.actionError}: ${String(e)}`;
    } finally {
      previewingField = null;
    }
  }

  function chooseAsset(kind: 'avatar_image' | 'avatar_gif') {
    (kind === 'avatar_image' ? fileInput : gifInput)?.click();
  }

  function readAsset(event: Event, kind: 'avatar_image' | 'avatar_gif') {
    const file = (event.currentTarget as HTMLInputElement).files?.[0];
    if (!file || !local) return;
    if (file.size > 10 * 1024 * 1024 || !['image/jpeg','image/png','image/webp','image/gif'].includes(file.type)) {
      error = `${text.actionError}: ${text.imageHint}`; return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      if (!local) return;
      local = { ...local, [kind]: String(reader.result) };
      if (kind === 'avatar_image') avatarImageChanged = true;
      else avatarGifChanged = true;
    };
    reader.onerror = () => error = text.actionError;
    reader.readAsDataURL(file);
  }

  async function readMeshAvatar(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file || !local) return;
    // Same rule as save_asset: a .mavatar is a zip archive (PK\x03\x04), up to 10 MB.
    const head = new Uint8Array(await file.slice(0, 4).arrayBuffer());
    const isZip = head.length === 4 && head[0] === 0x50 && head[1] === 0x4b && head[2] === 3 && head[3] === 4;
    if (file.size > 10 * 1024 * 1024 || !file.name.toLowerCase().endsWith('.mavatar') || !isZip) {
      error = `${text.actionError}: ${meshText.fileError}`; return;
    }
    error = '';
    meshPreviewStatus = 'loading';
    const reader = new FileReader();
    reader.onload = () => {
      // Browsers give .mavatar an empty or guessed MIME; storage only accepts octet-stream for this key.
      const uri = String(reader.result);
      meshAvatar = `data:application/octet-stream;base64,${uri.slice(uri.indexOf(',') + 1)}`;
      meshAvatarChanged = true;
    };
    reader.onerror = () => error = text.actionError;
    reader.readAsDataURL(file);
  }

  function resetMeshView() {
    if (!local) return;
    local.mesh_avatar_scale = SETTINGS_DEFAULTS.mesh_avatar_scale;
    local.mesh_avatar_offset_x = SETTINGS_DEFAULTS.mesh_avatar_offset_x;
    local.mesh_avatar_offset_y = SETTINGS_DEFAULTS.mesh_avatar_offset_y;
  }

  function resetBgColors() {
    if (local) local.avatar_bg_colors = { ...AVATAR_BG_DEFAULTS };
  }

  function previewBackground(state: string, color: string | undefined) {
    const { grad1, grad2 } = avatarGradient(state, color);
    return `radial-gradient(circle at 38% 35%, ${grad1} 0%, ${grad2} 100%)`;
  }

  async function refreshVariantCount() {
    if (!local?.last_enrolled_speaker) { variantCount = 0; wakeWords = []; return; }
    try {
      variantCount = await invoke<number>('get_wake_variant_count', { name: local.last_enrolled_speaker });
      wakeWords = await invoke<string[]>('get_wake_words', { name: local.last_enrolled_speaker });
    } catch { variantCount = 0; wakeWords = []; }
  }

  function toggleWakeDelete(word: string) {
    pendingWakeDeletes = pendingWakeDeletes.includes(word)
      ? pendingWakeDeletes.filter((w) => w !== word)
      : [...pendingWakeDeletes, word];
  }

  // `seconds` of audio from the phone (it must be the audio source) or from
  // this computer's microphone, with a countdown. Returns a temp WAV path.
  async function recordClip(phone: boolean, seconds: number): Promise<string> {
    enrollCountdown = seconds;
    const timer = setInterval(() => { if (enrollCountdown > 1) enrollCountdown--; }, 1000);
    try {
      if (phone) return await invoke<string>('record_phone_clip', { seconds });
      await invoke('start_enroll_recording');
      await new Promise(resolve => setTimeout(resolve, seconds * 1000));
      return await invoke<string>('stop_enroll_recording');
    } finally {
      clearInterval(timer);
    }
  }

  async function recordSample(source: VoiceSource) {
    if (!local || enrolling) return;
    const name = speakerName;
    enrolling = true; recordingWhat = source; error = ''; notice = ''; voiceprintTestResult = '';
    try {
      await invoke('stop_wake_word_listening').catch(() => {});
      const wavPath = await recordClip(source === 'phone', 5);
      await invoke('enroll_speaker', { name, audioPath: wavPath, source });
      const saved = await persistImmediate({ last_enrolled_speaker: name });
      await refreshVariantCount();
      await refreshSamples(name);
      notice = vpText.saved;
      // The voiceprint is saved either way; only the wake restart failed.
      if (saved.wake_error) error = `${vpText.saved} ${wakeErrorMessage(lang(), saved.wake_error)}`;
    } catch (e) {
      error = wakeErrorMessage(lang(), e);
    } finally {
      enrolling = false; recordingWhat = null; enrollCountdown = 0;
      await resumeSavedWake();
    }
  }

  // The second click deletes (WKWebView has no window.confirm); checks on the
  // mobile device then fall back to the computer sample.
  let removingSample = $state(false);
  async function removePhoneSample() {
    if (!removingSample) {
      removingSample = true;
      setTimeout(() => { removingSample = false; }, 4000);
      return;
    }
    removingSample = false;
    error = ''; notice = ''; voiceprintTestResult = '';
    try {
      await invoke('remove_voiceprint_sample', { name: speakerName, source: 'phone' });
      notice = vpText.removed;
    } catch (e) { error = String(e); }
    await refreshSamples(speakerName);
  }

  // Records on the current audio source, scores it against every sample and
  // passes or fails it on the sample a real check there would use.
  async function testVoiceprint() {
    if (!local || enrolling) return;
    if (!hasVoiceprint) { error = vpText.needsSample; return; }
    enrolling = true; recordingWhat = 'test'; error = ''; notice = ''; voiceprintTestResult = '';
    try {
      await invoke('stop_wake_word_listening').catch(() => {});
      const source: VoiceSource = phoneIsSource ? 'phone' : 'desktop';
      const audioPath = await recordClip(source === 'phone', 4);
      const r = await invoke<VoiceprintTest>('test_voiceprint', { name: speakerName, audioPath, source });
      const label = (source: VoiceSource) => source === 'phone' ? vpText.phoneShort : vpText.desktopShort;
      const scores = r.scores.map((s) => `${label(s.source)} ${s.score.toFixed(2)}`).join(' · ');
      voiceprintTestResult = r.used
        ? vpText.testResult(scores, label(r.used), r.passed, r.threshold.toFixed(2))
        : vpText.testNoSample(scores);
    } catch (e) {
      error = wakeErrorMessage(lang(), e);
    } finally {
      enrolling = false; recordingWhat = null; enrollCountdown = 0;
      await resumeSavedWake();
    }
  }

</script>

<svelte:head><title>Pocket Agent Settings</title></svelte:head>

<div class="shell">
  <aside>
    <div class="brand">
      <div class="logo">PA</div>
      <div><h1>{text.title}</h1><p>{text.subtitle}</p></div>
    </div>
    <nav aria-label={text.navAria}>
      {#each sections as section}
        <button class:active={active === section.id} onclick={() => active = section.id}>
          <span>{section.icon}</span>{section.label}
        </button>
      {/each}
    </nav>
    <p class="immediate">{text.immediateHint}</p>
  </aside>

  <main aria-label={text.contentAria}>
    {#if loading}
      <div class="center"><span class="spinner"></span></div>
    {:else if local}
      <header><div><h2>{sections.find(s => s.id === active)?.label}</h2><p>{text.subtitle}</p></div></header>
      <div class="content">
        {#if active === 'general'}
          <section class="card">
            <Field label={text.uiLanguage}>
              <select bind:value={local.ui_lang}>
                {#each SETTINGS_LANGS as lang}<option value={lang}>{languageNames[lang]}</option>{/each}
              </select>
            </Field>
            <Field label={text.recordKey}>
              <button class="secondary" class:working={capturing} onclick={captureHotkey} disabled={capturing}>
                {capturing ? text.capturing : `${text.capture}: ${local.hotkey_name}`}
              </button>
            </Field>
            <Toggle label={text.doubleClick} value={local.double_click_to_record} change={() => local && (local.double_click_to_record = !local.double_click_to_record)} />
            <Toggle label={text.showReasoning} hint={text.hintShowReasoning} value={local.show_reasoning} change={() => local && (local.show_reasoning = !local.show_reasoning)} />
          </section>
        {:else if active === 'avatar'}
          <section class="card mesh-card">
            <Toggle label={meshText.enabled} hint={meshText.enabledHint} value={local.mesh_avatar_enabled} change={() => local && (local.mesh_avatar_enabled = !local.mesh_avatar_enabled)} />
            <fieldset class="mesh-body" disabled={!local.mesh_avatar_enabled}>
              <div class="mesh-preview">
                <div class="mesh-circle" style:background={previewBackground(meshPreviewState, local.avatar_bg_colors[meshPreviewState])}>
                  {#if MESH_SUPPORTED && meshPreviewStatus !== 'failed'}
                    <MeshFace state={meshPreviewState} mouth={meshPreviewState === 'speaking'} scale={local.mesh_avatar_scale}
                      offsetX={local.mesh_avatar_offset_x} offsetY={local.mesh_avatar_offset_y}
                      expressions={local.mesh_avatar_expressions} emotions={local.mesh_avatar_emotions}
                      customSource={meshAvatar} bind:status={meshPreviewStatus} />
                  {:else}<span>PA</span>{/if}
                </div>
                <div class="mesh-states" role="group" aria-label={meshText.preview}>
                  {#each MESH_AVATAR_STATES as s}
                    <button type="button" class="secondary" class:selected={meshPreviewState === s} aria-pressed={meshPreviewState === s} onclick={() => meshPreviewState = s}>{meshText.states[s]}</button>
                  {/each}
                </div>
              </div>
              <RangeField label={meshText.scale} value={local.mesh_avatar_scale} min={0.5} max={2} step={0.05} display={`${Math.round(local.mesh_avatar_scale * 100)}${text.percent}`} change={(v) => local && (local.mesh_avatar_scale = v)} />
              <RangeField label={meshText.offsetX} value={local.mesh_avatar_offset_x} min={-40} max={40} step={1} display={`${local.mesh_avatar_offset_x} px`} change={(v) => local && (local.mesh_avatar_offset_x = v)} />
              <RangeField label={meshText.offsetY} value={local.mesh_avatar_offset_y} min={-40} max={40} step={1} display={`${local.mesh_avatar_offset_y} px`} change={(v) => local && (local.mesh_avatar_offset_y = v)} />
              <div class="mesh-reset"><button class="ghost" onclick={resetMeshView}>{meshText.resetView}</button></div>
              <div class="sample">
                <div><strong>{meshText.file}</strong><p>{meshAvatar ? meshText.custom : meshText.builtin} · {meshText.fileHint}</p></div>
                <div class="actions">
                  <button class="secondary" onclick={() => meshInput?.click()}>{meshText.choose}</button>
                  {#if meshAvatar}<button class="ghost danger" onclick={() => { meshAvatar = null; meshAvatarChanged = true; meshPreviewStatus = 'loading'; }}>{meshText.restore}</button>{/if}
                </div>
                <input bind:this={meshInput} hidden type="file" accept=".mavatar" onchange={readMeshAvatar} />
              </div>
              <p class="mesh-heading">{meshText.expressions}</p>
              {#each MESH_AVATAR_STATES as s}
                <Field label={meshText.states[s]}>
                  <select bind:value={local.mesh_avatar_expressions[s]}>
                    {#each MESH_AVATAR_EXPRESSIONS as x}<option value={x}>{x}</option>{/each}
                  </select>
                </Field>
              {/each}
              <details class="mesh-advanced">
                <summary>{meshText.advanced} · {meshText.emotions}</summary>
                {#each PA_EMOTIONS as emotion}
                  <Field label={emotion}>
                    <select bind:value={local.mesh_avatar_emotions[emotion]}>
                      {#each MESH_AVATAR_EMOTIONS as x}<option value={x}>{x}</option>{/each}
                    </select>
                  </Field>
                {/each}
              </details>
            </fieldset>
          </section>
          <section class="card mesh-card">
            <div class="sample">
              <div><strong>{meshText.bgColors}</strong><p>{meshText.bgColorsHint}</p></div>
              <div class="actions"><button class="ghost" onclick={resetBgColors}>{meshText.resetColors}</button></div>
            </div>
            {#each MESH_AVATAR_STATES as s}
              <Field label={meshText.states[s]}>
                <input type="color" bind:value={local.avatar_bg_colors[s]} />
              </Field>
            {/each}
          </section>
          <section class="card asset-grid">
            <AssetCard title={text.staticAvatar} src={local.avatar_image ?? PRESET_AVATAR_IMAGE} builtin={!local.avatar_image} hint={text.imageHint}
              choose={() => chooseAsset('avatar_image')} remove={() => {
                if (local) local.avatar_image = null;
                avatarImageChanged = true;
              }}
              chooseText={text.chooseImage} removeText={meshText.restore} builtinText={meshText.builtin} />
            <AssetCard title={text.animatedAvatar} src={local.avatar_gif ?? PRESET_AVATAR_GIF} builtin={!local.avatar_gif} hint={text.imageHint}
              choose={() => chooseAsset('avatar_gif')} remove={() => {
                if (local) local.avatar_gif = null;
                avatarGifChanged = true;
              }}
              chooseText={text.chooseImage} removeText={meshText.restore} builtinText={meshText.builtin} />
            <input bind:this={fileInput} hidden type="file" accept="image/jpeg,image/png,image/webp,image/gif" onchange={(e) => readAsset(e, 'avatar_image')} />
            <input bind:this={gifInput} hidden type="file" accept="image/gif" onchange={(e) => readAsset(e, 'avatar_gif')} />
          </section>
        {:else if active === 'voice'}
          <section class="card">
            <Toggle label={text.voiceOutput} value={local.tts_enabled} change={() => local && (local.tts_enabled = !local.tts_enabled)} />
            <VoiceField label={text.primaryVoice} value={local.tts_primary_voice} lock="primary" fixed={local.fixed_lang} {voices} lockText={text.lockLanguage}
              preview={() => previewVoice(local!.tts_primary_voice, 'primary')} previewText={text.previewVoice} previewingText={text.previewingVoice}
              previewing={previewingField === 'primary'} previewDisabled={previewingField !== null}
              valueChange={(v) => local && (local.tts_primary_voice = v)} fixedChange={(v) => local && (local.fixed_lang = v)} />
            <VoiceField label={text.auxiliary1} value={local.tts_aux1_voice} lock="aux1" fixed={local.fixed_lang} {voices} lockText={text.lockLanguage} optional noneText={text.none}
              preview={() => previewVoice(local!.tts_aux1_voice, 'aux1')} previewText={text.previewVoice} previewingText={text.previewingVoice}
              previewing={previewingField === 'aux1'} previewDisabled={previewingField !== null}
              valueChange={(v) => local && (local.tts_aux1_voice = v)} fixedChange={(v) => local && (local.fixed_lang = v)} />
            <VoiceField label={text.auxiliary2} value={local.tts_aux2_voice} lock="aux2" fixed={local.fixed_lang} {voices} lockText={text.lockLanguage} optional noneText={text.none}
              preview={() => previewVoice(local!.tts_aux2_voice, 'aux2')} previewText={text.previewVoice} previewingText={text.previewingVoice}
              previewing={previewingField === 'aux2'} previewDisabled={previewingField !== null}
              valueChange={(v) => local && (local.tts_aux2_voice = v)} fixedChange={(v) => local && (local.fixed_lang = v)} />
            <Field label={text.audioFormat}><select bind:value={local.tts_format}><option value="wav">WAV</option><option value="mp3">MP3</option></select></Field>
            <RangeField label={text.volume} value={local.volume} min={0} max={1} step={0.05} display={`${Math.round(local.volume * 100)}${text.percent}`} change={(v) => local && (local.volume = v)} />
          </section>
        {:else if active === 'conversation'}
          <section class="card">
            <Toggle label={text.continuous} hint={text.hintContinuous} value={local.continuous_conversation} change={() => local && (local.continuous_conversation = !local.continuous_conversation)} />
            <RangeField label={text.silenceTimeout} hint={text.hintSilenceTimeout} value={local.silence_timeout_secs} min={3} max={10} step={1} display={`${local.silence_timeout_secs} ${text.seconds}`} change={(v) => local && (local.silence_timeout_secs = v)} />
            <RangeField label={text.pauseTolerance} hint={text.hintPauseTolerance} value={local.pause_tolerance_ms} min={500} max={5000} step={100} display={`${local.pause_tolerance_ms} ${text.milliseconds}`} change={(v) => local && (local.pause_tolerance_ms = v)} />
            <RangeField label={text.micSensitivity} hint={text.hintMicSensitivity} value={local.speech_rms_threshold} min={0.003} max={0.020} step={0.001} display={local.speech_rms_threshold.toFixed(3)} change={(v) => local && (local.speech_rms_threshold = v)} />
            <Toggle label={text.conversationOwnerOnly} hint={hasVoiceprint ? text.hintConversationOwnerOnly : text.hintConversationOwnerNeedsVoice} value={local.conversation_owner_only} disabled={!hasVoiceprint && !local.conversation_owner_only} change={() => local && (local.conversation_owner_only = !local.conversation_owner_only)} />
          </section>
        {:else if active === 'interruption'}
          <section class="card">
            <Toggle label={text.allowInterruption} hint={text.hintAllowInterruption} value={local.barge_in_enabled} change={() => local && (local.barge_in_enabled = !local.barge_in_enabled)} />
            <Toggle label={text.skipConfirmation} hint={text.hintSkipConfirmation} value={local.skip_interrupt_confirmation} change={() => local && (local.skip_interrupt_confirmation = !local.skip_interrupt_confirmation)} />
          </section>
        {:else if active === 'voiceprint'}
          <section class="card">
            <div class="sample">
              <div><strong>{vpText.speaker}</strong><p>{speakerName}</p></div>
            </div>
            {#each VOICE_SOURCES as source}
              {@const sample = samples.find((s) => s.source === source)}
              {@const blocked = source === 'phone' && !phoneIsSource}
              <div class="sample">
                <div>
                  <strong><Icon name={source === 'phone' ? 'tablet' : 'monitor'} size={13} /> {source === 'phone' ? vpText.phone : vpText.desktop}</strong>
                  <p>{sample ? vpText.recorded(new Date(sample.recorded_at).toLocaleString()) : vpText.notRecorded}</p>
                  {#if blocked}<p>{vpText.phoneUnavailable}</p>{/if}
                </div>
                <div class="actions">
                  {#if source === 'phone' && sample}
                    <button class="ghost danger" onclick={removePhoneSample} disabled={enrolling}>{removingSample ? vpText.removeConfirm : vpText.remove}</button>
                  {/if}
                  <button class="secondary" onclick={() => recordSample(source)} disabled={enrolling || blocked}>{recordingWhat === source ? vpText.recording(enrollCountdown) : sample ? vpText.rerecord : vpText.record}</button>
                </div>
              </div>
            {/each}
            <p class="wake-help">{vpText.recordHint} {vpText.explain}</p>
            <RangeField label={vpText.strictness} hint={vpText.strictnessHint} value={local.wake_word_threshold} min={0.30} max={0.90} step={0.05} display={`${Math.round(local.wake_word_threshold * 100)}%`} change={(v) => local && (local.wake_word_threshold = v)} />
            <div class="sample">
              <button class="secondary" onclick={testVoiceprint} disabled={enrolling || !hasVoiceprint}>{recordingWhat === 'test' ? vpText.testing(enrollCountdown) : vpText.test}</button>
            </div>
            <p class="wake-help" role="status" aria-live="polite">{voiceprintTestResult}</p>
          </section>
        {:else if active === 'wake'}
          <section class="card">
            <Toggle label={text.wakeEnabled} hint={text.hintWakeEnabled} value={local.wake_word_enabled} change={() => local && (local.wake_word_enabled = !local.wake_word_enabled)} />
            <Field label={wakeText.phrase}>
              <input type="text" aria-label={wakeText.phrase} maxlength="48" placeholder="助理助理 / pocky pocky" bind:value={local.wake_phrase} disabled={enrolling} />
            </Field>
            {#if local.wake_word_enabled && !local.wake_phrase.trim()}
              <p class="wake-help error" role="alert">{convLabelsLang(local.ui_lang).wakeNeedsPhrase}</p>
            {/if}
            <p class="wake-help">{wakeText.phraseHint}</p>
            {#if wakePronounceError}
              <p class="wake-help error" role="alert">{wakePronounceError}</p>
            {:else if wakePronounced}
              <p class="wake-help">{text.wakeListensFor} {#if wakePronounced.spelled}<code>{wakePronounced.spelled}</code> · {/if}<code>{wakePronounced.tokens}</code></p>
            {/if}
            <div class="sample">
              <div><strong>{wakeText.model}</strong><p class:error={!!modelError}>{modelError || (modelReady ? wakeText.ready : wakeText.missing)}</p></div>
              {#if !modelReady && !modelError}<button class="secondary" onclick={downloadWakeModel} disabled={modelLoading}>{modelLoading ? wakeText.downloading : wakeText.download}</button>{/if}
            </div>
            <RangeField label={wakeText.kws} hint={wakeText.thresholdHint} value={local.wake_kws_threshold} min={0.05} max={0.90} step={0.05} display={`${Math.round(local.wake_kws_threshold * 100)}%`} change={(v) => local && (local.wake_kws_threshold = v)} />
            <Toggle label={wakeText.owner} hint={wakeText.ownerHint} value={local.wake_owner_only} change={() => local && (local.wake_owner_only = !local.wake_owner_only)} />
            <p class="wake-help">{vpText.wakePointer}</p>
            <div class="sample">
              <button class="secondary" onclick={testWakePhrase} disabled={enrolling || !modelReady || !local.wake_phrase.trim()}>{enrolling ? `${wakeText.testing} · ${enrollCountdown}` : wakeText.test}</button>
            </div>
            <p class="wake-help" role="status" aria-live="polite">{wakeTestResult}</p>
            {#if wakeWords.length > 0 && !local.wake_phrase}
              <p class="wake-help">{wakeText.migration}</p>
              <div class="wake-tags">{#each wakeWords as word}<button type="button" class="wake-tag" onclick={() => local && (local.wake_phrase = word)}>{word}</button>{/each}</div>
            {/if}
          </section>
        {:else if active === 'phones'}
          <section class="card">
            {#if pairing}
              <div class="pairing">
                <!-- Backend-made SVG: only module coordinates, no text from outside. -->
                <div class="pair-qr" role="img" aria-label={phoneText.pairingTitle}>{@html pairing.svg}</div>
                <div>
                  <p>{phoneText.qrHint}</p>
                  <p>{phoneText.expiresIn(pairing.expires_in)}</p>
                  <button class="ghost" onclick={cancelPairing}>{phoneText.cancelPairing}</button>
                </div>
              </div>
            {:else}
              <div class="pairing">
                <p class="wake-help pair-intro">{phoneText.noPairing}</p>
                <button class="ghost" onclick={startPairing}>{phoneText.addPhone}</button>
              </div>
            {/if}
          </section>
          {#if mcpStatus}
            <section class="card mcp-card">
              <div class="sample">
                <div>
                  <strong>{phoneText.mcpTitle}</strong>
                  <p class:mcp-ok={mcpStatus.state === 'ready'} class:mcp-bad={mcpStatus.state !== 'ready'} role="status">{mcpText(mcpStatus)}</p>
                </div>
                <button class="ghost" onclick={refreshMcp}>{phoneText.mcpCheck}</button>
              </div>
            </section>
          {/if}
          <section class="card">
            <p class="mesh-heading">{phoneText.paired}</p>
            {#each pairedPhones as phone (phone.phone_id)}
              <div class="sample">
                <div>
                  <strong>{phone.name}</strong>
                  <p>{phone.online ? phoneText.online : phoneText.offline}{phone.last_seen_at ? ` · ${phoneText.lastSeen} ${new Date(phone.last_seen_at).toLocaleString()}` : ''}</p>
                </div>
                <button class="ghost danger" title={phoneText.removeHint} onclick={() => removePhone(phone)}>{removing === phone.phone_id ? phoneText.removeConfirm : phoneText.remove}</button>
              </div>
            {:else}
              <p class="wake-help">{phoneText.none}</p>
            {/each}
          </section>
        {/if}
      </div>
      <footer>
        <div class="message" role="status" aria-live="polite"><span class:error>{error || notice}</span></div>
        <button class="ghost" onclick={cancel}>{discarding ? text.discard : text.cancel}</button>
        <button class="primary" onclick={save} disabled={!dirty || saving || enrolling || modelLoading}>{saving ? text.saving : text.save}</button>
      </footer>
    {:else}
      <div class="center error-state">
        <p class="error">{error || text.loadError}</p>
        <button class="secondary" onclick={loadSettings}>{text.retry}</button>
      </div>
    {/if}
  </main>
</div>

<style>
  .mesh-card{margin-bottom:14px}.mesh-body{border:0;margin:0;padding:0;min-width:0}.mesh-body:disabled{opacity:.45}
  .mesh-preview{display:flex;align-items:center;gap:18px;padding:16px;border-bottom:1px solid #e8eaf0}
  /* Same 2px border as the main window's .avatar-circle, so MeshFace gets the same 72px box and offset */
  .mesh-circle{position:relative;width:76px;height:76px;border:2px solid transparent;flex-shrink:0;border-radius:50%;overflow:hidden;display:grid;place-items:center;color:#fff;font-weight:800}
  .mesh-states{display:flex;flex-wrap:wrap;gap:6px}.mesh-states button.selected{background:#788cff22;border-color:#7589f4;color:#3a4566}
  .mesh-reset{display:flex;justify-content:flex-end;padding:8px 16px;border-bottom:1px solid #e8eaf0}
  .mesh-heading{padding:12px 16px 4px;font-size:11px;font-weight:600;color:#5a6178;border-top:1px solid #e8eaf0}
  .mesh-advanced{border-top:1px solid #e8eaf0}.mesh-advanced summary{padding:12px 16px;font-size:11px;font-weight:600;color:#5a6178;cursor:pointer}
  .wake-help { color: var(--muted, #64748b); font-size: 13px; line-height: 1.6; margin: 8px 16px 16px; }
  .mcp-card{margin:14px 0}.mcp-card button{white-space:nowrap;flex-shrink:0}.mcp-card .sample p{font-size:11px;line-height:1.5;word-break:break-word}.mcp-card .sample p.mcp-ok{color:#1a9d63}.mcp-card .sample p.mcp-bad{color:#c2410c}
  :global {
  :global(*){box-sizing:border-box} :global(html,body,#app){margin:0;width:100%;height:100%;overflow:hidden}
  :global(body){font-family:-apple-system,BlinkMacSystemFont,"Segoe UI","Microsoft YaHei UI",sans-serif;background:#f4f5f9;color:#1e2235;-webkit-font-smoothing:antialiased}
  button,select,input{font:inherit}.shell{height:100%;min-height:0;display:grid;grid-template-columns:200px 1fr;background:radial-gradient(circle at 75% 0,#dde3ff 0,transparent 36%),#f4f5f9}
  aside{padding:20px 12px 16px;border-right:1px solid #e2e5ed;background:#ffffff;display:flex;flex-direction:column}.brand{display:flex;gap:10px;align-items:center;padding:0 8px 18px}
  .logo{width:34px;height:34px;border-radius:10px;display:grid;place-items:center;background:linear-gradient(145deg,#859bff,#7465e7);font-size:12px;font-weight:800;box-shadow:0 6px 18px #6174ff35;color:#fff}
  h1,h2,h3,p{margin:0}.brand h1{font-size:14px;color:#1e2235}.brand p,header p{font-size:10px;color:#6a7185;margin-top:3px}nav{display:flex;flex-direction:column;gap:3px}nav button{border:0;background:transparent;color:#5a6178;padding:8px 10px;border-radius:8px;text-align:left;cursor:pointer;display:flex;gap:10px;align-items:center;font-size:12px}nav button span{width:18px;text-align:center;color:#8890a8;font-size:13px}nav button:hover{background:#0000000a;color:#2a2f42}nav button.active{background:#788cff18;color:#3a4566;box-shadow:inset 0 0 0 1px #8294ff30}nav button.active span{color:#7080ff}.immediate{margin-top:auto;padding:10px;font-size:9px;line-height:1.5;color:#939aab}
  main{min-width:0;min-height:0;height:100%;display:grid;grid-template-rows:58px minmax(0,1fr) 52px;overflow:hidden}header{padding:14px 28px;border-bottom:1px solid #e2e5ed;display:flex;align-items:center}header h2{font-size:17px;color:#1e2235}.content{min-height:0;padding:18px 28px;overflow:auto;overscroll-behavior:contain}.card{max-width:680px;border:1px solid #e2e5ed;border-radius:12px;background:#ffffff;overflow:hidden;box-shadow:0 3px 14px #0000000a}
  .field{min-height:46px;padding:9px 16px;display:flex;align-items:center;justify-content:space-between;gap:20px;border-bottom:1px solid #e8eaf0}.field:last-child{border-bottom:0}.field-label{font-size:12px;color:#2a2f42}.field small{display:block;color:#7a8298;margin-top:3px;font-size:10px;font-weight:500}.field-hint{display:block;color:#9aa3b8;margin-top:3px;font-size:10px;font-style:normal;line-height:1.4}.control{min-width:220px;display:flex;justify-content:flex-end}
  select,input[type=text]{width:220px;border:1px solid #d4d8e0;background:#ffffff;color:#1e2235;border-radius:7px;padding:6px 10px;outline:none;font-size:12px}select:focus,input:focus{border-color:#7589f4}input[type=range]{width:220px;accent-color:#7589f4}input[type=color]{width:44px;height:26px;border:1px solid #d4d8e0;border-radius:7px;padding:2px;background:#fff;cursor:pointer}.toggle{width:38px;height:22px;padding:2px;border:0;border-radius:18px;background:#d4d8e0;cursor:pointer;transition:.15s}.toggle span{display:block;width:18px;height:18px;border-radius:50%;background:#ffffff;transition:.15s;box-shadow:0 1px 3px #00000030}.toggle.on{background:#7589f4}.toggle.on span{transform:translateX(16px);background:white}
  button.primary,button.secondary,button.ghost{border-radius:7px;padding:6px 12px;cursor:pointer;border:1px solid transparent;color:#1e2235;font-size:12px}button.primary{background:#7589f4;color:#fff}button.primary:hover{background:#6478e8}button.primary:disabled{opacity:.4;cursor:default}button.secondary{background:#f0f2f8;border-color:#d4d8e0;color:#1e2235}button.secondary:disabled{opacity:.5;cursor:default}button:focus-visible{outline:2px solid #6478e8;outline-offset:3px}button.secondary:hover{background:#e8eaf2}button.ghost{background:transparent;border-color:#d4d8e0;color:#5a6178}button.ghost:hover{background:#0000000a}.danger{color:#e53e5c!important}.working{color:#c99700!important}
  footer{min-height:52px;border-top:1px solid #e2e5ed;padding:10px 28px;display:flex;gap:8px;align-items:center;justify-content:flex-end;background:#ffffff;position:relative;z-index:2}.message{margin-right:auto;color:#1a9d63;font-size:11px}.message .error{color:#e53e5c}
  .voice-field{border-bottom:1px solid #e8eaf0}.voice-field .field{border:0;padding-bottom:5px}.voice-control{display:flex;align-items:center;gap:6px}.voice-control select{width:165px}.preview-button{width:84px;min-width:84px;max-width:84px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;border:1px solid #d4d8e0;background:#f0f2f8;color:#1e2235;border-radius:7px;padding:6px 6px;cursor:pointer;font-size:11px}.preview-button:hover{background:#e8eaf2}.preview-button:disabled{opacity:.45;cursor:default}.check{display:flex;justify-content:flex-end;align-items:center;gap:6px;padding:0 16px 9px;color:#7a8298;font-size:10px}.check input{accent-color:#7589f4}.asset-grid{display:grid;grid-template-columns:1fr 1fr;gap:0}.asset{padding:18px;text-align:center}.asset+ .asset{border-left:1px solid #e2e5ed}.preview{width:84px;height:84px;margin:0 auto 12px;border-radius:18px;background:linear-gradient(145deg,#f0f2f8,#e8eaf2);border:1px solid #d4d8e0;display:grid;place-items:center;overflow:hidden;color:#7589f4;font-weight:800}.preview img{width:100%;height:100%;object-fit:cover}.asset h3{font-size:13px;color:#1e2235}.asset p{height:32px;margin:5px 0 10px;color:#7a8298;font-size:10px;line-height:1.5}.asset button+button{margin-left:6px}
  .wake-words{padding:12px 16px;border-top:1px solid #e8eaf0}.wake-label{display:block;font-size:12px;font-weight:600;color:#1e2235;margin-bottom:8px}.wake-tags{display:flex;flex-wrap:wrap;gap:6px;padding:0 16px 16px}.wake-tag{display:inline-flex;align-items:center;gap:4px;background:#eef1f7;border:1px solid #dde2ec;color:#3a4156;font-family:inherit;font-size:11px;font-weight:500;padding:4px 10px;border-radius:14px;cursor:pointer}
.wake-tag:hover{background:#e2e7f1;border-color:#c8d0e0}
.wake-tag.pending-delete{opacity:.5;text-decoration:line-through}
.wake-del{display:inline-flex;align-items:center;justify-content:center;width:16px;height:16px;padding:0;border:none;background:transparent;color:#8a91a6;font-size:14px;line-height:1;border-radius:8px;cursor:pointer;text-decoration:none}
.wake-del:hover{background:#dce0ea;color:#c0392b}
.wake-empty{margin:0;font-size:11px;color:#8a91a6}.sample{padding:16px;display:flex;align-items:center;justify-content:space-between;gap:16px}.sample strong{font-size:12px;color:#1e2235}.sample strong :global(svg){vertical-align:-2px}.sample p{font-size:10px;color:#7a8298;margin-top:4px}.actions{display:flex;gap:6px;flex-wrap:wrap;justify-content:flex-end}.center{height:100%;display:grid;place-items:center;color:#8e97aa}.spinner{width:22px;height:22px;border:2px solid #d4d8e0;border-top-color:#7589f4;border-radius:50%;animation:spin .8s linear infinite}@keyframes spin{to{transform:rotate(360deg)}}.error{color:#e53e5c}
  .error-state{align-content:center;justify-items:center;gap:12px;padding:24px;text-align:center}.error-state p{max-width:480px;line-height:1.5}
  @media(max-width:740px){.shell{grid-template-columns:170px 1fr}.content,header,footer{padding-left:18px;padding-right:18px}.field{gap:12px}.control,select,input[type=range]{min-width:0;width:190px}.asset-grid{grid-template-columns:1fr}.asset+.asset{border-left:0;border-top:1px solid #e2e5ed}}
  }
  .pairing{padding:16px;display:flex;align-items:center;gap:20px}.pairing p{font-size:11px;color:#7a8298;margin:0 0 8px}
  .pairing .pair-intro{margin:0;flex:1;font-size:13px}
  .pair-qr{flex:none;width:200px;height:200px}.pair-qr :global(svg){display:block;width:100%;height:100%}
</style>
