"""Local keyword spotting. No transcription, no network access during detection."""
from collections import OrderedDict
from functools import lru_cache
from pathlib import Path
import hashlib
import math
import os
import platform
import re
import shutil
import sys
import tarfile
import tempfile
import threading
import time
import uuid
import urllib.request

import numpy as np

MODEL_ID = 'sherpa-onnx-kws-zipformer-zh-en-3M-2025-12-20'
MODEL_URL = f'https://github.com/k2-fsa/sherpa-onnx/releases/download/kws-models/{MODEL_ID}.tar.bz2'
ARCHIVE_SHA256 = '68447f4fbc67e70eee3a93961f36e81e98f47aef73ce7e7ca00885c6cd3616a6'
SUFFIX = 'epoch-13-avg-2-chunk-16-left-64'
FILES = [f'encoder-{SUFFIX}.int8.onnx', f'decoder-{SUFFIX}.onnx',
         f'joiner-{SUFFIX}.int8.onnx', 'tokens.txt', 'en.phone']
# sherpa-onnx 1.12.26 needs this; requirements-stt.txt picks 1.10.46 below it.
NATIVE_MIN_MACOS = '13.4'
# How a last split piece sounds as an English suffix instead of a letter name:
# "pock+y" is "pock-ee" (ROCKY, BECKY), not "pock-why".
SUFFIX_SOUNDS = {'Y': ['IY0']}


class WakeError(ValueError):
    """A wake failure the settings UI can explain: a stable `code` plus `params`."""
    def __init__(self, code, message, status=422, **params):
        super().__init__(message)
        self.code, self.status, self.params = code, status, params


_engine = []


def engine_error():
    """None when sherpa_onnx loads, else the WakeError saying why. The native
    libraries cannot change while the server runs, so this is decided once."""
    if not _engine:
        try:
            import sherpa_onnx  # noqa: F401
            _engine.append(None)
        except Exception as e:
            print(f'[wake] sherpa_onnx failed to load: {e}', file=sys.stderr, flush=True)
            current = platform.mac_ver()[0]
            if current and _version(current) < _version(NATIVE_MIN_MACOS):
                _engine.append(('wake_engine_unsupported_os', dict(current=current, required=NATIVE_MIN_MACOS)))
            else:
                _engine.append(('wake_engine_unavailable', {}))
    if _engine[0] is None:
        return None
    code, params = _engine[0]
    return WakeError(code, 'Wake detector unavailable', status=503, **params)


def _version(text):
    return tuple(int(p) for p in re.findall(r'\d+', text)[:3])


@lru_cache(maxsize=2)
def _lexicon_words(path):
    with open(path, encoding='utf-8') as f:
        return frozenset(line.split(' ', 1)[0] for line in f if line.strip())


@lru_cache(maxsize=2)
def _table(path, values):
    """First column -> second column (tokens.txt) or remaining columns (lexicon)."""
    with open(path, encoding='utf-8') as f:
        rows = (line.split() for line in f)
        return {r[0]: (r[1:] if values else r[1]) for r in rows if len(r) >= 2}


def text2token(text, tokens, lexicon):
    """phone+ppinyin tokens for `text`, or [] when a word or token is unknown.
    Ported from sherpa-onnx 1.12.26 sherpa_onnx/utils.py text2token (Apache-2.0),
    which sherpa-onnx 1.10.46 (used on macOS < 13.4) does not have.
    Addition: a word joined with `+` (from pronounceable_text) is read piece by
    piece, with a final suffix piece after a consonant read from SUFFIX_SOUNDS."""
    from pypinyin import pinyin
    from pypinyin.contrib.tone_convert import to_finals_tone, to_initials
    phones, table = _table(lexicon, True), _table(tokens, False)
    result = []
    for word in text.split():
        if word in phones:
            result += phones[word]
        elif '+' in word:
            pieces = word.split('+')
            for i, piece in enumerate(pieces):
                if (i == len(pieces) - 1 and piece in SUFFIX_SOUNDS
                        and pieces[i - 1][-1] not in 'AEIOUY'):
                    result += SUFFIX_SOUNDS[piece]
                elif piece in phones:
                    result += phones[piece]
                else:
                    return []
        elif re.fullmatch(r'[\u4e00-\u9fff]+', word):
            for x in (p[0] for p in pinyin(word)):
                parts = [part for part in (to_initials(x, strict=False), to_finals_tone(x, strict=False)) if part]
                result += parts or [x]
        else:
            return []
    return result if all(t in table for t in result) else []


def split_word(word, words):
    """Spell an out-of-dictionary word with dictionary pieces. Single-letter
    pieces are read as letter names ("Z" -> "zee"), so the fewest of those wins,
    then the fewest pieces. None when no split exists."""
    best = [None] * (len(word) + 1)
    best[0] = (0, 0, ())
    for end in range(1, len(word) + 1):
        for start in range(end):
            piece = word[start:end]
            if best[start] is None or piece not in words:
                continue
            singles, count, pieces = best[start]
            candidate = (singles + (len(piece) == 1), count + 1, pieces + (piece,))
            if best[end] is None or candidate[:2] < best[end][:2]:
                best[end] = candidate
    return list(best[-1][2]) if best[-1] else None


def pronounceable_text(phrase, words):
    """Upper-case `phrase` with every English word missing from the dictionary
    replaced by its pieces, joined with `+` so text2token can tell them from
    words the user typed apart ("pock y"). Only the pronunciation input
    changes; the saved phrase and the keyword label keep the user's spelling."""
    def replace(match):
        word = match.group(0)
        if word in words:
            return word
        pieces = split_word(word, words)
        if pieces is None:
            raise WakeError('wake_phrase_unpronounceable', f'No pronunciation for "{word.lower()}"',
                            word=word.lower())
        return '+'.join(pieces)
    return re.sub(r'[A-Z]+', replace, phrase.upper())


def validate_phrase(phrase):
    phrase = phrase.strip()
    if not phrase:
        raise WakeError('wake_phrase_empty', 'Set a wake phrase first.')
    if not 2 <= len(phrase) <= 48 or not re.fullmatch(r'[A-Za-z\u4e00-\u9fff ]+', phrase):
        raise WakeError('wake_phrase_invalid', 'Use 2–48 Chinese or English characters and spaces for the wake phrase.')
    return phrase


# One speaker may hold a sample per microphone; scoring uses the one for the
# current audio source (see effective_voiceprint).
VOICE_SOURCES = {'desktop': '.bin', 'phone': '.phone.bin'}


def voiceprint_file(voiceprints, speaker, source):
    """Where `source`'s sample of `speaker` lives; None for names or sources off the allowlist."""
    if not re.fullmatch(r'[A-Za-z0-9_-]{1,32}', speaker or '') or source not in VOICE_SOURCES:
        return None
    return Path(voiceprints) / (speaker + VOICE_SOURCES[source])


def effective_voiceprint(voiceprints, speaker, source):
    """The one sample to score against while listening on `source`: the phone
    sample on the phone when there is one, otherwise the desktop sample; None
    means no voiceprint (fail closed)."""
    candidates = ['phone', 'desktop'] if source == 'phone' else ['desktop']
    for candidate in candidates:
        path = voiceprint_file(voiceprints, speaker, candidate)
        if path is not None and path.is_file():
            return path
    return None


def validate_config(config):
    if not isinstance(config, dict) or not isinstance(config.get('phrase'), str):
        raise ValueError('Invalid wake configuration')
    phrase = validate_phrase(config['phrase'])
    threshold = config.get('kws_threshold', 0.25)
    speaker_threshold = config.get('speaker_threshold', 0.40)
    if (not isinstance(threshold, (int, float)) or not math.isfinite(threshold)
            or not 0.05 <= threshold <= 0.9):
        raise ValueError('Invalid keyword threshold')
    if (not isinstance(speaker_threshold, (int, float)) or not math.isfinite(speaker_threshold)
            or not 0.3 <= speaker_threshold <= 0.9):
        raise ValueError('Invalid speaker threshold')
    owner_only = config.get('owner_only', True)
    if not isinstance(owner_only, bool):
        raise ValueError('Invalid owner-only setting')
    voice_source = config.get('voice_source', 'desktop')
    if voice_source not in VOICE_SOURCES:
        raise ValueError('Invalid voice source')
    speaker = config.get('speaker', '')
    if not isinstance(speaker, str) or (owner_only and not re.fullmatch(r'[A-Za-z0-9_-]{1,32}', speaker)):
        raise WakeError('voiceprint_missing', 'Enroll your voice before enabling owner-only wake.')
    return dict(phrase=phrase, kws_threshold=threshold, speaker_threshold=speaker_threshold,
                owner_only=owner_only, speaker=speaker, voice_source=voice_source)


class WakeKws:
    def __init__(self, model_root, voiceprints, verify):
        self.path = Path(model_root) / MODEL_ID
        self.voiceprints = Path(voiceprints)
        self.verify = verify
        self.lock = threading.RLock()
        self.install_lock = threading.Lock()
        self.models = OrderedDict()
        self.sessions = {}

    def status(self):
        files = all((self.path / f).is_file() for f in FILES)
        error = engine_error()
        return dict(model=MODEL_ID, ready=files and error is None, model_ready=files,
                    error=None if error is None else dict(code=error.code, params=error.params))

    def install(self):
        with self.install_lock:
            if self.status()['ready']:
                return self.status()
            self.path.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.TemporaryDirectory(dir=self.path.parent) as tmp:
                archive = Path(tmp) / 'model.tar.bz2'
                with urllib.request.urlopen(MODEL_URL, timeout=60) as src, archive.open('wb') as dst:
                    total = 0
                    while True:
                        chunk = src.read(1024 * 1024)
                        if not chunk:
                            break
                        total += len(chunk)
                        if total > 64 * 1024 * 1024:
                            raise ValueError('Model download exceeds size limit')
                        dst.write(chunk)
                if hashlib.sha256(archive.read_bytes()).hexdigest() != ARCHIVE_SHA256:
                    raise ValueError('Model checksum mismatch; download discarded')
                staged = Path(tmp) / 'model'
                staged.mkdir()
                with tarfile.open(archive) as tar:
                    for name in FILES:
                        member = tar.getmember(f'{MODEL_ID}/{name}')
                        if not member.isfile() or member.size > 32 * 1024 * 1024:
                            raise ValueError('Invalid model archive')
                        with tar.extractfile(member) as src, (staged / name).open('wb') as dst:
                            shutil.copyfileobj(src, dst)
                self.path.mkdir(exist_ok=True)
                for name in FILES:
                    (staged / name).replace(self.path / name)
            return self.status()

    def pronounce(self, phrase):
        """What the detector would listen for, without loading the engine."""
        text, tokens = self._pronounce(validate_phrase(phrase))
        return dict(text=text, tokens=tokens)

    def _pronounce(self, phrase):
        if not all((self.path / f).is_file() for f in FILES):
            raise WakeError('wake_model_missing', 'Download the wake model in Settings first.')
        lexicon = str(self.path / 'en.phone')
        text = pronounceable_text(phrase, _lexicon_words(lexicon))
        tokens = text2token(text, str(self.path / 'tokens.txt'), lexicon)
        if not tokens:
            raise WakeError('wake_phrase_unpronounceable', 'Unable to convert this wake phrase to pronunciations',
                            word=phrase)
        return text, tokens

    def _model(self, config):
        key = (config['phrase'], config['kws_threshold'])
        if key in self.models:
            self.models.move_to_end(key)
            return self.models[key]
        error = engine_error()
        if error is not None:
            raise error
        import sherpa_onnx
        text, tokens = self._pronounce(config['phrase'])
        print(f'[wake] phrase "{config["phrase"]}" -> {text} -> {" ".join(tokens)}', file=sys.stderr, flush=True)
        keyword = ' '.join(tokens) + ' @' + config['phrase'].replace(' ', '_')
        # KeywordSpotter reads the file during construction only. The file is
        # closed before sherpa opens it: Windows refuses a second open of a
        # NamedTemporaryFile that is still open.
        f = tempfile.NamedTemporaryFile(mode='w', suffix='.txt', encoding='utf-8', delete=False)
        try:
            with f:
                f.write(keyword + '\n')
            model = sherpa_onnx.KeywordSpotter(
                tokens=str(self.path / 'tokens.txt'), encoder=str(self.path / FILES[0]),
                decoder=str(self.path / FILES[1]), joiner=str(self.path / FILES[2]),
                keywords_file=f.name, keywords_threshold=config['kws_threshold'],
                num_threads=2, provider='cpu')
        finally:
            os.unlink(f.name)
        self.models[key] = model
        while len(self.models) > 2:
            self.models.popitem(last=False)
        return model

    def create(self, config):
        with self.lock:
            config = validate_config(config)
            if config['owner_only'] and not effective_voiceprint(self.voiceprints, config['speaker'],
                                                                 config['voice_source']):
                raise WakeError('voiceprint_missing', 'No voiceprint for the selected speaker. Record your voice first.')
            now = time.monotonic()
            self.sessions = {k: v for k, v in self.sessions.items() if now - v['time'] < 30}
            if len(self.sessions) >= 4:
                raise ValueError('Too many wake detection sessions')
            model = self._model(config)
            sid = uuid.uuid4().hex
            self.sessions[sid] = dict(config=config, model=model, stream=model.create_stream(),
                                      audio=np.empty(0, dtype=np.float32), time=now, seq=0,
                                      cooldown=0.0)
            return sid

    def close(self, sid):
        with self.lock:
            self.sessions.pop(sid, None)

    def feed(self, sid, samples, sequence, final=False):
        with self.lock:
            s = self.sessions.get(sid)
            if s is None:
                raise ValueError('Wake session expired; restart listening')
            now = time.monotonic()
            if now - s['time'] > 30 or sequence != s['seq']:
                self.close(sid)
                raise ValueError('Wake audio sequence interrupted; restart listening')
            if len(samples) > 16000 * 10 or not np.isfinite(samples).all():
                raise ValueError('Invalid wake audio')
            s['time'] = now; s['seq'] += 1
            result = dict(keyword_match=False, speaker_match=False, score=0.0, keyword_text='')
            # Break long test/interrupt recordings into the same blocks as live input.
            for offset in range(0, len(samples), 3200):
                block = samples[offset:offset + 3200]
                if now < s['cooldown']:
                    continue
                s['audio'] = np.concatenate((s['audio'], block))[-16000 * 5:]
                s['stream'].accept_waveform(16000, block)
                result = self._decode(s)
                if result['keyword_match']:
                    break
            if final and not result['keyword_match']:
                s['stream'].accept_waveform(16000, np.zeros(8000, dtype=np.float32))
                s['stream'].input_finished()
                result = self._decode(s)
            return result

    def check(self, config, samples, starts_ms=(0,)):
        """One-shot check of a clip. Each start offset decodes the clip from
        that point in a fresh stream: whether the spotter fires depends on where
        the clip starts. The first keyword whose speaker also matches wins; a
        keyword rejected by the voiceprint does not stop the other offsets."""
        best = None
        for ms in starts_ms:
            sid = self.create(config)
            try:
                r = self.feed(sid, samples[ms * 16:], 0, True)
            finally:
                self.close(sid)
            r = dict(r, start_ms=ms)
            if r['keyword_match'] and r['speaker_match']:
                return r
            if best is None or (r['keyword_match'] and not best['keyword_match']):
                best = r
        return best

    def _decode(self, s):
        model, stream, config = s['model'], s['stream'], s['config']
        while model.is_ready(stream):
            model.decode_stream(stream)
            if model.get_result(stream):
                score = 0.0
                matched = not config['owner_only']
                if config['owner_only']:
                    timestamps = model.timestamps(stream)
                    duration = (timestamps[-1] - timestamps[0] + 0.6) if timestamps else 3.0
                    phrase_audio = s['audio'][-int(min(5.0, max(0.5, duration)) * 16000):]
                    score = float(self.verify(phrase_audio, config['speaker'], config['voice_source']))
                    matched = math.isfinite(score) and score >= config['speaker_threshold']
                model.reset_stream(stream)
                s['audio'] = np.empty(0, dtype=np.float32)
                s['cooldown'] = time.monotonic() + 1.5
                return dict(keyword_match=True, speaker_match=matched, score=score,
                            keyword_text=config['phrase'])
        return dict(keyword_match=False, speaker_match=False, score=0.0, keyword_text='')
