// Simple i18n: UI language derived from the primary TTS voice setting

type LangKey = 'zh' | 'en' | 'ja' | 'ko' | 'fr' | 'de' | 'es';

interface Strings {
  hint: string;
  hintWake: string;
  talk: string;
  talkDouble: string;
  inputPlaceholder: string;
  inputBusy: string;
  settings: string;
  general: string;
  voice: string;
  apiUrl: string;
  volume: string;
  skin: string;
  primaryLang: string;
  aux1Lang: string;
  aux2Lang: string;
  audioFormat: string;
  fixedLang: string;
  avatar: string;
  clearChat: string;
  mute: string;
  unmute: string;
  exit: string;
  close: string;
  save: string;
  cancel: string;
  autoDetectHint: string;
  connection: string;
  appearance: string;
  defaultOption: string;
  upload: string;
  clickToUpload: string;
  supportedFormats: string;
  removeAvatar: string;
  defaultAvatarHint: string;
  none: string;
  wavLossless: string;
  mp3Compact: string;
  ariaSettings: string;
  ariaCloseSettings: string;
  ariaAvatar: string;
  ariaVolume: string;
  breakConfirmTitle: string;
  breakConfirmBreak: string;
  breakConfirmContinue: string;
  language: string;
  uiLang: string;
  uiLangAuto: string;
  hotkey: string;
  recordKey: string;
  capturingKey: string;
  applyingKey: string;
  doubleClickRecord: string;
  voiceOutput: string;
  animAvatar: string;
}

const translations: Record<string, Strings> = {
  zh: {
    hint: '{talk}',
    hintWake: '说出唤醒词唤醒我，或{talk}',
    talk: '按下 {key} 说话，再按一次结束',
    talkDouble: '双击 {key} 说话，再双击结束',
    inputPlaceholder: '输入消息…',
    inputBusy: '处理中…',
    settings: '设置',
    general: '通用',
    voice: '语音',
    apiUrl: '接口地址',
    volume: '音量',
    skin: '皮肤',
    primaryLang: '主语言',
    aux1Lang: '辅助语言 1',
    aux2Lang: '辅助语言 2',
    audioFormat: '音频格式',
    fixedLang: '固定',
    avatar: '头像',
    clearChat: '清空对话',
    mute: '静音',
    unmute: '取消静音',
    exit: '退出',
    close: '关闭',
    save: '保存',
    cancel: '取消',
    autoDetectHint: '自动检测回复语言，匹配对应声音',
    connection: '连接',
    appearance: '外观',
    defaultOption: '默认',
    upload: '上传',
    clickToUpload: '点击上传头像',
    supportedFormats: '支持 JPG、PNG、GIF、WebP',
    removeAvatar: '移除头像',
    defaultAvatarHint: '未设置时显示默认角色',
    none: '（无）',
    wavLossless: 'WAV（无损）',
    mp3Compact: 'MP3（体积小）',
    ariaSettings: '设置',
    ariaCloseSettings: '关闭设置',
    ariaAvatar: '头像',
    ariaVolume: '音量',
    breakConfirmTitle: '当前对话还在进行中，是否打断？',
    breakConfirmBreak: '打断',
    breakConfirmContinue: '继续等待',
    language: '语言',
    uiLang: '界面语言',
    uiLangAuto: '自动（跟随语音）',
    hotkey: '快捷键',
    recordKey: '录音键',
    capturingKey: '按下快捷键…',
    applyingKey: '按键更换中…',
    doubleClickRecord: '双击录音',
    voiceOutput: '语音输出',
    animAvatar: '动画头像（思考/说话）',
  },
  en: {
    hint: '{talk}',
    hintWake: 'Say the wake word to wake me. {talk}',
    talk: 'Press {key} to talk, press again to stop',
    talkDouble: 'Double-click {key} to talk, double-click again to stop',
    inputPlaceholder: 'Type a message…',
    inputBusy: 'Processing…',
    settings: 'Settings',
    general: 'General',
    voice: 'Voice',
    apiUrl: 'API URL',
    volume: 'Volume',
    skin: 'Skin',
    primaryLang: 'Primary',
    aux1Lang: 'Auxiliary 1',
    aux2Lang: 'Auxiliary 2',
    audioFormat: 'Audio Format',
    fixedLang: 'Lock',
    avatar: 'Avatar',
    clearChat: 'Clear Chat',
    mute: 'Mute',
    unmute: 'Unmute',
    exit: 'Exit',
    close: 'Close',
    save: 'Save',
    cancel: 'Cancel',
    autoDetectHint: 'Auto-detect response language, match voice',
    connection: 'Connection',
    appearance: 'Appearance',
    defaultOption: 'Default',
    upload: 'Upload',
    clickToUpload: 'Click to upload avatar',
    supportedFormats: 'Supports JPG, PNG, GIF, WebP',
    removeAvatar: 'Remove Avatar',
    defaultAvatarHint: 'Shows default character when not set',
    none: '(None)',
    wavLossless: 'WAV (Lossless)',
    mp3Compact: 'MP3 (Compact)',
    ariaSettings: 'Settings',
    ariaCloseSettings: 'Close settings',
    ariaAvatar: 'Avatar',
    ariaVolume: 'Volume',
    breakConfirmTitle: 'A conversation is still in progress. Interrupt it?',
    breakConfirmBreak: 'Interrupt',
    breakConfirmContinue: 'Keep waiting',
    language: 'Language',
    uiLang: 'UI Language',
    uiLangAuto: 'Auto (from voice)',
    hotkey: 'Hotkey',
    recordKey: 'Record Key',
    capturingKey: 'Press a key…',
    applyingKey: 'Applying…',
    doubleClickRecord: 'Double-Click Record',
    voiceOutput: 'Voice Output',
    animAvatar: 'Animated Avatar (thinking/speaking)',
  },
  ja: {
    hint: '{talk}',
    hintWake: 'ウェイクワードで起動、または{talk}',
    talk: '{key}キーで話す、もう一度で終了',
    talkDouble: '{key}キーをダブルクリックで話す、もう一度ダブルクリックで終了',
    inputPlaceholder: 'メッセージを入力…',
    inputBusy: '処理中…',
    settings: '設定',
    general: '一般',
    voice: '音声',
    apiUrl: 'API URL',
    volume: '音量',
    skin: 'スキン',
    primaryLang: 'メイン言語',
    aux1Lang: 'サブ言語 1',
    aux2Lang: 'サブ言語 2',
    audioFormat: '音声形式',
    fixedLang: '固定',
    avatar: 'アバター',
    clearChat: '履歴クリア',
    mute: 'ミュート',
    unmute: 'ミュート解除',
    exit: '終了',
    close: '閉じる',
    save: '保存',
    cancel: 'キャンセル',
    autoDetectHint: '応答言語を自動検出し、音声をマッチング',
    connection: '接続',
    appearance: '外観',
    defaultOption: 'デフォルト',
    upload: 'アップロード',
    clickToUpload: 'クリックしてアバターをアップロード',
    supportedFormats: 'JPG、PNG、GIF、WebP対応',
    removeAvatar: 'アバターを削除',
    defaultAvatarHint: '未設定時はデフォルトキャラクターを表示',
    none: '（なし）',
    wavLossless: 'WAV（ロスレス）',
    mp3Compact: 'MP3（コンパクト）',
    ariaSettings: '設定',
    ariaCloseSettings: '設定を閉じる',
    ariaAvatar: 'アバター',
    ariaVolume: '音量',
    breakConfirmTitle: '会話がまだ進行中です。中断しますか？',
    breakConfirmBreak: '中断',
    breakConfirmContinue: '待つ',
    language: '言語',
    uiLang: 'UI言語',
    uiLangAuto: '自動（音声から）',
    hotkey: 'ホットキー',
    recordKey: '録音キー',
    capturingKey: 'キーを押して…',
    applyingKey: '適用中…',
    doubleClickRecord: 'ダブルクリック録音',
    voiceOutput: '音声出力',
    animAvatar: 'アニメーションアバター（思考/発話）',
  },
  ko: {
    hint: '{talk}',
    hintWake: '호출어로 깨우기, 또는 {talk}',
    talk: '{key} 키를 눌러 말하기, 다시 눌러 끝내기',
    talkDouble: '{key} 키를 더블클릭해 말하기, 다시 더블클릭해 끝내기',
    inputPlaceholder: '메시지 입력…',
    inputBusy: '처리 중…',
    settings: '설정',
    general: '일반',
    voice: '음성',
    apiUrl: 'API URL',
    volume: '볼륨',
    skin: '스킨',
    primaryLang: '기본 언어',
    aux1Lang: '보조 언어 1',
    aux2Lang: '보조 언어 2',
    audioFormat: '오디오 형식',
    fixedLang: '고정',
    avatar: '아바타',
    clearChat: '대화 지우기',
    mute: '음소거',
    unmute: '음소거 해제',
    exit: '종료',
    close: '닫기',
    save: '저장',
    cancel: '취소',
    autoDetectHint: '응답 언어 자동 감지, 음성 매칭',
    connection: '연결',
    appearance: '외관',
    defaultOption: '기본',
    upload: '업로드',
    clickToUpload: '클릭하여 아바타 업로드',
    supportedFormats: 'JPG, PNG, GIF, WebP 지원',
    removeAvatar: '아바타 제거',
    defaultAvatarHint: '설정하지 않으면 기본 캐릭터 표시',
    none: '(없음)',
    wavLossless: 'WAV (무손실)',
    mp3Compact: 'MP3 (작은 크기)',
    ariaSettings: '설정',
    ariaCloseSettings: '설정 닫기',
    ariaAvatar: '아바타',
    ariaVolume: '볼륨',
    breakConfirmTitle: '대화가 아직 진행 중입니다. 중단하시겠습니까?',
    breakConfirmBreak: '중단',
    breakConfirmContinue: '계속 기다리기',
    language: '언어',
    uiLang: 'UI 언어',
    uiLangAuto: '자동 (음성에서)',
    hotkey: '단축키',
    recordKey: '녹음 키',
    capturingKey: '키를 누르세요…',
    applyingKey: '적용 중…',
    doubleClickRecord: '더블클릭 녹음',
    voiceOutput: '음성 출력',
    animAvatar: '애니메이션 아바타 (생각/말하기)',
  },
  fr: {
    hint: '{talk}',
    hintWake: 'Dites le mot d’activation pour me réveiller. {talk}',
    talk: 'Appuyez sur {key} pour parler, puis à nouveau pour arrêter',
    talkDouble: 'Double-cliquez sur {key} pour parler, puis à nouveau pour arrêter',
    inputPlaceholder: 'Saisissez un message…', inputBusy: 'Traitement…', settings: 'Réglages',
    general: 'Général', voice: 'Voix', apiUrl: 'URL API', volume: 'Volume', skin: 'Thème',
    primaryLang: 'Principale', aux1Lang: 'Auxiliaire 1', aux2Lang: 'Auxiliaire 2',
    audioFormat: 'Format audio', fixedLang: 'Verrouiller', avatar: 'Avatar',
    clearChat: 'Effacer la conversation', mute: 'Muet', unmute: 'Réactiver', exit: 'Quitter',
    close: 'Fermer', save: 'Enregistrer', cancel: 'Annuler',
    autoDetectHint: 'Détecter la langue et choisir la voix automatiquement',
    connection: 'Connexion', appearance: 'Apparence', defaultOption: 'Par défaut',
    upload: 'Importer', clickToUpload: 'Cliquer pour importer un avatar',
    supportedFormats: 'JPG, PNG, GIF et WebP', removeAvatar: 'Supprimer l’avatar',
    defaultAvatarHint: 'Le personnage par défaut sera utilisé', none: 'Aucune',
    wavLossless: 'WAV (sans perte)', mp3Compact: 'MP3 (compact)', ariaSettings: 'Réglages',
    ariaCloseSettings: 'Fermer les réglages', ariaAvatar: 'Avatar', ariaVolume: 'Volume',
    breakConfirmTitle: 'Une conversation est en cours. L’interrompre ?',
    breakConfirmBreak: 'Interrompre', breakConfirmContinue: 'Continuer à attendre',
    language: 'Langue', uiLang: 'Langue de l’interface', uiLangAuto: 'Automatique',
    hotkey: 'Raccourci', recordKey: 'Touche d’enregistrement',
    capturingKey: 'Appuyez sur une touche…', applyingKey: 'Application…',
    doubleClickRecord: 'Double-clic pour enregistrer', voiceOutput: 'Sortie vocale',
    animAvatar: 'Avatar animé (réflexion/parole)',
  },
  de: {
    hint: '{talk}',
    hintWake: 'Sag das Aktivierungswort, um mich zu wecken. {talk}',
    talk: '{key} zum Sprechen drücken, erneut zum Beenden',
    talkDouble: '{key} zum Sprechen doppelt drücken, erneut doppelt zum Beenden',
    inputPlaceholder: 'Nachricht eingeben…', inputBusy: 'Verarbeitung…', settings: 'Einstellungen',
    general: 'Allgemein', voice: 'Stimme', apiUrl: 'API-URL', volume: 'Lautstärke', skin: 'Design',
    primaryLang: 'Hauptstimme', aux1Lang: 'Zusatzstimme 1', aux2Lang: 'Zusatzstimme 2',
    audioFormat: 'Audioformat', fixedLang: 'Festlegen', avatar: 'Avatar',
    clearChat: 'Gespräch löschen', mute: 'Stumm', unmute: 'Ton an', exit: 'Beenden',
    close: 'Schließen', save: 'Speichern', cancel: 'Abbrechen',
    autoDetectHint: 'Antwortsprache erkennen und passende Stimme wählen',
    connection: 'Verbindung', appearance: 'Darstellung', defaultOption: 'Standard',
    upload: 'Hochladen', clickToUpload: 'Avatar hochladen',
    supportedFormats: 'JPG, PNG, GIF und WebP', removeAvatar: 'Avatar entfernen',
    defaultAvatarHint: 'Standardfigur wird angezeigt', none: 'Keine',
    wavLossless: 'WAV (verlustfrei)', mp3Compact: 'MP3 (kompakt)', ariaSettings: 'Einstellungen',
    ariaCloseSettings: 'Einstellungen schließen', ariaAvatar: 'Avatar', ariaVolume: 'Lautstärke',
    breakConfirmTitle: 'Ein Gespräch läuft noch. Unterbrechen?',
    breakConfirmBreak: 'Unterbrechen', breakConfirmContinue: 'Weiter warten',
    language: 'Sprache', uiLang: 'Oberflächensprache', uiLangAuto: 'Automatisch',
    hotkey: 'Hotkey', recordKey: 'Aufnahmetaste', capturingKey: 'Taste drücken…',
    applyingKey: 'Wird angewendet…', doubleClickRecord: 'Doppelklick-Aufnahme',
    voiceOutput: 'Sprachausgabe', animAvatar: 'Animierter Avatar (Denken/Sprechen)',
  },
  es: {
    hint: '{talk}',
    hintWake: 'Di la palabra de activación para despertarme. {talk}',
    talk: 'Pulsa {key} para hablar y otra vez para terminar',
    talkDouble: 'Haz doble clic en {key} para hablar y otra vez para terminar',
    inputPlaceholder: 'Escribe un mensaje…', inputBusy: 'Procesando…', settings: 'Ajustes',
    general: 'General', voice: 'Voz', apiUrl: 'URL de API', volume: 'Volumen', skin: 'Tema',
    primaryLang: 'Principal', aux1Lang: 'Auxiliar 1', aux2Lang: 'Auxiliar 2',
    audioFormat: 'Formato de audio', fixedLang: 'Fijar', avatar: 'Avatar',
    clearChat: 'Borrar conversación', mute: 'Silenciar', unmute: 'Activar sonido', exit: 'Salir',
    close: 'Cerrar', save: 'Guardar', cancel: 'Cancelar',
    autoDetectHint: 'Detectar el idioma y elegir la voz automáticamente',
    connection: 'Conexión', appearance: 'Apariencia', defaultOption: 'Predeterminado',
    upload: 'Subir', clickToUpload: 'Haz clic para subir un avatar',
    supportedFormats: 'JPG, PNG, GIF y WebP', removeAvatar: 'Eliminar avatar',
    defaultAvatarHint: 'Se mostrará el personaje predeterminado', none: 'Ninguna',
    wavLossless: 'WAV (sin pérdida)', mp3Compact: 'MP3 (compacto)', ariaSettings: 'Ajustes',
    ariaCloseSettings: 'Cerrar ajustes', ariaAvatar: 'Avatar', ariaVolume: 'Volumen',
    breakConfirmTitle: 'Hay una conversación en curso. ¿Interrumpirla?',
    breakConfirmBreak: 'Interrumpir', breakConfirmContinue: 'Seguir esperando',
    language: 'Idioma', uiLang: 'Idioma de la interfaz', uiLangAuto: 'Automático',
    hotkey: 'Tecla rápida', recordKey: 'Tecla de grabación', capturingKey: 'Pulsa una tecla…',
    applyingKey: 'Aplicando…', doubleClickRecord: 'Doble clic para grabar',
    voiceOutput: 'Salida de voz', animAvatar: 'Avatar animado (pensando/hablando)',
  },
};

// Fallback to zh for unsupported languages
const TRANSLATIONS: Record<string, Strings> = { ...translations };

export function langFromVoice(voice: string): LangKey {
  const code = voice.split('-')[0];
  if (code in TRANSLATIONS) return code as LangKey;
  return 'zh';
}

export function t(voice: string): Strings {
  const lang = langFromVoice(voice);
  return TRANSLATIONS[lang] ?? TRANSLATIONS.zh;
}

/** Resolve effective UI lang: explicit ui_lang overrides voice-derived lang. */
export function resolveLang(uiLang: string, voice: string): LangKey {
  if (uiLang && uiLang in TRANSLATIONS) return uiLang as LangKey;
  return langFromVoice(voice);
}

/** Translate by explicit lang key (used with settings.ui_lang). */
export function tLang(lang: string): Strings {
  const lk = (lang && lang in TRANSLATIONS) ? lang as LangKey : 'en';
  return TRANSLATIONS[lk] ?? TRANSLATIONS.zh;
}

/** Idle dialog hint, matching how the user can currently start talking. */
export function idleHint(s: { ui_lang: string; hotkey_name: string; double_click_to_record: boolean; wake_word_enabled: boolean; wake_phrase: string }): string {
  const tr = tLang(s.ui_lang);
  // Mention the wake word without revealing it.
  const template = s.wake_word_enabled && s.wake_phrase.trim() ? tr.hintWake : tr.hint;
  return template
    .replace('{talk}', s.double_click_to_record ? tr.talkDouble : tr.talk)
    .replace('{key}', () => s.hotkey_name);
}

/** Conversation labels by explicit lang key. */
export function convLabelsLang(lang: string): ConversationLabels {
  const lk = (lang && lang in CONVERSATION_LABELS) ? lang as LangKey : 'zh';
  return CONVERSATION_LABELS[lk] ?? CONVERSATION_LABELS.zh;
}

// ── Continuous-conversation UI labels (per LangKey; covers all 7 supported) ──
export interface ConversationLabels {
  continuousMode: string;
  silenceTimeout: string;
  skipInterruptConfirm: string;
  silenceSecondsSuffix: (n: number) => string;
  pauseTolerance: string;
  pauseToleranceMsSuffix: (n: number) => string;
  micSensitivity: string;
  micSensitivitySuffix: (v: number) => string;
  bargeInSensitivity: string;
  bargeInSensitivitySuffix: (v: number) => string;
  bargeInToggle: string;
  bargeInHint: string;
  voiceListening: string;
  /** Seconds left before the current utterance is sent automatically. */
  voiceListeningLeft: (seconds: number) => string;
  /** First-launch venv bootstrap header, e.g. "🛠 语音环境准备中…" */
  voiceSetupInstalling: string;
  /** Per-phase label for setup detail */
  voiceSetupPhase: (phase: string) => string;
  /** Toast shown when user presses hotkey while venv install is still running */
  voiceSetupNotReady: string;
  /** Setup failed message prefix */
  voiceSetupError: string;
  // ── Phase B + C: wake word + wake-word sample verification (ENH-C5) ──
  wakeWordLabel: string;
  wakeWordHint: string;
  wakeWordThreshold: string;
  wakeWordModel: string;
  speakerVerificationLabel: string;
  speakerVerificationHint: string;
  enrollSpeakerButton: string;
  enrollRecordingCountdown: (secondsLeft: number) => string;
  enrollPhraseHint: string;
  enrollRenameAction: (name: string) => string;
  enrollSuccess: (confidence: number) => string;
  enrollFailedTooQuiet: (rmsDbfs?: number) => string;
  speakerRejectedToast: string;
  waitingForWakeCaption: string;
  verifyingSpeakerCaption: string;
  wakeNeedsPhrase: string;
  wakeNeedsModel: string;
  wakeStartFailed: (msg: string) => string;
  // ── Status strip (replaces the chat input row) ──
  statusSubagent: (running: number) => string;
  statusTurn: (elapsed: string, steps: number) => string;
  statusComputer: string;
  statusSpeech: string;
  statusSpeechHint: string;
  // ── Main window / phone: thinking and tool steps ──
  thinkingStep: string;
  toolStep: (tool: string) => string;
  executingStep: string;
  compactingStep: string;
  // ── Main window errors ──
  requestFailed: (err: string) => string;
  conversationStartFailed: (err: string) => string;
  recordStartFailed: (err: string) => string;
  recordStopFailed: (err: string) => string;
  sttEmpty: string;
  sttFailed: (err: string) => string;
  bridgeNoReply: string;
  bridgeFailed: (err: string) => string;
  // ── Accessibility permission guide ──
  a11yTitle: string;
  a11yPath: string;
  a11yAction: string;
  gotIt: string;
  // ── Computer-action approval (ComputerApproval.svelte) ──
  approvalDialog: string;
  approvalTitle: string;
  approvalNoDetails: string;
  approvalOnce: string;
  approvalSession: string;
  approvalAlways: string;
  approvalDeny: string;
  // ── Right-click menu ──
  menuClear: string;
  menuMute: string;
  menuUnmute: string;
  menuQuit: string;
  // ── Chat panel / avatar ──
  collapse: string;
  collapseChat: string;
  expandChat: string;
  avatarStatus: (state: string) => string;
  characterStatus: (state: string) => string;
  avatarAlt: string;
  // ── Phone page (mobile/) ──
  mobileSttPlaceholder: string;
  mobileToolsPlaceholder: string;
  moveToDesktop: string;
  moveToDesktopConfirm: string;
  cameraOpen: string;
  cameraClose: string;
  cameraViewfinder: string;
  cameraFlip: string;
  cameraFlipShort: string;
  pageChat: string;
  pageTools: string;
  parkedTitle: string;
  parkedHint: string;
  parkedSwitching: string;
  parkedTakeOver: string;
  parkedFailed: string;
  // ── Phone page connection notices (ipc.ts) ──
  noticeDisconnected: string;
  noticeReplaced: string;
  noticeUnreachable: string;
}

function fmtSeconds(ms: number): string {
  return (ms / 1000).toFixed(1);
}

export const CONVERSATION_LABELS: Record<LangKey, ConversationLabels> = {
  zh: {
    continuousMode: '连续对话模式',
    silenceTimeout: '静默退出秒数',
    skipInterruptConfirm: '打断时跳过确认',
    silenceSecondsSuffix: (n) => `${n}秒`,
    pauseTolerance: '停顿容忍度',
    pauseToleranceMsSuffix: (ms) => `${fmtSeconds(ms)}秒`,
    micSensitivity: '麦克风灵敏度',
    micSensitivitySuffix: (v) => v <= 0.008 ? '高(离麦克风远)' : v <= 0.014 ? '中' : '低(离麦克风近/嘈杂)',
    bargeInSensitivity: '打断灵敏度',
    bargeInSensitivitySuffix: (v) => v.toFixed(2) + ' ' + (v <= 0.03 ? '高(容易打断)' : v <= 0.06 ? '中' : '低(不易打断)'),
    bargeInToggle: '允许打断回答',
    bargeInHint: '麦克风听到持续声音就会打断AI回复。数值越大，需要越大声才能打断。笔记本内置麦克风建议 0.04；台式机/外接音箱建议 0.06~0.08；如果频繁误触发请调高。',
    voiceListening: '听着…',
    voiceListeningLeft: (n) => `听着… 这句还能说 ${n} 秒`,
    voiceSetupInstalling: '🛠 语音环境准备中（首次启动约 3-10 分钟）',
    voiceSetupPhase: (p) => p === 'creating-venv' ? '创建虚拟环境' : p === 'upgrading-pip' ? '升级 pip' : p === 'installing-deps' ? '下载安装依赖' : p === 'starting-service' ? '启动语音服务(首次需下载语音模型)' : p,
    voiceSetupNotReady: '语音环境准备中，请稍候…',
    voiceSetupError: '⚠ 语音环境安装失败',
    wakeWordLabel: '唤醒词激活',
    wakeWordHint: '说 "hey jarvis" 开启对话',
    wakeWordThreshold: '唤醒灵敏度',
    wakeWordModel: '唤醒模型',
    speakerVerificationLabel: '唤醒词录制',
    speakerVerificationHint: '录制唤醒词样本，仅匹配样本的声音才能唤醒',
    enrollSpeakerButton: '录制唤醒词',
    enrollRecordingCountdown: (s) => `请说话…（剩余 ${s}s）`,
    enrollPhraseHint: '说你的唤醒词即可，例如："Hey Jarvis"',
    enrollRenameAction: (n) => `当前样本：${n} · 改名`,
    enrollSuccess: (c) => `唤醒词样本保存成功，相似度 ${(c * 100).toFixed(0)}%`,
    enrollFailedTooQuiet: (d) => d !== undefined
      ? `声音太轻（${d.toFixed(1)} dBFS，需 ≥ -45）— 请靠近麦克风或提高系统输入电平`
      : '声音太轻，请靠近麦克风再试',
    speakerRejectedToast: '唤醒词不匹配',
    waitingForWakeCaption: '等待唤醒词…',
    verifyingSpeakerCaption: '验证唤醒词中…',
    wakeNeedsPhrase: '⚠ 唤醒未启动：请在设置 → 唤醒词 中填写目标唤醒词',
    wakeNeedsModel: '⚠ 唤醒未启动：请在设置 → 唤醒词 中下载离线唤醒模型',
    wakeStartFailed: (m) => `⚠ 唤醒启动失败：${m}`,
    statusSubagent: (n) => (n > 0 ? `子代理 · 后台 ${n} 个` : '子代理'),
    statusTurn: (t, n) => `工作中 · ${t} · ${n} 步`,
    statusComputer: '电脑工具',
    statusSpeech: '语音侦测',
    statusSpeechHint: '侦测到你说话时闪红光',
    thinkingStep: '🤔 正在思考...',
    toolStep: (n) => `🔧 正在使用 ${n}...`,
    executingStep: '🔧 正在执行操作...',
    compactingStep: '🗜️ 正在整理之前的对话，可能要一两分钟…',
    requestFailed: (e) => `请求未完成: ${e}`,
    conversationStartFailed: (e) => `连续对话启动失败: ${e}`,
    recordStartFailed: (e) => `录音启动失败: ${e}`,
    recordStopFailed: (e) => `录音停止失败: ${e}`,
    sttEmpty: '语音识别结果为空，请重试',
    sttFailed: (e) => `语音识别失败: ${e}`,
    bridgeNoReply: '暂时还没有收到 Hermes 回推',
    bridgeFailed: (e) => `Hermes 转发失败: ${e}`,
    a11yTitle: '需要辅助功能权限',
    a11yPath: '🍎 左上角苹果菜单 → 系统设置 → 隐私与安全性 → 辅助功能',
    a11yAction: '在右侧列表中找到 Pocket Agent 并打开开关，然后重启应用',
    gotIt: '我知道了',
    approvalDialog: '操作确认',
    approvalTitle: 'Hermes 请求执行操作',
    approvalNoDetails: '未提供操作说明',
    approvalOnce: '本次允许',
    approvalSession: '本会话允许',
    approvalAlways: '始终允许',
    approvalDeny: '拒绝',
    menuClear: '清空对话',
    menuMute: '静音',
    menuUnmute: '取消静音',
    menuQuit: '退出',
    collapse: '收起',
    collapseChat: '收起聊天窗口',
    expandChat: '展开对话',
    avatarStatus: (s) => `Pocket Agent — 状态: ${s}`,
    characterStatus: (s) => `Pocket Agent 角色 — 当前状态: ${s}`,
    avatarAlt: '头像',
    mobileSttPlaceholder: '你说的话会显示在这里',
    mobileToolsPlaceholder: '工具和思考过程会显示在这里',
    moveToDesktop: '移到电脑',
    moveToDesktopConfirm: '再点一次移到电脑',
    cameraOpen: '打开相机',
    cameraClose: '关闭相机',
    cameraViewfinder: '相机取景',
    cameraFlip: '切换前后摄像头',
    cameraFlipShort: '翻转',
    pageChat: '对话',
    pageTools: '工具和理由',
    parkedTitle: 'PA 在电脑上',
    parkedHint: '要在手机上继续，点下面的按钮',
    parkedSwitching: '正在切回…',
    parkedTakeOver: '切回手机',
    parkedFailed: '没有切回来，请再试一次',
    noticeDisconnected: '与 Pocket Agent 的连接已断开，正在重连…',
    noticeReplaced: 'Pocket Agent 已在另一台设备上打开',
    noticeUnreachable: '无法连接 Pocket Agent(检查地址和 key),稍后重试…',
  },
  en: {
    continuousMode: 'Continuous Conversation',
    silenceTimeout: 'Silence Timeout',
    skipInterruptConfirm: 'Skip Interrupt Confirmation',
    silenceSecondsSuffix: (n) => `${n}s`,
    pauseTolerance: 'Pause Tolerance',
    pauseToleranceMsSuffix: (ms) => `${fmtSeconds(ms)}s`,
    micSensitivity: 'Mic Sensitivity',
    micSensitivitySuffix: (v) => v <= 0.008 ? 'High (far from mic)' : v <= 0.014 ? 'Medium' : 'Low (close/noisy)',
    bargeInSensitivity: 'Interrupt Sensitivity',
    bargeInSensitivitySuffix: (v) => v.toFixed(2) + ' ' + (v <= 0.03 ? 'High (easy)' : v <= 0.06 ? 'Medium' : 'Low (hard)'),
    bargeInToggle: 'Allow Interrupting Response',
    bargeInHint: 'Sustained sound above this threshold interrupts AI speech. Higher = harder to interrupt. Laptop built-in mic: 0.04. Desktop / external speakers: 0.06–0.08. Raise if false triggers occur.',
    voiceListening: 'Listening…',
    voiceListeningLeft: (n) => `Listening… ${n}s left for this sentence`,
    voiceSetupInstalling: '🛠 Setting up voice environment (first launch, 3-10 min)',
    voiceSetupPhase: (p) => p === 'creating-venv' ? 'creating virtualenv' : p === 'upgrading-pip' ? 'upgrading pip' : p === 'installing-deps' ? 'downloading dependencies' : p === 'starting-service' ? 'starting voice service (first run downloads speech models)' : p,
    voiceSetupNotReady: 'Voice setup in progress, please wait…',
    voiceSetupError: '⚠ Voice environment setup failed',
    wakeWordLabel: 'Wake Word',
    wakeWordHint: 'Say "hey jarvis" to start a conversation',
    wakeWordThreshold: 'Wake Sensitivity',
    wakeWordModel: 'Wake Model',
    speakerVerificationLabel: 'Wake Word Sample',
    speakerVerificationHint: 'Record a sample — only matching voice can trigger wake',
    enrollSpeakerButton: 'Record Wake Word',
    enrollRecordingCountdown: (s) => `Speak now… (${s}s left)`,
    enrollPhraseHint: 'Say your wake word — e.g. "Hey Jarvis"',
    enrollRenameAction: (n) => `Sample: ${n} · rename`,
    enrollSuccess: (c) => `Sample saved — similarity ${(c * 100).toFixed(0)}%`,
    enrollFailedTooQuiet: (d) => d !== undefined
      ? `Too quiet (${d.toFixed(1)} dBFS, need ≥ -45) — move closer or raise system input level`
      : 'Too quiet — move closer to the microphone and try again',
    speakerRejectedToast: 'Wake word not matched',
    waitingForWakeCaption: 'Waiting for wake word…',
    verifyingSpeakerCaption: 'Verifying wake word…',
    wakeNeedsPhrase: '⚠ Wake word off: set a wake phrase in Settings → Wake word',
    wakeNeedsModel: '⚠ Wake word off: download the offline wake model in Settings → Wake word',
    wakeStartFailed: (m) => `⚠ Wake word failed to start: ${m}`,
    statusSubagent: (n) => (n > 0 ? `Subagents · ${n} in background` : 'Subagents'),
    statusTurn: (t, n) => `Working · ${t} · ${n} ${n === 1 ? 'step' : 'steps'}`,
    statusComputer: 'Computer tools',
    statusSpeech: 'Speech detection',
    statusSpeechHint: 'Flashes red when it hears you speak',
    thinkingStep: '🤔 Thinking...',
    toolStep: (n) => `🔧 Using ${n}...`,
    executingStep: '🔧 Working on it...',
    compactingStep: '🗜️ Tidying up the earlier conversation, this may take a minute or two…',
    requestFailed: (e) => `Request failed: ${e}`,
    conversationStartFailed: (e) => `Couldn't start continuous conversation: ${e}`,
    recordStartFailed: (e) => `Couldn't start recording: ${e}`,
    recordStopFailed: (e) => `Couldn't stop recording: ${e}`,
    sttEmpty: 'No speech recognized, please try again',
    sttFailed: (e) => `Speech recognition failed: ${e}`,
    bridgeNoReply: 'No update from Hermes yet',
    bridgeFailed: (e) => `Hermes relay failed: ${e}`,
    a11yTitle: 'Accessibility permission required',
    a11yPath: '🍎 Apple menu (top left) → System Settings → Privacy & Security → Accessibility',
    a11yAction: 'Find Pocket Agent in the list on the right, turn it on, then restart the app',
    gotIt: 'Got it',
    approvalDialog: 'Action confirmation',
    approvalTitle: 'Hermes wants to run an action',
    approvalNoDetails: 'No description provided',
    approvalOnce: 'Allow once',
    approvalSession: 'Allow for this session',
    approvalAlways: 'Always allow',
    approvalDeny: 'Deny',
    menuClear: 'Clear conversation',
    menuMute: 'Mute',
    menuUnmute: 'Unmute',
    menuQuit: 'Quit',
    collapse: 'Collapse',
    collapseChat: 'Collapse chat',
    expandChat: 'Expand chat',
    avatarStatus: (s) => `Pocket Agent — status: ${s}`,
    characterStatus: (s) => `Pocket Agent character — status: ${s}`,
    avatarAlt: 'Avatar',
    mobileSttPlaceholder: 'What you say shows up here',
    mobileToolsPlaceholder: 'Tools and reasoning show up here',
    moveToDesktop: 'Move to computer',
    moveToDesktopConfirm: 'Tap again to move to computer',
    cameraOpen: 'Turn camera on',
    cameraClose: 'Turn camera off',
    cameraViewfinder: 'Camera viewfinder',
    cameraFlip: 'Switch front/back camera',
    cameraFlipShort: 'Flip',
    pageChat: 'Conversation',
    pageTools: 'Tools and reasoning',
    parkedTitle: 'PA is on the computer',
    parkedHint: 'To continue on the phone, tap the button below',
    parkedSwitching: 'Switching back…',
    parkedTakeOver: 'Switch to phone',
    parkedFailed: 'Couldn\'t switch back, please try again',
    noticeDisconnected: 'Connection to Pocket Agent lost, reconnecting…',
    noticeReplaced: 'Pocket Agent was opened on another device',
    noticeUnreachable: 'Can\'t reach Pocket Agent (check the address and key), retrying…',
  },
  ja: {
    continuousMode: '連続会話モード',
    silenceTimeout: '無音タイムアウト',
    skipInterruptConfirm: '中断時に確認をスキップ',
    silenceSecondsSuffix: (n) => `${n}秒`,
    pauseTolerance: '間の許容時間',
    pauseToleranceMsSuffix: (ms) => `${fmtSeconds(ms)}秒`,
    micSensitivity: 'マイク感度',
    micSensitivitySuffix: (v) => v <= 0.008 ? '高（マイクから遠い）' : v <= 0.014 ? '中' : '低（近い/騒がしい）',
    bargeInSensitivity: '割り込み感度',
    bargeInSensitivitySuffix: (v) => v.toFixed(2) + ' ' + (v <= 0.03 ? '高（割り込みやすい）' : v <= 0.06 ? '中' : '低（割り込みにくい）'),
    bargeInToggle: '割り込み許可',
    bargeInHint: 'マイクが一定以上の音を検出するとAIの発話を中断します。数値が大きいほど中断しにくくなります。ノートPC内蔵マイク：0.04、デスクトップ/外部スピーカー：0.06〜0.08。誤検出が多い場合は上げてください。',
    voiceListening: '聞いています…',
    voiceListeningLeft: (n) => `聞いています… この文はあと ${n} 秒`,
    voiceSetupInstalling: '🛠 音声環境を準備中（初回起動：3-10 分）',
    voiceSetupPhase: (p) => p === 'creating-venv' ? '仮想環境を作成中' : p === 'upgrading-pip' ? 'pip をアップグレード中' : p === 'installing-deps' ? '依存関係をダウンロード中' : p === 'starting-service' ? '音声サービスを起動中(初回は音声モデルをダウンロード)' : p,
    voiceSetupNotReady: '音声環境を準備中です。お待ちください…',
    voiceSetupError: '⚠ 音声環境のセットアップに失敗',
    wakeWordLabel: 'ウェイクワード',
    wakeWordHint: '「ヘイ ジャービス」と話すと会話開始',
    wakeWordThreshold: 'ウェイク感度',
    wakeWordModel: 'ウェイクモデル',
    speakerVerificationLabel: 'ウェイクワード録音',
    speakerVerificationHint: 'サンプルを録音 — 一致する声のみウェイク可',
    enrollSpeakerButton: 'ウェイクワードを録音',
    enrollRecordingCountdown: (s) => `話してください…（残り ${s}s）`,
    enrollPhraseHint: 'ウェイクワードを言ってください。例：「Hey Jarvis」',
    enrollRenameAction: (n) => `サンプル：${n} · 名前変更`,
    enrollSuccess: (c) => `サンプル保存完了 — 類似度 ${(c * 100).toFixed(0)}%`,
    enrollFailedTooQuiet: (d) => d !== undefined
      ? `音量が小さすぎます（${d.toFixed(1)} dBFS、≥ -45 が必要）— マイクに近づくか入力レベルを上げてください`
      : '音量が小さすぎます。マイクに近づけて再試行してください',
    speakerRejectedToast: 'ウェイクワード不一致',
    waitingForWakeCaption: 'ウェイクワード待機中…',
    verifyingSpeakerCaption: 'ウェイクワード照合中…',
    wakeNeedsPhrase: '⚠ ウェイクワード停止中：設定 → ウェイクワード でウェイクワードを入力してください',
    wakeNeedsModel: '⚠ ウェイクワード停止中：設定 → ウェイクワード でオフラインモデルをダウンロードしてください',
    wakeStartFailed: (m) => `⚠ ウェイクワードの起動に失敗しました：${m}`,
    statusSubagent: (n) => (n > 0 ? `サブエージェント · バックグラウンド ${n} 件` : 'サブエージェント'),
    statusTurn: (t, n) => `作業中 · ${t} · ${n} ステップ`,
    statusComputer: 'PC ツール',
    statusSpeech: '音声検出',
    statusSpeechHint: '話し声を検出すると赤く点滅します',
    thinkingStep: '🤔 考え中...',
    toolStep: (n) => `🔧 ${n} を使用中...`,
    executingStep: '🔧 操作を実行中...',
    compactingStep: '🗜️ これまでの会話を整理しています。1〜2 分かかる場合があります…',
    requestFailed: (e) => `リクエストが完了しませんでした: ${e}`,
    conversationStartFailed: (e) => `連続会話を開始できませんでした: ${e}`,
    recordStartFailed: (e) => `録音を開始できませんでした: ${e}`,
    recordStopFailed: (e) => `録音を停止できませんでした: ${e}`,
    sttEmpty: '音声を認識できませんでした。もう一度お試しください',
    sttFailed: (e) => `音声認識に失敗しました: ${e}`,
    bridgeNoReply: 'Hermes からの応答がまだありません',
    bridgeFailed: (e) => `Hermes への転送に失敗しました: ${e}`,
    a11yTitle: 'アクセシビリティの許可が必要です',
    a11yPath: '🍎 左上の Apple メニュー → システム設定 → プライバシーとセキュリティ → アクセシビリティ',
    a11yAction: '右側のリストで Pocket Agent をオンにしてから、アプリを再起動してください',
    gotIt: 'OK',
    approvalDialog: '操作の確認',
    approvalTitle: 'Hermes が操作の実行を求めています',
    approvalNoDetails: '操作の説明がありません',
    approvalOnce: '今回のみ許可',
    approvalSession: 'このセッション中は許可',
    approvalAlways: '常に許可',
    approvalDeny: '拒否',
    menuClear: '会話を消去',
    menuMute: 'ミュート',
    menuUnmute: 'ミュート解除',
    menuQuit: '終了',
    collapse: '閉じる',
    collapseChat: 'チャットを閉じる',
    expandChat: '会話を開く',
    avatarStatus: (s) => `Pocket Agent — 状態: ${s}`,
    characterStatus: (s) => `Pocket Agent キャラクター — 現在の状態: ${s}`,
    avatarAlt: 'アバター',
    mobileSttPlaceholder: '話した内容がここに表示されます',
    mobileToolsPlaceholder: 'ツールと思考過程がここに表示されます',
    moveToDesktop: 'パソコンに移動',
    moveToDesktopConfirm: 'もう一度タップでパソコンに移動',
    cameraOpen: 'カメラをオン',
    cameraClose: 'カメラをオフ',
    cameraViewfinder: 'カメラのビューファインダー',
    cameraFlip: '前後カメラを切り替え',
    cameraFlipShort: '反転',
    pageChat: '会話',
    pageTools: 'ツールと理由',
    parkedTitle: 'PA はパソコンで動作中',
    parkedHint: 'スマホで続けるには、下のボタンをタップしてください',
    parkedSwitching: '切り替え中…',
    parkedTakeOver: 'スマホに切り替え',
    parkedFailed: '切り替えられませんでした。もう一度お試しください',
    noticeDisconnected: 'Pocket Agent との接続が切れました。再接続中…',
    noticeReplaced: 'Pocket Agent は別のデバイスで開かれています',
    noticeUnreachable: 'Pocket Agent に接続できません(アドレスとキーを確認してください)。再試行します…',
  },
  ko: {
    continuousMode: '연속 대화 모드',
    silenceTimeout: '무음 타임아웃',
    skipInterruptConfirm: '중단 시 확인 건너뛰기',
    silenceSecondsSuffix: (n) => `${n}초`,
    pauseTolerance: '일시 정지 허용',
    pauseToleranceMsSuffix: (ms) => `${fmtSeconds(ms)}초`,
    micSensitivity: '마이크 감도',
    micSensitivitySuffix: (v) => v <= 0.008 ? '높음 (마이크에서 멀리)' : v <= 0.014 ? '중간' : '낮음 (가깝거나 시끄러움)',
    bargeInSensitivity: '인터럽트 감도',
    bargeInSensitivitySuffix: (v) => v.toFixed(2) + ' ' + (v <= 0.03 ? '높음 (쉽게)' : v <= 0.06 ? '중간' : '낮음 (어려움)'),
    bargeInToggle: '인터럽트 허용',
    bargeInHint: '마이크가 일정 이상의 소리를 감지하면 AI 응답을 중단합니다. 숫자가 클수록 중단하기 어렵습니다. 노트북 내장 마이크: 0.04, 데스크톱/외부 스피커: 0.06~0.08. 오탐지가 잦으면 값을 올리세요.',
    voiceListening: '듣는 중…',
    voiceListeningLeft: (n) => `듣는 중… 이 문장은 ${n}초 남음`,
    voiceSetupInstalling: '🛠 음성 환경 준비 중 (첫 실행, 3-10분)',
    voiceSetupPhase: (p) => p === 'creating-venv' ? '가상 환경 생성 중' : p === 'upgrading-pip' ? 'pip 업그레이드 중' : p === 'installing-deps' ? '의존성 다운로드 중' : p === 'starting-service' ? '음성 서비스 시작 중(첫 실행 시 음성 모델 다운로드)' : p,
    voiceSetupNotReady: '음성 환경을 준비 중입니다. 잠시 기다려주세요…',
    voiceSetupError: '⚠ 음성 환경 설치 실패',
    wakeWordLabel: '웨이크 워드',
    wakeWordHint: '"헤이 자비스"라고 말해서 대화를 시작하세요',
    wakeWordThreshold: '웨이크 감도',
    wakeWordModel: '웨이크 모델',
    speakerVerificationLabel: '화자 인증',
    speakerVerificationHint: '등록된 음성만 웨이크할 수 있음',
    enrollSpeakerButton: '음성 등록',
    enrollRecordingCountdown: (s) => `말씀해 주세요…（남은 시간 ${s}s）`,
    enrollPhraseHint: '한 문장만 말해 주세요. 예: "안녕하세요, 오늘 날씨가 좋네요"',
    enrollRenameAction: (n) => `현재: ${n} · 이름 변경`,
    enrollSuccess: (c) => `등록 완료 — 신뢰도 ${(c * 100).toFixed(0)}%`,
    enrollFailedTooQuiet: (d) => d !== undefined
      ? `소리가 너무 작습니다 (${d.toFixed(1)} dBFS, ≥ -45 필요) — 마이크에 가까이 가거나 입력 레벨을 높이세요`
      : '소리가 너무 작습니다. 마이크에 더 가까이서 다시 시도하세요',
    speakerRejectedToast: '인식되지 않은 화자',
    waitingForWakeCaption: '웨이크 워드 대기 중…',
    verifyingSpeakerCaption: '화자 인증 중…',
    wakeNeedsPhrase: '⚠ 웨이크 워드 중지됨: 설정 → 웨이크 워드에서 웨이크 워드를 입력하세요',
    wakeNeedsModel: '⚠ 웨이크 워드 중지됨: 설정 → 웨이크 워드에서 오프라인 모델을 내려받으세요',
    wakeStartFailed: (m) => `⚠ 웨이크 워드 시작 실패: ${m}`,
    statusSubagent: (n) => (n > 0 ? `하위 에이전트 · 백그라운드 ${n}개` : '하위 에이전트'),
    statusTurn: (t, n) => `작업 중 · ${t} · ${n}단계`,
    statusComputer: '컴퓨터 도구',
    statusSpeech: '음성 감지',
    statusSpeechHint: '말소리를 감지하면 빨갛게 깜박입니다',
    thinkingStep: '🤔 생각 중...',
    toolStep: (n) => `🔧 ${n} 사용 중...`,
    executingStep: '🔧 작업 실행 중...',
    compactingStep: '🗜️ 이전 대화를 정리하는 중이에요. 1~2분 걸릴 수 있어요…',
    requestFailed: (e) => `요청을 완료하지 못했습니다: ${e}`,
    conversationStartFailed: (e) => `연속 대화를 시작하지 못했습니다: ${e}`,
    recordStartFailed: (e) => `녹음을 시작하지 못했습니다: ${e}`,
    recordStopFailed: (e) => `녹음을 중지하지 못했습니다: ${e}`,
    sttEmpty: '음성 인식 결과가 없습니다. 다시 시도해 주세요',
    sttFailed: (e) => `음성 인식 실패: ${e}`,
    bridgeNoReply: '아직 Hermes 응답이 없습니다',
    bridgeFailed: (e) => `Hermes 전달 실패: ${e}`,
    a11yTitle: '손쉬운 사용 권한이 필요합니다',
    a11yPath: '🍎 왼쪽 위 Apple 메뉴 → 시스템 설정 → 개인정보 보호 및 보안 → 손쉬운 사용',
    a11yAction: '오른쪽 목록에서 Pocket Agent를 켠 다음 앱을 다시 시작하세요',
    gotIt: '확인',
    approvalDialog: '작업 확인',
    approvalTitle: 'Hermes가 작업 실행을 요청합니다',
    approvalNoDetails: '작업 설명이 없습니다',
    approvalOnce: '이번만 허용',
    approvalSession: '이 세션 동안 허용',
    approvalAlways: '항상 허용',
    approvalDeny: '거부',
    menuClear: '대화 지우기',
    menuMute: '음소거',
    menuUnmute: '음소거 해제',
    menuQuit: '종료',
    collapse: '접기',
    collapseChat: '채팅 접기',
    expandChat: '대화 펼치기',
    avatarStatus: (s) => `Pocket Agent — 상태: ${s}`,
    characterStatus: (s) => `Pocket Agent 캐릭터 — 현재 상태: ${s}`,
    avatarAlt: '아바타',
    mobileSttPlaceholder: '말한 내용이 여기에 표시됩니다',
    mobileToolsPlaceholder: '도구와 생각 과정이 여기에 표시됩니다',
    moveToDesktop: '컴퓨터로 이동',
    moveToDesktopConfirm: '한 번 더 누르면 컴퓨터로 이동',
    cameraOpen: '카메라 켜기',
    cameraClose: '카메라 끄기',
    cameraViewfinder: '카메라 뷰파인더',
    cameraFlip: '전면/후면 카메라 전환',
    cameraFlipShort: '전환',
    pageChat: '대화',
    pageTools: '도구와 이유',
    parkedTitle: 'PA가 컴퓨터에 있습니다',
    parkedHint: '휴대폰에서 계속하려면 아래 버튼을 누르세요',
    parkedSwitching: '전환 중…',
    parkedTakeOver: '휴대폰으로 전환',
    parkedFailed: '전환하지 못했습니다. 다시 시도해 주세요',
    noticeDisconnected: 'Pocket Agent 연결이 끊겼습니다. 다시 연결하는 중…',
    noticeReplaced: 'Pocket Agent가 다른 기기에서 열렸습니다',
    noticeUnreachable: 'Pocket Agent에 연결할 수 없습니다(주소와 키를 확인하세요). 잠시 후 다시 시도합니다…',
  },
  fr: {
    continuousMode: 'Conversation continue',
    silenceTimeout: 'Délai de silence',
    skipInterruptConfirm: "Ignorer la confirmation d'interruption",
    silenceSecondsSuffix: (n) => `${n}s`,
    pauseTolerance: 'Tolérance de pause',
    pauseToleranceMsSuffix: (ms) => `${fmtSeconds(ms)}s`,
    micSensitivity: 'Sensibilité du micro',
    micSensitivitySuffix: (v) => v <= 0.008 ? 'Élevée (loin du micro)' : v <= 0.014 ? 'Moyenne' : 'Faible (proche/bruyant)',
    bargeInSensitivity: 'Sensibilité d\'interruption',
    bargeInSensitivitySuffix: (v) => v.toFixed(2) + ' ' + (v <= 0.03 ? 'Élevée (facile d\'interrompre)' : v <= 0.06 ? 'Moyenne' : 'Faible (difficile d\'interrompre)'),
    bargeInToggle: 'Autoriser l\'interruption',
    bargeInHint: 'Un son soutenu au-dessus de ce seuil interrompt la réponse IA. Plus élevé = plus difficile d\'interrompre. Micro intégré : 0.04. Enceintes externes : 0.06–0.08. Augmentez en cas de faux déclenchements.',
    voiceListening: 'À l\'écoute…',
    voiceListeningLeft: (n) => `À l'écoute… encore ${n} s pour cette phrase`,
    voiceSetupInstalling: '🛠 Préparation de l\'environnement vocal (premier lancement, 3-10 min)',
    voiceSetupPhase: (p) => p === 'creating-venv' ? 'création de l\'environnement virtuel' : p === 'upgrading-pip' ? 'mise à jour de pip' : p === 'installing-deps' ? 'téléchargement des dépendances' : p === 'starting-service' ? 'démarrage du service vocal (le premier lancement télécharge les modèles)' : p,
    voiceSetupNotReady: 'Préparation en cours, veuillez patienter…',
    voiceSetupError: '⚠ Échec de l\'installation de l\'environnement vocal',
    wakeWordLabel: 'Mot de réveil',
    wakeWordHint: 'Dites "hey jarvis" pour démarrer une conversation',
    wakeWordThreshold: 'Sensibilité du réveil',
    wakeWordModel: 'Modèle de réveil',
    speakerVerificationLabel: 'Vérification du locuteur',
    speakerVerificationHint: 'Seules les voix enregistrées peuvent réveiller',
    enrollSpeakerButton: 'Enregistrer la voix',
    enrollRecordingCountdown: (s) => `Parlez maintenant… (${s}s restantes)`,
    enrollPhraseHint: 'Dites une phrase, par exemple : « Bonjour, il fait beau aujourd\u2019hui »',
    enrollRenameAction: (n) => `Actuel : ${n} · renommer`,
    enrollSuccess: (c) => `Enregistré — confiance ${(c * 100).toFixed(0)}%`,
    enrollFailedTooQuiet: (d) => d !== undefined
      ? `Trop faible (${d.toFixed(1)} dBFS, ≥ -45 requis) — rapprochez-vous du micro ou augmentez le niveau d\u2019entrée`
      : 'Trop faible — rapprochez-vous du micro et réessayez',
    speakerRejectedToast: 'Locuteur non reconnu',
    waitingForWakeCaption: 'En attente du mot de réveil…',
    verifyingSpeakerCaption: 'Vérification du locuteur…',
    wakeNeedsPhrase: '⚠ Mot de réveil inactif : renseignez un mot de réveil dans Réglages → Mot de réveil',
    wakeNeedsModel: '⚠ Mot de réveil inactif : téléchargez le modèle hors ligne dans Réglages → Mot de réveil',
    wakeStartFailed: (m) => `⚠ Échec du démarrage du mot de réveil : ${m}`,
    statusSubagent: (n) => (n > 0 ? `Sous-agents · ${n} en arrière-plan` : 'Sous-agents'),
    statusTurn: (t, n) => `En cours · ${t} · ${n} étape${n > 1 ? 's' : ''}`,
    statusComputer: 'Outils ordinateur',
    statusSpeech: 'Détection de la voix',
    statusSpeechHint: 'Clignote en rouge quand je vous entends parler',
    thinkingStep: '🤔 Réflexion...',
    toolStep: (n) => `🔧 Utilisation de ${n}...`,
    executingStep: '🔧 Action en cours...',
    compactingStep: '🗜️ Je résume la conversation précédente, cela peut prendre une ou deux minutes…',
    requestFailed: (e) => `Requête non aboutie : ${e}`,
    conversationStartFailed: (e) => `Impossible de démarrer la conversation continue : ${e}`,
    recordStartFailed: (e) => `Impossible de démarrer l’enregistrement : ${e}`,
    recordStopFailed: (e) => `Impossible d’arrêter l’enregistrement : ${e}`,
    sttEmpty: 'Aucune parole reconnue, veuillez réessayer',
    sttFailed: (e) => `Échec de la reconnaissance vocale : ${e}`,
    bridgeNoReply: 'Toujours aucune réponse de Hermes',
    bridgeFailed: (e) => `Échec du relais Hermes : ${e}`,
    a11yTitle: 'Autorisation d’accessibilité requise',
    a11yPath: '🍎 Menu Apple (en haut à gauche) → Réglages Système → Confidentialité et sécurité → Accessibilité',
    a11yAction: 'Activez Pocket Agent dans la liste de droite, puis redémarrez l’app',
    gotIt: 'Compris',
    approvalDialog: 'Confirmation d’action',
    approvalTitle: 'Hermes demande à exécuter une action',
    approvalNoDetails: 'Aucune description fournie',
    approvalOnce: 'Autoriser cette fois',
    approvalSession: 'Autoriser pour cette session',
    approvalAlways: 'Toujours autoriser',
    approvalDeny: 'Refuser',
    menuClear: 'Effacer la conversation',
    menuMute: 'Couper le son',
    menuUnmute: 'Rétablir le son',
    menuQuit: 'Quitter',
    collapse: 'Réduire',
    collapseChat: 'Réduire le chat',
    expandChat: 'Ouvrir la conversation',
    avatarStatus: (s) => `Pocket Agent — état : ${s}`,
    characterStatus: (s) => `Personnage Pocket Agent — état actuel : ${s}`,
    avatarAlt: 'Avatar',
    mobileSttPlaceholder: 'Ce que vous dites s’affiche ici',
    mobileToolsPlaceholder: 'Les outils et le raisonnement s’affichent ici',
    moveToDesktop: 'Passer sur l’ordinateur',
    moveToDesktopConfirm: 'Touchez encore pour passer sur l’ordinateur',
    cameraOpen: 'Activer la caméra',
    cameraClose: 'Désactiver la caméra',
    cameraViewfinder: 'Viseur de la caméra',
    cameraFlip: 'Basculer caméra avant/arrière',
    cameraFlipShort: 'Retourner',
    pageChat: 'Discussion',
    pageTools: 'Outils et raisonnement',
    parkedTitle: 'PA est sur l’ordinateur',
    parkedHint: 'Pour continuer sur le téléphone, touchez le bouton ci-dessous',
    parkedSwitching: 'Retour en cours…',
    parkedTakeOver: 'Revenir au téléphone',
    parkedFailed: 'Le retour a échoué, veuillez réessayer',
    noticeDisconnected: 'Connexion à Pocket Agent perdue, reconnexion…',
    noticeReplaced: 'Pocket Agent a été ouvert sur un autre appareil',
    noticeUnreachable: 'Impossible de joindre Pocket Agent (vérifiez l’adresse et la clé), nouvel essai…',
  },
  de: {
    continuousMode: 'Fortlaufendes Gespräch',
    silenceTimeout: 'Stille-Timeout',
    skipInterruptConfirm: 'Unterbrechungsbestätigung überspringen',
    silenceSecondsSuffix: (n) => `${n}s`,
    pauseTolerance: 'Pausen-Toleranz',
    pauseToleranceMsSuffix: (ms) => `${fmtSeconds(ms)}s`,
    micSensitivity: 'Mikrofonempfindlichkeit',
    micSensitivitySuffix: (v) => v <= 0.008 ? 'Hoch (weit vom Mikrofon)' : v <= 0.014 ? 'Mittel' : 'Niedrig (nah/laut)',
    bargeInSensitivity: 'Unterbrechungsempfindlichkeit',
    bargeInSensitivitySuffix: (v) => v.toFixed(2) + ' ' + (v <= 0.03 ? 'Hoch (leicht zu unterbrechen)' : v <= 0.06 ? 'Mittel' : 'Niedrig (schwer zu unterbrechen)'),
    bargeInToggle: 'Unterbrechung erlauben',
    bargeInHint: 'Anhaltender Schall über diesem Schwellenwert unterbricht die AI-Antwort. Höher = schwerer zu unterbrechen. Laptop-Mikro: 0.04. Desktop/externe Lautsprecher: 0.06–0.08. Bei Fehlauslösungen erhöhen.',
    voiceListening: 'Höre zu…',
    voiceListeningLeft: (n) => `Höre zu… noch ${n} s für diesen Satz`,
    voiceSetupInstalling: '🛠 Sprachumgebung wird eingerichtet (Erststart, 3-10 Min)',
    voiceSetupPhase: (p) => p === 'creating-venv' ? 'erstelle virtuelle Umgebung' : p === 'upgrading-pip' ? 'aktualisiere pip' : p === 'installing-deps' ? 'lade Abhängigkeiten' : p === 'starting-service' ? 'starte Sprachdienst (beim ersten Start werden Sprachmodelle geladen)' : p,
    voiceSetupNotReady: 'Sprachumgebung wird vorbereitet, bitte warten…',
    voiceSetupError: '⚠ Einrichtung der Sprachumgebung fehlgeschlagen',
    wakeWordLabel: 'Aktivierungswort',
    wakeWordHint: 'Sage "hey jarvis", um ein Gespräch zu beginnen',
    wakeWordThreshold: 'Aktivierungsempfindlichkeit',
    wakeWordModel: 'Aktivierungsmodell',
    speakerVerificationLabel: 'Sprecherverifizierung',
    speakerVerificationHint: 'Nur registrierte Stimmen können aktivieren',
    enrollSpeakerButton: 'Stimme registrieren',
    enrollRecordingCountdown: (s) => `Sprich jetzt… (noch ${s}s)`,
    enrollPhraseHint: 'Sag einen Satz, z. B.: „Hallo, das Wetter ist schön heute"',
    enrollRenameAction: (n) => `Aktuell: ${n} · umbenennen`,
    enrollSuccess: (c) => `Registriert — Konfidenz ${(c * 100).toFixed(0)}%`,
    enrollFailedTooQuiet: (d) => d !== undefined
      ? `Zu leise (${d.toFixed(1)} dBFS, ≥ -45 nötig) — näher ans Mikrofon oder Eingangspegel erhöhen`
      : 'Zu leise — näher an das Mikrofon und erneut versuchen',
    speakerRejectedToast: 'Sprecher nicht erkannt',
    waitingForWakeCaption: 'Warte auf Aktivierungswort…',
    verifyingSpeakerCaption: 'Verifiziere Sprecher…',
    wakeNeedsPhrase: '⚠ Aktivierungswort inaktiv: Aktivierungswort unter Einstellungen → Aktivierungswort eintragen',
    wakeNeedsModel: '⚠ Aktivierungswort inaktiv: Offline-Modell unter Einstellungen → Aktivierungswort herunterladen',
    wakeStartFailed: (m) => `⚠ Aktivierungswort konnte nicht gestartet werden: ${m}`,
    statusSubagent: (n) => (n > 0 ? `Subagenten · ${n} im Hintergrund` : 'Subagenten'),
    statusTurn: (t, n) => `In Arbeit · ${t} · ${n} ${n === 1 ? 'Schritt' : 'Schritte'}`,
    statusComputer: 'Computer-Tools',
    statusSpeech: 'Spracherkennung',
    statusSpeechHint: 'Blinkt rot, wenn ich dich sprechen höre',
    thinkingStep: '🤔 Denke nach...',
    toolStep: (n) => `🔧 Verwende ${n}...`,
    executingStep: '🔧 Führe Aktion aus...',
    compactingStep: '🗜️ Ich fasse das bisherige Gespräch zusammen, das kann ein, zwei Minuten dauern…',
    requestFailed: (e) => `Anfrage nicht abgeschlossen: ${e}`,
    conversationStartFailed: (e) => `Fortlaufendes Gespräch konnte nicht gestartet werden: ${e}`,
    recordStartFailed: (e) => `Aufnahme konnte nicht gestartet werden: ${e}`,
    recordStopFailed: (e) => `Aufnahme konnte nicht gestoppt werden: ${e}`,
    sttEmpty: 'Keine Sprache erkannt, bitte erneut versuchen',
    sttFailed: (e) => `Spracherkennung fehlgeschlagen: ${e}`,
    bridgeNoReply: 'Noch keine Rückmeldung von Hermes',
    bridgeFailed: (e) => `Hermes-Weiterleitung fehlgeschlagen: ${e}`,
    a11yTitle: 'Bedienungshilfen-Berechtigung erforderlich',
    a11yPath: '🍎 Apple-Menü (oben links) → Systemeinstellungen → Datenschutz & Sicherheit → Bedienungshilfen',
    a11yAction: 'Schalte Pocket Agent in der Liste rechts ein und starte die App neu',
    gotIt: 'Verstanden',
    approvalDialog: 'Aktion bestätigen',
    approvalTitle: 'Hermes möchte eine Aktion ausführen',
    approvalNoDetails: 'Keine Beschreibung angegeben',
    approvalOnce: 'Diesmal erlauben',
    approvalSession: 'Für diese Sitzung erlauben',
    approvalAlways: 'Immer erlauben',
    approvalDeny: 'Ablehnen',
    menuClear: 'Gespräch löschen',
    menuMute: 'Stummschalten',
    menuUnmute: 'Stummschaltung aufheben',
    menuQuit: 'Beenden',
    collapse: 'Einklappen',
    collapseChat: 'Chat einklappen',
    expandChat: 'Gespräch öffnen',
    avatarStatus: (s) => `Pocket Agent — Status: ${s}`,
    characterStatus: (s) => `Pocket-Agent-Figur — aktueller Status: ${s}`,
    avatarAlt: 'Avatar',
    mobileSttPlaceholder: 'Was du sagst, erscheint hier',
    mobileToolsPlaceholder: 'Werkzeuge und Begründungen erscheinen hier',
    moveToDesktop: 'Zum Computer wechseln',
    moveToDesktopConfirm: 'Nochmals tippen, um zum Computer zu wechseln',
    cameraOpen: 'Kamera einschalten',
    cameraClose: 'Kamera ausschalten',
    cameraViewfinder: 'Kamerasucher',
    cameraFlip: 'Front-/Rückkamera wechseln',
    cameraFlipShort: 'Wechseln',
    pageChat: 'Gespräch',
    pageTools: 'Werkzeuge und Begründung',
    parkedTitle: 'PA läuft auf dem Computer',
    parkedHint: 'Um auf dem Handy weiterzumachen, tippe auf die Schaltfläche unten',
    parkedSwitching: 'Wechsle zurück…',
    parkedTakeOver: 'Zum Handy wechseln',
    parkedFailed: 'Zurückwechseln fehlgeschlagen, bitte erneut versuchen',
    noticeDisconnected: 'Verbindung zu Pocket Agent getrennt, verbinde neu…',
    noticeReplaced: 'Pocket Agent wurde auf einem anderen Gerät geöffnet',
    noticeUnreachable: 'Pocket Agent nicht erreichbar (Adresse und Schlüssel prüfen), neuer Versuch…',
  },
  es: {
    continuousMode: 'Conversación continua',
    silenceTimeout: 'Tiempo de silencio',
    skipInterruptConfirm: 'Omitir confirmación de interrupción',
    silenceSecondsSuffix: (n) => `${n}s`,
    pauseTolerance: 'Tolerancia de pausa',
    pauseToleranceMsSuffix: (ms) => `${fmtSeconds(ms)}s`,
    micSensitivity: 'Sensibilidad del micrófono',
    micSensitivitySuffix: (v) => v <= 0.008 ? 'Alta (lejos del micrófono)' : v <= 0.014 ? 'Media' : 'Baja (cerca/ruidoso)',
    bargeInSensitivity: 'Sensibilidad de interrupción',
    bargeInSensitivitySuffix: (v) => v.toFixed(2) + ' ' + (v <= 0.03 ? 'Alta (fácil interrumpir)' : v <= 0.06 ? 'Media' : 'Baja (difícil interrumpir)'),
    bargeInToggle: 'Permitir interrumpir',
    bargeInHint: 'Un sonido sostenido por encima de este umbral interrumpe la respuesta de la IA. Más alto = más difícil interrumpir. Micrófono integrado: 0.04. Altavoces externos: 0.06–0.08. Aumente si hay falsos disparos.',
    voiceListening: 'Escuchando…',
    voiceListeningLeft: (n) => `Escuchando… quedan ${n} s para esta frase`,
    voiceSetupInstalling: '🛠 Configurando entorno de voz (primer arranque, 3-10 min)',
    voiceSetupPhase: (p) => p === 'creating-venv' ? 'creando entorno virtual' : p === 'upgrading-pip' ? 'actualizando pip' : p === 'installing-deps' ? 'descargando dependencias' : p === 'starting-service' ? 'iniciando el servicio de voz (la primera vez descarga los modelos)' : p,
    voiceSetupNotReady: 'Entorno de voz en preparación, por favor espera…',
    voiceSetupError: '⚠ Error al configurar el entorno de voz',
    wakeWordLabel: 'Palabra de activación',
    wakeWordHint: 'Di "hey jarvis" para iniciar una conversación',
    wakeWordThreshold: 'Sensibilidad de activación',
    wakeWordModel: 'Modelo de activación',
    speakerVerificationLabel: 'Verificación de hablante',
    speakerVerificationHint: 'Solo voces registradas pueden activar',
    enrollSpeakerButton: 'Registrar voz',
    enrollRecordingCountdown: (s) => `Habla ahora… (${s}s restantes)`,
    enrollPhraseHint: 'Di una frase, por ejemplo: «Hola, hoy hace buen tiempo»',
    enrollRenameAction: (n) => `Actual: ${n} · renombrar`,
    enrollSuccess: (c) => `Registrado — confianza ${(c * 100).toFixed(0)}%`,
    enrollFailedTooQuiet: (d) => d !== undefined
      ? `Demasiado bajo (${d.toFixed(1)} dBFS, se requiere ≥ -45) — acércate o sube el nivel de entrada`
      : 'Demasiado bajo — acércate al micrófono y reintenta',
    speakerRejectedToast: 'Hablante no reconocido',
    waitingForWakeCaption: 'Esperando palabra de activación…',
    verifyingSpeakerCaption: 'Verificando hablante…',
    wakeNeedsPhrase: '⚠ Palabra de activación inactiva: escribe una palabra de activación en Ajustes → Palabra de activación',
    wakeNeedsModel: '⚠ Palabra de activación inactiva: descarga el modelo sin conexión en Ajustes → Palabra de activación',
    wakeStartFailed: (m) => `⚠ Error al iniciar la palabra de activación: ${m}`,
    statusSubagent: (n) => (n > 0 ? `Subagentes · ${n} en segundo plano` : 'Subagentes'),
    statusTurn: (t, n) => `Trabajando · ${t} · ${n} ${n === 1 ? 'paso' : 'pasos'}`,
    statusComputer: 'Herramientas del equipo',
    statusSpeech: 'Detección de voz',
    statusSpeechHint: 'Parpadea en rojo cuando te oye hablar',
    thinkingStep: '🤔 Pensando...',
    toolStep: (n) => `🔧 Usando ${n}...`,
    executingStep: '🔧 Ejecutando acción...',
    compactingStep: '🗜️ Ordenando la conversación anterior, puede tardar uno o dos minutos…',
    requestFailed: (e) => `La solicitud no se completó: ${e}`,
    conversationStartFailed: (e) => `No se pudo iniciar la conversación continua: ${e}`,
    recordStartFailed: (e) => `No se pudo iniciar la grabación: ${e}`,
    recordStopFailed: (e) => `No se pudo detener la grabación: ${e}`,
    sttEmpty: 'No se reconoció ninguna voz, inténtalo de nuevo',
    sttFailed: (e) => `Error de reconocimiento de voz: ${e}`,
    bridgeNoReply: 'Aún no hay respuesta de Hermes',
    bridgeFailed: (e) => `Error al reenviar a Hermes: ${e}`,
    a11yTitle: 'Se necesita permiso de accesibilidad',
    a11yPath: '🍎 Menú Apple (arriba a la izquierda) → Ajustes del Sistema → Privacidad y seguridad → Accesibilidad',
    a11yAction: 'Activa Pocket Agent en la lista de la derecha y reinicia la app',
    gotIt: 'Entendido',
    approvalDialog: 'Confirmar acción',
    approvalTitle: 'Hermes solicita ejecutar una acción',
    approvalNoDetails: 'No se proporcionó descripción',
    approvalOnce: 'Permitir esta vez',
    approvalSession: 'Permitir en esta sesión',
    approvalAlways: 'Permitir siempre',
    approvalDeny: 'Denegar',
    menuClear: 'Borrar conversación',
    menuMute: 'Silenciar',
    menuUnmute: 'Activar sonido',
    menuQuit: 'Salir',
    collapse: 'Contraer',
    collapseChat: 'Contraer chat',
    expandChat: 'Abrir conversación',
    avatarStatus: (s) => `Pocket Agent — estado: ${s}`,
    characterStatus: (s) => `Personaje de Pocket Agent — estado actual: ${s}`,
    avatarAlt: 'Avatar',
    mobileSttPlaceholder: 'Lo que digas aparece aquí',
    mobileToolsPlaceholder: 'Las herramientas y el razonamiento aparecen aquí',
    moveToDesktop: 'Mover al ordenador',
    moveToDesktopConfirm: 'Toca de nuevo para mover al ordenador',
    cameraOpen: 'Activar cámara',
    cameraClose: 'Desactivar cámara',
    cameraViewfinder: 'Visor de la cámara',
    cameraFlip: 'Cambiar cámara frontal/trasera',
    cameraFlipShort: 'Girar',
    pageChat: 'Conversación',
    pageTools: 'Herramientas y razonamiento',
    parkedTitle: 'PA está en el ordenador',
    parkedHint: 'Para seguir en el teléfono, toca el botón de abajo',
    parkedSwitching: 'Volviendo…',
    parkedTakeOver: 'Volver al teléfono',
    parkedFailed: 'No se pudo volver, inténtalo de nuevo',
    noticeDisconnected: 'Se perdió la conexión con Pocket Agent, reconectando…',
    noticeReplaced: 'Pocket Agent se abrió en otro dispositivo',
    noticeUnreachable: 'No se puede conectar con Pocket Agent (revisa la dirección y la clave), reintentando…',
  },
};

export function convLabels(voice: string): ConversationLabels {
  return CONVERSATION_LABELS[langFromVoice(voice)] ?? CONVERSATION_LABELS.zh;
}

// ── Status TTS phrases (spoken; intentionally short and natural) ──
export const STATUS_PHRASES: Record<LangKey, { thinking: string; querying: (n: string) => string; executing: string; compacting: string; stillWorking: (min: number) => string }> = {
  zh: { thinking: '正在思考',  querying: (n) => `正在使用 ${n}`,        executing: '正在执行操作',
        compacting: '我先整理一下之前的对话，稍等',
        stillWorking: (m) => `还在处理，已经 ${m} 分钟了` },
  en: { thinking: 'Thinking', querying: (n) => `Using ${n}`,           executing: 'Working on it',
        compacting: 'Let me tidy up our earlier conversation first, one moment',
        stillWorking: (m) => `Still working on it, ${m} ${m === 1 ? 'minute' : 'minutes'} so far` },
  ja: { thinking: '考え中',    querying: (n) => `${n} を使用中`,       executing: '実行中',
        compacting: 'これまでの会話を整理しますので、少々お待ちください',
        stillWorking: (m) => `まだ処理中です、${m} 分経ちました` },
  ko: { thinking: '생각 중',   querying: (n) => `${n} 사용 중`,         executing: '실행 중',
        compacting: '이전 대화를 먼저 정리할게요, 잠시만요',
        stillWorking: (m) => `아직 처리 중이에요, ${m}분 지났어요` },
  fr: { thinking: 'Réflexion', querying: (n) => `Utilisation de ${n}`,  executing: 'En cours',
        compacting: 'Je résume d’abord notre conversation, un instant',
        stillWorking: (m) => `Toujours en cours, déjà ${m} minute${m > 1 ? 's' : ''}` },
  de: { thinking: 'Denke nach', querying: (n) => `Verwende ${n}`,       executing: 'In Arbeit',
        compacting: 'Ich fasse kurz unser bisheriges Gespräch zusammen, einen Moment',
        stillWorking: (m) => `Ich arbeite noch daran, schon ${m} ${m === 1 ? 'Minute' : 'Minuten'}` },
  es: { thinking: 'Pensando',  querying: (n) => `Usando ${n}`,          executing: 'Procesando',
        compacting: 'Primero ordeno nuestra conversación anterior, un momento',
        stillWorking: (m) => `Sigo trabajando, ya ${m} ${m === 1 ? 'minuto' : 'minutos'}` },
};

/** Detect dominant language of a short text via Unicode ranges. */
export function detectLang(text: string): LangKey {
  let zh = 0, ja = 0, ko = 0, en = 0;
  for (const ch of text) {
    const code = ch.codePointAt(0)!;
    if (code >= 0x3040 && code <= 0x30FF) ja++;
    else if (code >= 0xAC00 && code <= 0xD7AF) ko++;
    else if (code >= 0x4E00 && code <= 0x9FFF) zh++;
    else if ((code >= 0x41 && code <= 0x5A) || (code >= 0x61 && code <= 0x7A)) en++;
  }
  if (ja > 0) return 'ja';
  if (ko > 0) return 'ko';
  if (zh > en && zh > 0) return 'zh';
  if (en > 0) return 'en';
  return 'zh';
}

export type { Strings, LangKey };
