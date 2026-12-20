"""Local word-level transcription via faster-whisper + multi-language caption translation."""

from __future__ import annotations

import subprocess
import threading
import uuid
import wave
from pathlib import Path
from typing import Optional

import numpy as np

from backend.ingest import FFMPEG_BIN
from backend.models import WordItem

_MODEL_LOCK = threading.Lock()
_MODEL_CACHE: dict[str, object] = {}


def extract_wav_16k(video_path: Path, wav_path: Path) -> Path:
    wav_path.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [
            FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
            "-i", str(video_path),
            "-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le",
            str(wav_path),
        ],
        check=True,
    )
    return wav_path


def get_whisper_model(model_size: str = "base"):
    from faster_whisper import WhisperModel

    size = model_size if model_size in ("tiny", "base", "small", "medium") else "base"
    with _MODEL_LOCK:
        if size not in _MODEL_CACHE:
            _MODEL_CACHE[size] = WhisperModel(size, device="cpu", compute_type="int8")
        return _MODEL_CACHE[size]


def _load_wav_float32(wav_path: Path) -> np.ndarray:
    """Load 16kHz mono PCM16 WAV into float32 array in [-1, 1], bypassing PyAV version quirks."""
    with wave.open(str(wav_path), "rb") as wf:
        raw = wf.readframes(wf.getnframes())
    return np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0


def transcribe_media(
    wav_path: Path,
    model_size: str = "base",
    spoken_language: str = "auto",
) -> tuple[list[WordItem], list[dict], str]:
    """Run local faster-whisper transcription and return (words, segments, detected_lang)."""
    model = get_whisper_model(model_size)
    lang_arg = None if (not spoken_language or spoken_language == "auto") else spoken_language
    audio_np = _load_wav_float32(wav_path)

    segments_iter, info = model.transcribe(
        audio_np,
        language=lang_arg,
        word_timestamps=True,
        vad_filter=True,
        vad_parameters={"min_silence_duration_ms": 300},
    )

    words: list[WordItem] = []
    segments: list[dict] = []
    for seg in segments_iter:
        seg_words: list[WordItem] = []
        if seg.words:
            for w in seg.words:
                txt = (w.word or "").strip()
                if not txt:
                    continue
                st = float(max(0.0, w.start))
                en = float(max(st + 0.04, w.end))
                item = WordItem(
                    id=uuid.uuid4().hex[:8],
                    word=txt,
                    display_word=txt,
                    start=round(st, 3),
                    end=round(en, 3),
                    probability=round(float(getattr(w, "probability", 1.0) or 1.0), 3),
                )
                seg_words.append(item)
                words.append(item)
        else:
            # Fallback proportional word split if word timestamps empty
            raw_tokens = (seg.text or "").strip().split()
            if raw_tokens:
                dur = max(0.2, float(seg.end) - float(seg.start))
                step = dur / len(raw_tokens)
                for idx, tok in enumerate(raw_tokens):
                    st = float(seg.start) + idx * step
                    en = st + max(0.05, step)
                    item = WordItem(
                        id=uuid.uuid4().hex[:8],
                        word=tok,
                        display_word=tok,
                        start=round(st, 3),
                        end=round(en, 3),
                    )
                    seg_words.append(item)
                    words.append(item)

        if seg_words:
            segments.append(
                {
                    "start": round(float(seg_words[0].start), 3),
                    "end": round(float(seg_words[-1].end), 3),
                    "text": (seg.text or "").strip(),
                }
            )

    detected_lang = getattr(info, "language", None) or (lang_arg or "en")
    return words, segments, detected_lang


def translate_words(
    words: list[WordItem],
    target_lang: Optional[str],
    source_lang: str = "auto",
) -> list[WordItem]:
    """Translate caption display words into target_lang while preserving original audio timing."""
    if not words or not target_lang or target_lang.lower() in ("none", "", source_lang.lower()):
        return words

    try:
        from deep_translator import GoogleTranslator

        translator = GoogleTranslator(source="auto", target=target_lang)
    except Exception:
        return words

    # Group into natural phrase chunks (~5-7 words or ending in punctuation)
    chunks: list[list[WordItem]] = []
    cur: list[WordItem] = []
    for w in words:
        cur.append(w)
        if len(cur) >= 7 or w.word.endswith((".", "!", "?", ",")):
            chunks.append(cur)
            cur = []
    if cur:
        chunks.append(cur)

    translated_items: list[WordItem] = []
    for chunk in chunks:
        src_text = " ".join(w.display_word for w in chunk).strip()
        if not src_text:
            continue
        try:
            tr_text = translator.translate(src_text) or src_text
        except Exception:
            translated_items.extend(chunk)
            continue

        tr_tokens = [tok for tok in tr_text.strip().split() if tok]
        if not tr_tokens:
            translated_items.extend(chunk)
            continue

        c_start = chunk[0].start
        c_end = max(c_start + 0.12, chunk[-1].end)
        total_chars = max(1, sum(len(tok) for tok in tr_tokens))
        cursor = c_start
        for idx, tok in enumerate(tr_tokens):
            frac = len(tok) / total_chars
            dur = (c_end - c_start) * frac
            en = c_end if idx == len(tr_tokens) - 1 else min(c_end, max(cursor + 0.05, cursor + dur))
            translated_items.append(
                WordItem(
                    id=uuid.uuid4().hex[:8],
                    word=tok,
                    display_word=tok,
                    start=round(cursor, 3),
                    end=round(en, 3),
                )
            )
            cursor = en

    return translated_items or words
