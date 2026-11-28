#!/usr/bin/env python3
"""stt-server: resident HTTP server for the Pocket-Agent voice stack.

Endpoints
---------
HTTP
    POST /transcribe       multipart "file"            → {"text", "language"}
    POST /vad              multipart "file"            → {"has_speech", "segments"}
    GET  /health                                       → {"status", "model", "vad", "pid"}

Wake word detection and speaker verification are handled natively by
sherpa-onnx in the Rust layer (sherpa_wake.rs). This server only provides
/transcribe and /vad for the conversation pipeline.

Security controls
-----------------
SEC-003  middleware refuses uploads > MAX_UPLOAD_BYTES via Content-Length BEFORE
         body buffering; WAV magic bytes (RIFF/WAVE) enforced post-buffer
"""
import argparse
import hashlib
import hmac
import io
import json
import os
import re
import secrets
import shutil
import sys
import tempfile
import threading
import time
import warnings
import wave
from pathlib import Path
from typing import Optional

import numpy as np
import uvicorn
from fastapi import (
    FastAPI,
    File,
    Form,
    HTTPException,
    Request,
    UploadFile,
    WebSocket,
    WebSocketDisconnect,
)
from fastapi.responses import JSONResponse
from pydantic import BaseModel


class _QuietStderr:
    """A server left running after PA exits keeps a stderr pipe nobody reads;
    a failed log write must not turn every request into a 500."""

    def __init__(self, stream):
        self._stream = stream

    def write(self, data):
        try:
            return self._stream.write(data)
        except OSError:
            return len(data)

    def flush(self):
        try:
            self._stream.flush()
        except OSError:
            pass

    def __getattr__(self, name):
        return getattr(self._stream, name)


sys.stderr = _QuietStderr(sys.stderr)

warnings.filterwarnings(
    "ignore",
    message=r".*torchaudio\.sox_effects\.sox_effects\.apply_effects_file has been deprecated.*",
    category=UserWarning,
)
warnings.filterwarnings(
    "ignore",
    message=r".*torchaudio\.load_with_torchcodec.*",
    category=UserWarning,
)

# Workaround for libiomp5 double-load on macOS (faster_whisper/ctranslate2 vs numpy/MKL).
# Must be set before importing faster_whisper.
os.environ.setdefault("KMP_DUPLICATE_LIB_OK", "TRUE")

import onnxruntime as ort
from faster_whisper import WhisperModel

try:
    from silero_vad import load_silero_vad, read_audio, get_speech_timestamps
    VAD_AVAILABLE = True
except ImportError:
    load_silero_vad = None
    read_audio = None
    get_speech_timestamps = None
    VAD_AVAILABLE = False



# --- Constants ----------------------------------------------------------------

MAX_UPLOAD_BYTES = 10 * 1024 * 1024  # SEC-003

NAME_RE = re.compile(r"^[A-Za-z0-9_-]{1,32}$")  # SEC-001

POCKET_AGENT_HOME = Path.home() / ".pocket-agent"
MODELS_DIR = POCKET_AGENT_HOME / "models"

# SEC-RV-1-2: per-launch bearer token + Origin allowlist for endpoints that
# No protected paths remain — wake/speaker endpoints removed.
SERVER_TOKEN_PATH = POCKET_AGENT_HOME / "server.token"

# No protected paths remain — wake/speaker endpoints handled by sherpa-onnx in Rust.
PROTECTED_PATHS: set[str] = set()
# Tauri 2 webview origins across platforms + Vite dev server. A request that
# advertises an Origin outside this set is treated as cross-context (a
# browser tab on the same machine) and rejected.
ALLOWED_ORIGINS = {
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
    "http://localhost:1420",
    "http://127.0.0.1:1420",
}


# --- Shared state -------------------------------------------------------------

class State:
    whisper: Optional[WhisperModel] = None
    whisper_name: str = ""
    whisper_prompt: str = "以下是普通话的句子。"
    use_traditional: bool = False
    vad = None

# Voice identity is independent from the configured KWS target phrase.
VOICEPRINTS_DIR = POCKET_AGENT_HOME / "voiceprints"

# ── Whisper 幻觉输出过滤 (借鉴白龙马 whisper_server.py) ──
_HALLUCINATION_PHRASES = [
    # 只匹配完整套话；“翻译”“字幕”等常用词不能证明识别是幻觉。
    "感谢收看", "感谢观看", "谢谢收看", "谢谢观看",
    "请订阅", "请关注", "请点赞订阅转发打赏支持明镜与点点栏目",
    "请不吝点赞订阅转发打赏支持明镜与点点栏目",
    # initial_prompt 文本本身（Whisper 会把 prompt 幻觉为输出）
    "以下是普通话的句子", "以下是繁體中文的句子",
    # 英文常见幻觉
    "thank you for watching", "thanks for watching", "please subscribe",
    "字幕由Amara.org社区提供", "subtitles by amara.org",
]

_HALLU_RE_PUNCT = re.compile(r'^[\s\W]+$')
_HALLU_RE_TIMESTAMP = re.compile(r'^[\d\s:.,。，…]+$')
_HALLU_RE_SPLIT = re.compile(r'[,，、。.！!？?\s]+')


def _is_hallucination(text: str) -> bool:
    """检测 Whisper 常见幻觉输出，返回 True 表示应当过滤。"""
    if not text:
        return True
    t = text.strip()
    if not t:
        return True
    # 纯标点或特殊字符
    if _HALLU_RE_PUNCT.match(t):
        return True
    # 过短（单个汉字/字母/符号）
    if len(t) <= 1:
        return True
    # 只有整段由已知套话组成时才过滤，不能因正常请求引用套话而丢弃整句。
    normalize = lambda s: re.sub(r'[\W_]+', '', s.lower())
    known = {normalize(phrase) for phrase in _HALLUCINATION_PHRASES}
    phrases = [normalize(part) for part in re.split(r'[,，。！!？?；;\n]+', t)]
    phrases = [part for part in phrases if part]
    if phrases and all(part in known for part in phrases):
        return True
    # 单字符重复（如"啊啊啊啊"、"嗯嗯嗯嗯"）
    # Count actual characters, not separators. Two-character names repeated
    # twice (e.g. “晓蕾 晓蕾”) are legitimate wake phrases, not noise.
    compact = normalize(t)
    if len(set(compact)) == 1 and len(compact) >= 4:
        return True
    # 全部是数字或省略号组合（时间戳幻觉）
    if _HALLU_RE_TIMESTAMP.match(t):
        return True
    # 短语级重复（如"我会说,我会说,我会说,…"）
    segs = [s.strip() for s in _HALLU_RE_SPLIT.split(t) if s.strip()]
    if len(segs) >= 4 and len(set(segs)) <= 2:
        return True
    return False


# Compact T2S: only covers pairs Whisper commonly flips for short
# wake words.  With initial_prompt forcing simplified output this is a
# safety net, not the primary fix.
_SIMP_TRAD_PAIRS = {
    '學': '学', '與': '与', '個': '个', '們': '们', '這': '这',
    '來': '来', '說': '说', '見': '见', '會': '会', '對': '对',
    '時': '时', '過': '过', '還': '还', '進': '进', '現': '现',
    '發': '发', '開': '开', '電': '电', '機': '机', '經': '经',
    '動': '动', '點': '点', '問': '问', '關': '关', '應': '应',
    '體': '体', '論': '论', '讓': '让', '記': '记', '員': '员',
    '結': '结', '辦': '办', '識': '识', '響': '响', '顧': '顾',
    '國': '国', '際': '际', '區': '区', '報': '报', '華': '华',
    '網': '网', '權': '权', '選': '选', '傳': '传', '藝': '艺',
    '節': '节', '藥': '药', '觀': '观', '計': '计', '認': '认',
    '議': '议', '講': '讲', '證': '证', '讀': '读', '變': '变',
    '續': '续', '誰': '谁', '類': '类', '頭': '头', '龍': '龙',
    '風': '风', '雲': '云', '業': '业', '專': '专', '書': '书',
    '無': '无', '長': '长', '東': '东', '兩': '两', '麼': '么',
    '後': '后', '內': '内', '舊': '旧', '傑': '杰', '偉': '伟',
    '強': '强', '輝': '辉', '蘭': '兰', '蓮': '莲', '瑩': '莹',
    '穎': '颖', '瑤': '瑶', '豐': '丰', '麗': '丽', '舉': '举',
    '鄉': '乡', '買': '买', '亂': '乱', '絲': '丝', '嚴': '严',
}

def _t2s(text: str) -> str:
    """Convert Traditional → Simplified, but ONLY when the user's primary
    voice is NOT a traditional-using language.  If the user chose zh-TW,
    zh-HK, zh-MO, or ja, we preserve traditional output."""
    if getattr(state, "use_traditional", False):
        return text
    return ''.join(_SIMP_TRAD_PAIRS.get(ch, ch) for ch in text)


state = State()
_VAD_LOCK = threading.Lock()


class VadUnavailable(RuntimeError):
    """Raised when Silero VAD is unavailable for trimming."""

# Generated by `_load_or_create_token()` in main(). Held in memory and also
# written to SERVER_TOKEN_PATH so the in-process Rust client can read it.
_SERVER_TOKEN: str = ""


def _load_or_create_token() -> str:
    """Generate a per-launch random token, persist with mode 0o600.

    Always overwrites on startup so a stale token from a prior run cannot be
    reused. The Rust client reads SERVER_TOKEN_PATH per request (no caching).
    """
    POCKET_AGENT_HOME.mkdir(parents=True, exist_ok=True)
    token = secrets.token_urlsafe(32)
    # O_CREAT|O_WRONLY|O_TRUNC + 0o600. Removing first avoids races with a
    # symlinked target.
    try:
        os.unlink(SERVER_TOKEN_PATH)
    except FileNotFoundError:
        pass
    fd = os.open(
        SERVER_TOKEN_PATH,
        os.O_WRONLY | os.O_CREAT | os.O_EXCL,
        0o600,
    )
    with os.fdopen(fd, "w") as f:
        f.write(token)
    return token


def _check_bearer(auth_header: str) -> bool:
    if not auth_header.startswith("Bearer "):
        return False
    presented = auth_header[len("Bearer "):]
    return hmac.compare_digest(presented, _SERVER_TOKEN)


# --- App + middleware ---------------------------------------------------------

app = FastAPI(title="stt-server", docs_url=None, redoc_url=None)


@app.middleware("http")
async def upload_size_guard(request: Request, call_next):
    """SEC-003: refuse oversized uploads before the body is buffered.

    We rely on Content-Length because every multipart client in this stack
    (Rust reqwest::blocking::multipart and curl) sets it. Missing CL on a body
    method is treated as 411 Length Required rather than silently accepting an
    unknown-size stream.
    """
    if request.method in ("POST", "PUT", "PATCH"):
        cl = request.headers.get("content-length")
        if cl is None:
            return JSONResponse({"error": "length_required"}, status_code=411)
        try:
            n = int(cl)
        except ValueError:
            return JSONResponse({"error": "invalid_content_length"}, status_code=400)
        if n > MAX_UPLOAD_BYTES:
            return JSONResponse(
                {"error": "payload_too_large", "max_bytes": MAX_UPLOAD_BYTES},
                status_code=413,
            )
    return await call_next(request)


@app.middleware("http")
async def auth_and_origin_guard(request: Request, call_next):
    """SEC-RV-1-2: bearer token + Origin allowlist for voice-sample endpoints.

    Why both: a token alone leaks if a malicious page in the same browser
    profile coerces the user agent into replaying it (DNS rebinding, mDNS).
    Origin pins the request to a Tauri webview the user actually launched.
    """
    path = request.url.path
    if path in PROTECTED_PATHS or path.startswith("/kws/"):
        origin = request.headers.get("origin")
        # Origin may be absent on direct curl/Postman calls; we still require
        # one for protected paths so a CSRF-style cross-origin POST cannot
        # silently succeed.
        if origin is None or origin not in ALLOWED_ORIGINS:
            return JSONResponse({"error": "forbidden_origin"}, status_code=403)
        auth = request.headers.get("authorization", "")
        if not _check_bearer(auth):
            return JSONResponse({"error": "unauthorized"}, status_code=401)
    return await call_next(request)

# --- Helpers ------------------------------------------------------------------
def _read_wav_bytes(blob: bytes) -> tuple[np.ndarray, int]:
    """Parse WAV → (float32 mono samples in [-1, 1], 16000). SEC-003 magic check."""
    if len(blob) < 12 or blob[:4] != b"RIFF" or blob[8:12] != b"WAVE":
        raise HTTPException(status_code=415, detail={"error": "not_a_wav"})
    try:
        with wave.open(io.BytesIO(blob), "rb") as w:
            channels = w.getnchannels()
            sample_rate = w.getframerate()
            sample_width = w.getsampwidth()
            n_frames = w.getnframes()
            raw = w.readframes(n_frames)
    except wave.Error as e:
        raise HTTPException(
            status_code=415,
            detail={"error": "wav_parse_error", "msg": str(e)},
        )

    if channels != 1:
        raise HTTPException(status_code=415, detail={"error": "expected_mono"})
    if sample_width != 2:
        raise HTTPException(status_code=415, detail={"error": "expected_pcm16"})

    samples = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0

    if sample_rate != 16000:
        from math import gcd
        from scipy.signal import resample_poly
        g = gcd(16000, sample_rate)
        samples = resample_poly(samples, 16000 // g, sample_rate // g).astype(np.float32)
        sample_rate = 16000

    return samples, sample_rate


def _rms_dbfs(samples: np.ndarray) -> float:
    if samples.size == 0:
        return -120.0
    rms = float(np.sqrt(np.mean(samples * samples)))
    if rms <= 0:
        return -120.0
    return 20.0 * float(np.log10(rms))


def vad_segments(wav_path: str):
    """Silero VAD wrapper. The WAV is read with PA's own reader, not silero's
    read_audio: since silero-vad 6 that needs torchaudio or torchcodec, which
    it no longer installs, so every check failed on a fresh voice environment."""
    import torch
    samples, _ = _read_wav_bytes(Path(wav_path).read_bytes())
    with _VAD_LOCK:
        if state.vad is None or get_speech_timestamps is None:
            raise VadUnavailable("VAD model not loaded")
        segs = get_speech_timestamps(torch.from_numpy(samples), state.vad, sampling_rate=16000, return_seconds=True)
    return [{"start": float(s["start"]), "end": float(s["end"])} for s in segs]


_VAD_TRIM_PAD_SAMPLES = int(0.06 * 16000)  # ~60ms padding on each side
_VAD_TRIM_MIN_SPEECH_SAMPLES = int(0.3 * 16000)  # 0.3s minimum speech


def _merge_vad_ranges(segs, total_samples: int, pad_samples: int = _VAD_TRIM_PAD_SAMPLES) -> list[tuple[int, int]]:
    """Expand sample-index VAD segments by pad_samples and merge overlaps."""
    merged: list[tuple[int, int]] = []
    for seg in segs:
        start = max(0, int(seg["start"]) - pad_samples)
        end = min(total_samples, int(seg["end"]) + pad_samples)
        if end <= start:
            continue
        if merged and start <= merged[-1][1]:
            merged[-1] = (merged[-1][0], max(merged[-1][1], end))
        else:
            merged.append((start, end))
    return merged


def _vad_trim(samples_16k: np.ndarray) -> tuple[np.ndarray, float]:
    """Keep only Silero VAD speech segments from in-memory 16k float32 samples.

    Raises VadUnavailable when Silero VAD is not loaded (never falls back to
    the untrimmed clip).
    """
    if not VAD_AVAILABLE or get_speech_timestamps is None or state.vad is None:
        raise VadUnavailable("VAD model not loaded")
    import torch
    samples_16k = np.asarray(samples_16k, dtype=np.float32)
    with _VAD_LOCK:
        if state.vad is None:
            raise VadUnavailable("VAD model not loaded")
        segs = get_speech_timestamps(
            torch.from_numpy(samples_16k),
            state.vad,
            sampling_rate=16000,
            return_seconds=False,
        )
    if not segs:
        return np.empty(0, dtype=np.float32), 0.0
    merged = _merge_vad_ranges(segs, len(samples_16k))
    if not merged:
        return np.empty(0, dtype=np.float32), 0.0
    trimmed = np.concatenate([samples_16k[s:e] for s, e in merged]).astype(np.float32, copy=False)
    return trimmed, len(trimmed) / 16000.0

# --- Existing endpoints (Phase A contracts preserved) ------------------------

@app.post("/vad/check")
async def vad_check(file: UploadFile = File(...)):
    """Lightweight VAD check: does this audio contain human speech?
    Returns {"has_speech": bool, "speech_duration_s": float}
    """
    blob = await file.read()
    _wav_magic_or_415(blob)

    tmp_path = None
    try:
        with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as f:
            f.write(blob)
            tmp_path = f.name

        if state.vad is None:
            return {"has_speech": False, "speech_duration_s": 0.0}

        segments = vad_segments(tmp_path)
        if not segments:
            return {"has_speech": False, "speech_duration_s": 0.0}

        total = sum(s["end"] - s["start"] for s in segments)
        return {"has_speech": total >= 0.2, "speech_duration_s": round(total, 2)}
    except Exception as e:
        print(f"[stt-server] vad/check error: {e}", file=sys.stderr, flush=True)
        return {"has_speech": False, "speech_duration_s": 0.0}
    finally:
        if tmp_path:
            try: os.unlink(tmp_path)
            except OSError: pass


@app.get("/health")
async def health():
    return {
        "status": "ok",
        "model": state.whisper_name,
        "vad": "silero" if state.vad is not None else "none",
        # Lets a later PA find and replace a server an earlier PA left running.
        "pid": os.getpid(),
    }


def _wav_magic_or_415(blob: bytes):
    if len(blob) < 12 or blob[:4] != b"RIFF" or blob[8:12] != b"WAVE":
        raise HTTPException(status_code=415, detail={"error": "not_a_wav"})


@app.post("/transcribe")
async def transcribe(file: UploadFile = File(...)):
    blob = await file.read()
    _wav_magic_or_415(blob)

    tmp_path = None
    try:
        with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as f:
            f.write(blob)
            tmp_path = f.name

        # VAD short-circuit: skip Whisper on silent audio to avoid hallucination
        if state.vad is not None:
            try:
                segs = vad_segments(tmp_path)
            except Exception as e:
                print(f"[stt-server] vad pre-check error: {e}", file=sys.stderr, flush=True)
                segs = None
            if segs is not None and len(segs) == 0:
                print("[stt-server] vad: no speech, skipping Whisper",
                      file=sys.stderr, flush=True)
                return {"text": "", "language": "", "warning": "no speech"}

        t0 = time.time()
        segments, info = state.whisper.transcribe(
            tmp_path, beam_size=5, initial_prompt=state.whisper_prompt
        )
        text = _t2s(" ".join(seg.text.strip() for seg in segments).strip())
        elapsed = time.time() - t0
        print(f"[stt-server] transcribed in {elapsed:.1f}s lang={info.language}",
              file=sys.stderr, flush=True)

        # Filter hallucinations (including initial_prompt echo-back)
        if _is_hallucination(text):
            print(f"[stt-server] hallucination filtered: {text!r}",
                  file=sys.stderr, flush=True)
            return {"text": "", "language": info.language, "warning": "hallucination filtered"}

        if text:
            return {"text": text, "language": info.language}
        return {"text": "", "language": info.language, "warning": "empty result"}
    finally:
        if tmp_path:
            try:
                os.unlink(tmp_path)
            except OSError:
                pass


@app.post("/vad")
async def vad_endpoint(file: UploadFile = File(...)):
    if state.vad is None:
        raise HTTPException(status_code=503, detail={"error": "vad model not loaded"})

    blob = await file.read()
    _wav_magic_or_415(blob)

    tmp_path = None
    try:
        with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as f:
            f.write(blob)
            tmp_path = f.name

        t0 = time.time()
        segs = vad_segments(tmp_path)
        elapsed = time.time() - t0
        print(f"[stt-server] vad in {elapsed*1000:.0f}ms segments={len(segs)}",
              file=sys.stderr, flush=True)
        return {"has_speech": len(segs) > 0, "segments": segs}
    finally:
        if tmp_path:
            try:
                os.unlink(tmp_path)
            except OSError:
                pass


# --- Speaker embedding via Python onnxruntime (bypasses macOS 12 / ORT C API mismatch) ---

_SPEAKER_SESS = None  # lazily loaded

# HuggingFace URL for the 3D-Speaker ONNX model (sherpa-onnx project).
_SPEAKER_MODEL_HF_URL = (
    "https://huggingface.co/csukuangfj/speaker-embedding-models/resolve/main"
    "/3dspeaker_speech_campplus_sv_zh-cn_16k-common.onnx"
)


def _download_speaker_model(dest: Path) -> None:
    """Download the speaker ONNX model from HuggingFace."""
    import urllib.request
    dest.parent.mkdir(parents=True, exist_ok=True)
    tmp = dest.with_suffix(".onnx.tmp")
    try:
        print(f"[stt-server] downloading speaker model to {dest} ...", file=sys.stderr, flush=True)
        with urllib.request.urlopen(_SPEAKER_MODEL_HF_URL, timeout=30) as resp, open(tmp, "wb") as out:
            shutil.copyfileobj(resp, out)
        os.replace(tmp, dest)  # Path.rename fails on Windows when dest exists
        print(f"[stt-server] speaker model downloaded ({dest.stat().st_size // 1024 // 1024} MB)",
              file=sys.stderr, flush=True)
    except Exception as e:
        tmp.unlink(missing_ok=True)
        raise RuntimeError(f"failed to download speaker model: {e}") from e


def _get_speaker_session():
    """Lazy-load the 3dspeaker ONNX model (192-dim embeddings).
    Auto-downloads from HuggingFace on first use if missing.
    """
    global _SPEAKER_SESS
    if _SPEAKER_SESS is not None:
        return _SPEAKER_SESS
    model_path = MODELS_DIR / "sherpa-speaker" / "3dspeaker_speech_campplus_sv_zh-cn_16k-common.onnx"
    if not model_path.exists():
        _download_speaker_model(model_path)
    _SPEAKER_SESS = ort.InferenceSession(str(model_path))
    print(f"[stt-server] speaker model loaded from {model_path}", file=sys.stderr, flush=True)
    return _SPEAKER_SESS


def _resample_to_16k(samples: np.ndarray, sr: int) -> np.ndarray:
    if sr != 16000:
        from math import gcd
        from scipy.signal import resample_poly
        g = gcd(16000, sr)
        samples = resample_poly(samples, 16000 // g, sr // g).astype(np.float32)
    return np.asarray(samples, dtype=np.float32)


def _embedding_from_samples(samples_16k: np.ndarray) -> np.ndarray:
    """Extract 192-dim speaker embedding from 16kHz mono float32 samples.

    Returns np.ndarray of shape (192,) or raises ValueError.
    """
    import kaldi_native_fbank as knf

    # Compute 80-dim Fbank features
    opts = knf.FbankOptions()
    opts.frame_opts.samp_freq = 16000
    opts.frame_opts.frame_length_ms = 25
    opts.frame_opts.frame_shift_ms = 10
    opts.mel_opts.num_bins = 80
    opts.frame_opts.snip_edges = False
    opts.mel_opts.high_freq = -400  # -400 → samp_freq / 2

    fbank = knf.OnlineFbank(opts)
    fbank.accept_waveform(16000, samples_16k.tolist())
    fbank.input_finished()

    features = []
    for i in range(fbank.num_frames_ready):
        features.append(fbank.get_frame(i))

    if not features:
        raise ValueError("No features extracted (audio too short?)")

    feat_array = np.array(features, dtype=np.float32)
    # CMN, as sherpa-onnx does for CAM++. Without it the embedding tracks the
    # mic's noise floor: 3s of silence scored 0.40 against an enrolled voice.
    feat_array = feat_array - feat_array.mean(axis=0, keepdims=True)
    feat_array = np.expand_dims(feat_array, axis=0)  # [1, T, 80]

    # Run ONNX inference
    sess = _get_speaker_session()
    if sess is None:
        raise ValueError("Speaker model not found")

    outputs = sess.run(None, {"x": feat_array})
    embedding = outputs[0].flatten()  # (192,)
    return embedding


def _extract_embedding_from_wav(wav_path: str):
    """Extract 192-dim speaker embedding from a WAV file.

    Returns np.ndarray of shape (192,) or raises ValueError.
    """
    samples, sr = _read_wav_for_embedding(wav_path)
    samples_16k = _resample_to_16k(samples, sr)
    return _embedding_from_samples(samples_16k)


def _read_wav_for_embedding(wav_path: str):
    """Read WAV → (float32 mono samples, sample_rate)."""
    with wave.open(wav_path, "rb") as w:
        channels = w.getnchannels()
        sr = w.getframerate()
        sw = w.getsampwidth()
        n = w.getnframes()
        raw = w.readframes(n)

    # Convert to float32
    if sw == 2:
        samples = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0
    elif sw == 4:
        samples = np.frombuffer(raw, dtype=np.int32).astype(np.float32) / 2147483648.0
    else:
        raise ValueError(f"Unsupported sample width: {sw}")

    # Mix to mono
    if channels > 1:
        samples = samples.reshape(-1, channels).mean(axis=1)

    return samples, sr


@app.post("/speaker/embed")
async def speaker_embed(file: UploadFile = File(...), trimmed: Optional[str] = Form(None)):
    """Extract speaker embedding from WAV, return as base64.

    Returns: {"embedding": "<base64>", "dim": 192, "duration_s": float}
    When form field trimmed="1" is provided, also returns:
      "embedding_trimmed": "<base64>" | None,
      "speech_s": float | None,
      "trim_error": str | None
    """
    import base64

    blob = await file.read()
    _wav_magic_or_415(blob)

    tmp_path = None
    try:
        with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as f:
            f.write(blob)
            tmp_path = f.name

        samples, sr = _read_wav_for_embedding(tmp_path)
        duration_s = len(samples) / sr
        samples_16k = _resample_to_16k(samples, sr)

        embedding = _embedding_from_samples(samples_16k)
        emb_bytes = embedding.astype(np.float32).tobytes()
        emb_b64 = base64.b64encode(emb_bytes).decode("ascii")

        resp = {"embedding": emb_b64, "dim": len(embedding), "duration_s": round(duration_s, 2)}
        if trimmed == "1":
            emb_trimmed_b64 = None
            speech_s = None
            trim_error = None
            try:
                trimmed_samples, speech_secs = _vad_trim(samples_16k)
                speech_s = round(speech_secs, 2)
                if len(trimmed_samples) >= _VAD_TRIM_MIN_SPEECH_SAMPLES:
                    trimmed_emb = _embedding_from_samples(trimmed_samples)
                    emb_trimmed_b64 = base64.b64encode(
                        trimmed_emb.astype(np.float32).tobytes()
                    ).decode("ascii")
            except Exception as trim_exc:
                trim_error = str(trim_exc)
                speech_s = None
                emb_trimmed_b64 = None
            resp["embedding_trimmed"] = emb_trimmed_b64
            resp["speech_s"] = speech_s
            resp["trim_error"] = trim_error
        return resp
    except ValueError as e:
        raise HTTPException(status_code=400, detail={"error": str(e)})
    except Exception as e:
        raise HTTPException(status_code=500, detail={"error": str(e)})
    finally:
        if tmp_path:
            try:
                os.unlink(tmp_path)
            except OSError:
                pass


# --- Wake word detection via Python (bypasses macOS 12 ORT C API mismatch) ---

def _load_enrolled_voiceprints():
    """Load all enrolled voiceprints from ~/.pocket-agent/voiceprints/*.bin"""
    vp_dir = POCKET_AGENT_HOME / "voiceprints"
    if not vp_dir.exists():
        return {}
    voiceprints = {}
    for entry in sorted(vp_dir.iterdir()):
        if entry.suffix != ".bin":
            continue
        name = entry.stem
        data = entry.read_bytes()
        if len(data) % 4 != 0:
            continue
        emb = np.frombuffer(data, dtype=np.float32).copy()
        voiceprints[name] = emb
    return voiceprints


@app.post("/speaker/enroll")
async def speaker_enroll(file: UploadFile = File(...), name: str = Form("Me"),
                         source: str = Form("desktop")):
    """Enroll voice identity independently of the configured wake phrase.
    
    Saves {name}.bin (desktop mic) or {name}.phone.bin (phone mic). Existing
    legacy keywords are untouched.
    """
    import base64

    blob = await file.read()
    _wav_magic_or_415(blob)

    if not NAME_RE.match(name):
        raise HTTPException(status_code=400, detail="name must match [A-Za-z0-9_-]{1,32}")
    # The source picks the file, so only the allowlisted names reach a path.
    emb_path = voiceprint_file(VOICEPRINTS_DIR, name, source)
    if emb_path is None:
        raise HTTPException(status_code=422, detail="source must be desktop or phone")

    tmp_path = None
    try:
        with tempfile.NamedTemporaryFile(suffix=".wav", delete=False) as f:
            f.write(blob)
            tmp_path = f.name

        samples, sr = _read_wav_for_embedding(tmp_path)
        duration_s = len(samples) / sr

        # Enroll from speech only, the same way each sentence is checked.
        try:
            speech, speech_s = _vad_trim(_resample_to_16k(samples, sr))
        except VadUnavailable as e:
            raise HTTPException(status_code=503, detail={"error": str(e)})
        if speech_s < _ENROLL_MIN_SPEECH_S:
            raise HTTPException(status_code=400, detail={
                "error": f"只录到 {speech_s:.1f} 秒人声，请在录音时一直说话（至少 {_ENROLL_MIN_SPEECH_S:.0f} 秒）"})
        embedding = _embedding_from_samples(speech)
        emb_bytes = embedding.astype(np.float32).tobytes()
        emb_b64 = base64.b64encode(emb_bytes).decode("ascii")

        # Save embedding to disk
        VOICEPRINTS_DIR.mkdir(parents=True, exist_ok=True)
        emb_path.write_bytes(emb_bytes)

        # Enrollment stores voice identity only; KWS keywords are explicit settings.

        print(f"[stt-server] enrolled '{name}' from {source} (dim={len(embedding)}, dur={duration_s:.1f}s)",
              file=sys.stderr, flush=True)

        return {
            "ok": True,
            "speaker_id": name,
            "speech_s": round(speech_s, 2),
            "embedding": emb_b64,
            "dim": len(embedding),
            "duration_s": round(duration_s, 2),
        }
    except HTTPException:
        raise
    except ValueError as e:
        raise HTTPException(status_code=400, detail={"error": str(e)})
    except Exception as e:
        raise HTTPException(status_code=500, detail={"error": str(e)})
    finally:
        if tmp_path:
            try: os.unlink(tmp_path)
            except OSError: pass


_ENROLL_MIN_SPEECH_S = 1.0
# Present once voiceprints come from the CMN embedding; older ones are set aside.
_EMBEDDING_MARKER = ".embedding-cmn"


def _retire_pre_cmn_voiceprints():
    """Pre-CMN voiceprints sit in a different embedding space and would reject
    the owner, so rename them aside; PA then asks the user to record again.

    The first attempt records its start time, and only files older than that
    are retired: if a rename fails, a voiceprint recorded before the retry is
    kept rather than set aside as old."""
    marker = VOICEPRINTS_DIR / _EMBEDDING_MARKER
    if marker.exists():
        return
    VOICEPRINTS_DIR.mkdir(parents=True, exist_ok=True)
    pending = VOICEPRINTS_DIR / (_EMBEDDING_MARKER + ".pending")
    try:
        cutoff = float(pending.read_text().strip())
    except (OSError, ValueError):
        cutoff = time.time()
        pending.write_text(f"{cutoff}\n")
    for entry in VOICEPRINTS_DIR.glob("*.bin"):
        if entry.stat().st_mtime >= cutoff:
            continue
        # Never overwrite an earlier backup (rename replaces on POSIX, fails on Windows).
        backup = entry.with_name(entry.name + ".pre-cmn")
        n = 1
        while backup.exists():
            backup = entry.with_name(f"{entry.name}.pre-cmn.{n}")
            n += 1
        entry.rename(backup)
        print(f"[stt-server] retired old voiceprint {entry.name}; record it again",
              file=sys.stderr, flush=True)
    marker.write_text("1\n")
    pending.unlink(missing_ok=True)


@app.post("/speaker/train")
async def speaker_train():
    raise HTTPException(status_code=410, detail="Set an explicit wake phrase and use KWS testing; transcription training is retired.")


# KWS uses unique temporary files only when extracting an owner embedding.
from wake_kws import WakeError, WakeKws, effective_voiceprint, engine_error, voiceprint_file
from starlette.concurrency import run_in_threadpool


def _kws_verify(samples, speaker, source):
    ref_path = effective_voiceprint(VOICEPRINTS_DIR, speaker, source)
    if ref_path is None or len(samples) < 8000:
        return 0.0
    ref = np.frombuffer(ref_path.read_bytes(), dtype=np.float32)
    # Closed before wave and the embedder reopen it: Windows refuses a second
    # open of a NamedTemporaryFile that is still open.
    f = tempfile.NamedTemporaryFile(suffix=".wav", delete=False)
    f.close()
    try:
        with wave.open(f.name, "wb") as w:
            w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000)
            w.writeframes((np.clip(samples, -1, 1) * 32767).astype("<i2").tobytes())
        embedding = _extract_embedding_from_wav(f.name)
    finally:
        os.unlink(f.name)
    if ref.shape != embedding.shape:
        return 0.0
    norm = float(np.linalg.norm(ref) * np.linalg.norm(embedding))
    return float(np.dot(ref, embedding) / norm) if norm > 0 else 0.0


kws = WakeKws(MODELS_DIR, VOICEPRINTS_DIR, _kws_verify)


async def _kws_call(fn, *args):
    # Coded errors let the UI explain the problem; raw text stays in this log.
    try:
        return await run_in_threadpool(fn, *args)
    except WakeError as e:
        raise HTTPException(status_code=e.status,
                            detail={"code": e.code, "params": e.params, "message": str(e)})
    except (ValueError, KeyError, AssertionError) as e:
        raise HTTPException(status_code=422, detail=str(e))
    except Exception as e:
        print(f"[stt-server] wake detector error: {e}", file=sys.stderr, flush=True)
        raise HTTPException(status_code=503,
                            detail={"code": "wake_engine_unavailable", "params": {},
                                    "message": "Wake detector unavailable"})


@app.get("/kws/status")
def kws_status():
    return kws.status()


@app.get("/kws/pronounce")
async def kws_pronounce(phrase: str = ""):
    return await _kws_call(kws.pronounce, phrase)


@app.post("/kws/install")
async def kws_install():
    return await _kws_call(kws.install)


@app.post("/kws/session")
async def kws_session(request: Request):
    config = await request.json()
    return {"session": await _kws_call(kws.create, config)}


@app.delete("/kws/session/{sid}")
def kws_close(sid: str):
    kws.close(sid)
    return {"ok": True}


@app.post("/kws/audio/{sid}")
async def kws_audio(sid: str, request: Request, sequence: int = 0):
    blob = await request.body()
    if not blob or len(blob) % 2 or len(blob) > 32000:
        raise HTTPException(status_code=422, detail="Expected at most one second of PCM16 mono at 16 kHz")
    samples = np.frombuffer(blob, dtype="<i2").astype(np.float32) / 32768.0
    return await _kws_call(kws.feed, sid, samples, sequence)


@app.post("/kws/check")
async def kws_check(file: UploadFile = File(...), config: str = Form(...), starts_ms: str = Form("0")):
    blob = await file.read()
    samples, sr = _read_wav_bytes(blob)
    if sr != 16000 or len(samples) > 160000:
        raise HTTPException(status_code=422, detail="Expected up to 10 seconds at 16 kHz")
    try:
        parsed = json.loads(config)
    except ValueError:
        raise HTTPException(status_code=422, detail="Invalid wake configuration")
    # Comma-separated start offsets in ms (barge-in sends several; see wake_kws.check).
    try:
        starts = [int(x) for x in starts_ms.split(",")]
    except ValueError:
        starts = []
    if not 1 <= len(starts) <= 8 or any(not 0 <= s <= 2500 for s in starts):
        raise HTTPException(status_code=422, detail="Invalid start offsets")
    return await _kws_call(kws.check, parsed, samples, starts)


@app.post("/wake/check")
async def retired_wake_check():
    raise HTTPException(status_code=410, detail="Use configured KWS detection")

# --- Startup Self-Check -------------------------------------------------------

def _startup_selfcheck() -> list[str]:
    """Validate all required dependencies and models are available.
    Returns a list of warnings (non-fatal); raises SystemExit on fatal errors.
    """
    import importlib
    fatal: list[str] = []
    warnings: list[str] = []

    # 1. Required Python packages (import_name -> pip_name)
    required_packages = {
        "numpy":            "numpy<2.0",
        "faster_whisper":   "faster-whisper>=1.0.0",
        "onnxruntime":      "onnxruntime>=1.17",
        "fastapi":          "fastapi>=0.110",
        "uvicorn":          "uvicorn>=0.27",
        "scipy":            "scipy>=1.10",
        "kaldi_native_fbank": "kaldi-native-fbank>=1.0",
        "edge_tts":         "edge-tts>=7.3.1",
    }
    optional_packages = {
        "silero_vad":       "silero-vad>=5.1",
        "pypinyin":         "pypinyin>=0.51",
    }

    for mod, pip in required_packages.items():
        try:
            importlib.import_module(mod)
        except ImportError:
            fatal.append(f"MISSING: {pip} (import '{mod}' failed)")

    for mod, pip in optional_packages.items():
        try:
            importlib.import_module(mod)
        except ImportError:
            warnings.append(f"optional {pip} not installed — some features disabled")

    # 2. Required model files
    speaker_model_path = MODELS_DIR / "sherpa-speaker" / "3dspeaker_speech_campplus_sv_zh-cn_16k-common.onnx"
    if not speaker_model_path.exists():
        # Attempt auto-download
        # Only voiceprints need it: transcription starts without it, and the
        # download is retried when a voiceprint is first used.
        try:
            _download_speaker_model(speaker_model_path)
        except Exception as e:
            warnings.append(f"speaker model {speaker_model_path.name} unavailable (auto-download failed: {e})"
                            " — voiceprint checks unavailable until it downloads")

    # 3. Verify speaker model loads
    if speaker_model_path.exists():
        try:
            ort.InferenceSession(str(speaker_model_path))
        except Exception as e:
            warnings.append(f"speaker model {speaker_model_path.name} corrupt ({e}) — voiceprint checks unavailable;"
                            " delete it and restart to re-download")

    # 4. Verify av (PyAV) — common source of build failures
    try:
        importlib.import_module("av")
    except ImportError:
        hint = ("If install fails on x86_64 macOS: brew install pkg-config ffmpeg" if sys.platform == "darwin"
                else "If install fails, use a 64-bit Python 3.10-3.12, which has prebuilt PyAV wheels")
        fatal.append(f"MISSING: av>=12.0.0,<13 (PyAV). {hint}")

    # 5. sherpa-onnx native libs only fail at load time (e.g. on macOS < 13.4),
    # so import it for real. Wake word and owner voice checks depend on it;
    # everything else keeps working.
    wake_error = engine_error()
    if wake_error is not None:
        detail = ", ".join(f"{k}={v}" for k, v in wake_error.params.items())
        warnings.append(f"sherpa-onnx does not load ({wake_error.code}{': ' + detail if detail else ''})"
                        " — wake word and voiceprint checks unavailable")

    # Report
    for w in warnings:
        print(f"[stt-server] ⚠  {w}", file=sys.stderr, flush=True)

    if fatal:
        print("[stt-server] ✗ STARTUP SELF-CHECK FAILED:", file=sys.stderr, flush=True)
        for f_err in fatal:
            print(f"[stt-server]   ✗ {f_err}", file=sys.stderr, flush=True)
        print("[stt-server] Fix the above issues and restart.", file=sys.stderr, flush=True)
        raise SystemExit(1)
    elif warnings:
        print(f"[stt-server] ✓ self-check passed with {len(warnings)} warning(s)",
              file=sys.stderr, flush=True)
    else:
        print("[stt-server] ✓ self-check passed (all dependencies & models OK)",
              file=sys.stderr, flush=True)

    return warnings


# --- Entrypoint ---------------------------------------------------------------

def main():
    # Startup self-check: fail fast if dependencies or models are missing.
    _startup_selfcheck()

    parser = argparse.ArgumentParser(description="STT resident HTTP server")
    parser.add_argument("--port", type=int, default=8651)
    parser.add_argument("--model", type=str, default="tiny")
    parser.add_argument("--device", type=str, default="cpu")
    parser.add_argument("--compute-type", type=str, default="int8")
    parser.add_argument("--no-vad", action="store_true")
    parser.add_argument("--lang-prompt", type=str, default="",
                        help="initial_prompt for Whisper to control output script "
                             "(e.g. simplified vs traditional Chinese)")
    args = parser.parse_args()

    # SEC-RV-1-2: mint a per-launch bearer token before any endpoint is
    # reachable. Rust client reads SERVER_TOKEN_PATH per request.
    global _SERVER_TOKEN
    _SERVER_TOKEN = _load_or_create_token()
    print(f"[stt-server] auth token written to {SERVER_TOKEN_PATH}",
          file=sys.stderr, flush=True)

    print(f"[stt-server] loading Whisper '{args.model}' on {args.device}...",
          file=sys.stderr, flush=True)
    t0 = time.time()
    state.whisper = WhisperModel(
        args.model, device=args.device, compute_type=args.compute_type
    )
    state.whisper_name = args.model
    print(f"[stt-server] Whisper loaded in {time.time()-t0:.1f}s",
          file=sys.stderr, flush=True)

    if not args.no_vad:
        if not VAD_AVAILABLE:
            print("[stt-server] silero_vad not installed — continuing without VAD",
                  file=sys.stderr, flush=True)
        else:
            print("[stt-server] loading Silero VAD (onnx)...",
                  file=sys.stderr, flush=True)
            t1 = time.time()
            try:
                state.vad = load_silero_vad(onnx=True)
                print(f"[stt-server] VAD loaded in {time.time()-t1:.1f}s",
                      file=sys.stderr, flush=True)
            except Exception as e:
                print(f"[stt-server] VAD load failed ({e}); continuing without VAD",
                      file=sys.stderr, flush=True)
                state.vad = None

    # Wake detection uses sherpa-onnx KWS; Whisper is only for normal dictation.
    # Build Whisper initial_prompt from --lang-prompt flag.
    # "trad" → traditional Chinese, "ja" → Japanese, empty → simplified Chinese.
    _lp = args.lang_prompt.strip()
    if _lp in ("trad", "ja"):
        state.whisper_prompt = "以下是繁體中文的句子。"
        state.use_traditional = True
    else:
        state.whisper_prompt = "以下是普通话的句子。"
        state.use_traditional = False
    print(f"[stt-server] whisper initial_prompt: {state.whisper_prompt!r}",
          file=sys.stderr, flush=True)

    try:
        _retire_pre_cmn_voiceprints()
    except OSError as e:
        # Keep speech-to-text up; the next start retries. A voiceprint left in
        # place scores in the wrong space until it is retired or re-recorded.
        print(f"[stt-server] could not retire old voiceprints: {e}", file=sys.stderr, flush=True)

    # Pre-load speaker model at startup (instead of lazy on first request)
    try:
        _get_speaker_session()
    except Exception as e:
        print(f"[stt-server] ⚠  speaker model not loaded ({e}) — voiceprint checks unavailable",
              file=sys.stderr, flush=True)

    print(f"[stt-server] listening on :{args.port}", file=sys.stderr, flush=True)
    uvicorn.run(
        app,
        host="127.0.0.1",
        port=args.port,
        log_level="warning",
        access_log=False,
    )


if __name__ == "__main__":
    main()
