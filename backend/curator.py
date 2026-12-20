"""Multimodal local AI Viral Clip Curator + optional BYO Gemini/OpenAI/Ollama refinement."""

from __future__ import annotations

import json
import re
import uuid
import wave
from collections import Counter
from pathlib import Path
from typing import Optional

import httpx
import numpy as np

from backend.models import ClipStyleConfig, PreferredLength, WordItem

HOOK_TRIGGERS = {
    "stop", "secret", "mistake", "mistakes", "truth", "never", "nobody", "crazy",
    "biggest", "shocking", "why", "how", "what", "wait", "actually", "literally",
    "here", "heres", "warning", "wrong", "million", "percent", "money", "free",
    "hack", "formula", "rule", "rules", "killer", "viral", "retention", "scroll",
    "scrolling", "first", "seconds", "problem", "solution", "reason", "best", "worst",
}

STOPWORDS = {
    "the", "and", "that", "this", "with", "from", "have", "your", "about", "what",
    "when", "where", "which", "would", "could", "should", "there", "their", "they",
    "them", "into", "just", "like", "been", "more", "some", "very", "than", "then",
    "only", "also", "because", "while", "will", "were", "here", "make", "made",
    "even", "much", "such", "most", "over", "after", "before", "every", "still",
    "take", "want", "need", "know", "really", "going", "actually", "those", "these",
    "does", "doing", "done", "each", "time", "people", "something", "anything",
}


def compute_rms_curve(wav_path: Path, bin_sec: float = 0.25) -> np.ndarray:
    try:
        with wave.open(str(wav_path), "rb") as wf:
            sr = wf.getframerate()
            raw = wf.readframes(wf.getnframes())
            samples = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0
    except Exception:
        return np.ones(10, dtype=np.float32) * 0.5

    bin_size = max(1, int(sr * bin_sec))
    count = max(1, len(samples) // bin_size)
    trimmed = samples[: count * bin_size].reshape(count, bin_size)
    rms = np.sqrt(np.mean(trimmed ** 2, axis=1))
    max_val = max(float(np.percentile(rms, 98)), 1e-4)
    return np.clip(rms / max_val, 0.0, 1.0)


def _group_sentences(words: list[WordItem]) -> list[dict]:
    """Split words into sentence-like boundaries using punctuation and speech pauses."""
    if not words:
        return []
    sentences: list[dict] = []
    cur: list[WordItem] = []
    for i, w in enumerate(words):
        cur.append(w)
        next_gap = (words[i + 1].start - w.end) if i + 1 < len(words) else 9.9
        is_end_punct = w.word.rstrip('"\')').endswith((".", "!", "?"))
        if is_end_punct or next_gap >= 0.72 or len(cur) >= 34:
            sentences.append(
                {
                    "start": cur[0].start,
                    "end": cur[-1].end,
                    "words": cur,
                    "text": " ".join(x.display_word for x in cur).strip(),
                }
            )
            cur = []
    if cur:
        sentences.append(
            {
                "start": cur[0].start,
                "end": cur[-1].end,
                "words": cur,
                "text": " ".join(x.display_word for x in cur).strip(),
            }
        )
    return sentences


def _score_window(
    text: str,
    win_words: list[WordItem],
    start: float,
    end: float,
    rms_curve: np.ndarray,
    bin_sec: float = 0.25,
) -> tuple[int, dict[str, int]]:
    dur = max(1.0, end - start)
    tokens = re.findall(r"[a-zA-Z0-9']+", text.lower())
    opener = " ".join(text.split()[:16]).lower()
    opener_tokens = set(re.findall(r"[a-zA-Z0-9']+", opener))

    # 1. Hook Opener (0 - 35)
    hook = 12
    if "?" in opener:
        hook += 9
    if re.search(r"\b(\d+|percent|million|billion|three|two|ten|ninety|hundred)\b", opener):
        hook += 7
    trigger_hits = len(opener_tokens.intersection(HOOK_TRIGGERS))
    hook += min(10, trigger_hits * 3)
    if "you" in opener_tokens or "your" in opener_tokens:
        hook += 4
    hook = min(35, hook)

    # 2. Audio RMS Energy & Dynamics (0 - 25)
    b0 = max(0, min(len(rms_curve) - 1, int(start / bin_sec)))
    b1 = max(b0 + 1, min(len(rms_curve), int(end / bin_sec)))
    seg_rms = rms_curve[b0:b1]
    mean_e = float(np.mean(seg_rms)) if len(seg_rms) else 0.5
    std_e = float(np.std(seg_rms)) if len(seg_rms) else 0.15
    energy = int(min(25, round(10 + 10 * mean_e + 18 * std_e)))

    # 3. Pacing & Flow (0 - 25)
    wps = len(win_words) / dur
    pace = 14
    if 2.1 <= wps <= 3.9:
        pace += 7
    elif 1.6 <= wps < 2.1 or 3.9 < wps <= 4.4:
        pace += 4
    if text.rstrip('"\')').endswith((".", "!", "?")):
        pace += 4
    pace = min(25, pace)

    # 4. Payoff / Vocabulary Richness (0 - 15)
    content_tokens = [t for t in tokens if len(t) > 3 and t not in STOPWORDS]
    richness = len(set(content_tokens)) / max(1, len(content_tokens))
    payoff = int(min(15, round(7 + 8 * richness)))

    raw_total = hook + energy + pace + payoff
    # Calibrate onto an intuitive 64..98 viral score scale
    viral_score = int(max(64, min(98, round(58 + raw_total * 0.41))))
    return viral_score, {
        "hook": hook,
        "energy": energy,
        "pace": pace,
        "payoff": payoff,
    }


def _build_hook_title(text: str, index: int) -> str:
    # Take strongest opening sentence / clause cleanly trimmed to <= 9 words
    first_sent = re.split(r"(?<=[.!?])\s+", text.strip())[0]
    cleaned = re.sub(r"\s+", " ", first_sent).strip(" ,;:")
    words = cleaned.split()
    if len(words) > 9:
        title = " ".join(words[:9]).rstrip(",;:") + "..."
    else:
        title = " ".join(words)
    if not title:
        return f"Highlight Clip #{index + 1}"
    return title[0].upper() + title[1:]


def _build_hashtags(text: str) -> list[str]:
    tokens = [
        t for t in re.findall(r"[a-zA-Z]{4,}", text.lower())
        if t not in STOPWORDS and t not in {"clip", "clips", "video", "videos"}
    ]
    top = [word for word, _ in Counter(tokens).most_common(3)]
    tags = ["#shorts", "#viral"] + [f"#{w}" for w in top]
    return tags[:5]


def _target_window_bounds(duration: float, preferred_length: PreferredLength) -> tuple[float, float, float]:
    if preferred_length == "short":
        min_d, ideal_d, max_d = 12.0, 22.0, 30.0
    elif preferred_length == "long":
        min_d, ideal_d, max_d = 50.0, 70.0, 90.0
    else:
        min_d, ideal_d, max_d = 26.0, 44.0, 60.0

    # Adapt gracefully for shorter source videos (e.g., 60-90s demo video produces 2-3 clips!)
    if duration < max_d * 1.45 and preferred_length != "short":
        if duration >= 36.0:
            min_d = min(min_d, max(12.0, duration * 0.24))
            ideal_d = min(ideal_d, max(16.0, duration * 0.34))
            max_d = min(max_d, max(22.0, duration * 0.45))
        else:
            min_d, ideal_d, max_d = 8.0, max(10.0, duration * 0.6), duration
    elif duration < 45.0:
        min_d = min(min_d, max(8.0, duration * 0.4))
        ideal_d = min(ideal_d, max(12.0, duration * 0.6))
        max_d = duration
    return min_d, ideal_d, max_d


def _try_llm_refine(
    transcript_summary: str,
    clips: list[dict],
    provider: str,
    api_key: str,
    ollama_url: str = "http://localhost:11434",
    ollama_model: str = "llama3.2",
) -> list[dict]:
    """Optional BYO LLM refinement for punchy titles, descriptions, and hashtags."""
    if provider == "local" or not clips:
        return clips

    prompt = (
        "You are an expert short-form video producer. For each clip below, return a JSON array of objects "
        'with exact keys: "index" (int), "title" (<=8 words punchy viral hook), "hook_text" (<=7 words uppercase banner), '
        '"description" (1 concise sentence), "hashtags" (list of 5 hashtags starting with #). '
        f"Context:\n{transcript_summary[:2000]}\n\nClips:\n"
        + json.dumps([{"index": c["index"], "text": c["text"][:450]} for c in clips])
    )

    raw_text = ""
    try:
        if provider == "gemini" and api_key:
            url = f"https://generativelanguage.googleapis.com/v1beta/models/gemini-2.0-flash:generateContent?key={api_key}"
            resp = httpx.post(
                url,
                json={
                    "contents": [{"parts": [{"text": prompt}]}],
                    "generationConfig": {"responseMimeType": "application/json"},
                },
                timeout=20.0,
            )
            resp.raise_for_status()
            data = resp.json()
            raw_text = data["candidates"][0]["content"]["parts"][0]["text"]
        elif provider == "openai" and api_key:
            resp = httpx.post(
                "https://api.openai.com/v1/chat/completions",
                headers={"Authorization": f"Bearer {api_key}"},
                json={
                    "model": "gpt-4o-mini",
                    "messages": [{"role": "user", "content": prompt}],
                    "response_format": {"type": "json_object"},
                },
                timeout=20.0,
            )
            resp.raise_for_status()
            raw_text = resp.json()["choices"][0]["message"]["content"]
        elif provider == "ollama":
            resp = httpx.post(
                f"{ollama_url.rstrip('/')}/api/generate",
                json={"model": ollama_model, "prompt": prompt, "stream": False, "format": "json"},
                timeout=25.0,
            )
            resp.raise_for_status()
            raw_text = resp.json().get("response", "")
        else:
            return clips

        parsed = json.loads(raw_text)
        items = parsed if isinstance(parsed, list) else parsed.get("clips", parsed.get("results", []))
        if not isinstance(items, list):
            return clips
        by_idx = {int(it["index"]): it for it in items if isinstance(it, dict) and "index" in it}
        for c in clips:
            up = by_idx.get(c["index"])
            if up:
                if up.get("title"):
                    c["title"] = str(up["title"])[:80]
                if up.get("hook_text"):
                    c["hook_text"] = str(up["hook_text"])[:70]
                if up.get("description"):
                    c["description"] = str(up["description"])[:220]
                if isinstance(up.get("hashtags"), list) and up["hashtags"]:
                    c["hashtags"] = [str(h) if str(h).startswith("#") else f"#{h}" for h in up["hashtags"][:5]]
    except Exception:
        # Always gracefully fall back to local multimodal metadata
        return clips
    return clips


def curate_clips(
    words: list[WordItem],
    wav_path: Path,
    total_duration: float,
    preferred_length: PreferredLength = "medium",
    max_clips: int = 6,
    ai_provider: str = "local",
    ai_api_key: str = "",
    ollama_url: str = "http://localhost:11434",
    ollama_model: str = "llama3.2",
) -> list[dict]:
    """Select and score top non-overlapping viral clips from transcript + audio energy."""
    rms_curve = compute_rms_curve(wav_path, bin_sec=0.25)

    # Full original mode (no clipping) or very short source
    if preferred_length == "original" or total_duration <= 24.0:
        clip_words = [w.model_copy() for w in words]
        text = " ".join(w.display_word for w in clip_words).strip() or "Full Video Highlight"
        score, breakdown = _score_window(text, clip_words, 0.0, max(1.0, total_duration), rms_curve)
        return [
            {
                "clip_id": uuid.uuid4().hex[:10],
                "index": 0,
                "title": _build_hook_title(text, 0),
                "hook_text": _build_hook_title(text, 0),
                "description": text[:180] + ("..." if len(text) > 180 else ""),
                "hashtags": _build_hashtags(text),
                "viral_score": score,
                "score_breakdown": breakdown,
                "start": 0.0,
                "end": round(max(1.0, total_duration), 3),
                "words": clip_words,
                "text": text,
            }
        ]

    sentences = _group_sentences(words)
    if not sentences:
        # No speech detected: split evenly into highlight chunks
        chunk_dur = min(30.0, max(12.0, total_duration / max(1, min(max_clips, 3))))
        results = []
        t = 0.0
        idx = 0
        while t < total_duration - 4.0 and idx < max_clips:
            en = min(total_duration, t + chunk_dur)
            results.append(
                {
                    "clip_id": uuid.uuid4().hex[:10],
                    "index": idx,
                    "title": f"Highlight Moment #{idx + 1}",
                    "hook_text": f"WATCH THIS MOMENT #{idx + 1}",
                    "description": "Auto-selected visual highlight segment.",
                    "hashtags": ["#shorts", "#viral", "#highlights", "#clips", "#reels"],
                    "viral_score": max(68, 86 - idx * 4),
                    "score_breakdown": {"hook": 20, "energy": 18, "pace": 17, "payoff": 10},
                    "start": round(t, 3),
                    "end": round(en, 3),
                    "words": [],
                    "text": "",
                }
            )
            t = en
            idx += 1
        return results

    min_d, ideal_d, max_d = _target_window_bounds(total_duration, preferred_length)
    candidates: list[dict] = []

    for i in range(len(sentences)):
        s_start = sentences[i]["start"]
        win_words: list[WordItem] = []
        win_texts: list[str] = []
        for j in range(i, len(sentences)):
            win_words.extend(sentences[j]["words"])
            win_texts.append(sentences[j]["text"])
            s_end = sentences[j]["end"]
            dur = s_end - s_start
            if dur < min_d:
                continue
            if dur > max_d and j > i:
                break
            text = " ".join(win_texts).strip()
            score, breakdown = _score_window(text, win_words, s_start, s_end, rms_curve)
            # Mild preference for durations close to ideal_d
            dur_bonus = 3.0 - min(3.0, abs(dur - ideal_d) / max(6.0, ideal_d * 0.45) * 3.0)
            adj_score = score + dur_bonus
            # Favor windows starting right after a natural pause (>0.8s)
            if i > 0 and (sentences[i]["start"] - sentences[i - 1]["end"]) >= 0.8:
                adj_score += 2.5

            candidates.append(
                {
                    "start": max(0.0, s_start - 0.15),
                    "end": min(total_duration, s_end + 0.25),
                    "score": score,
                    "adj_score": adj_score,
                    "breakdown": breakdown,
                    "words": [w.model_copy() for w in win_words],
                    "text": text,
                }
            )
            if dur >= max_d:
                break

    if not candidates:
        all_words = [w.model_copy() for w in words]
        text = " ".join(w.display_word for w in all_words).strip()
        score, breakdown = _score_window(text, all_words, 0.0, total_duration, rms_curve)
        candidates.append(
            {
                "start": max(0.0, all_words[0].start - 0.15),
                "end": min(total_duration, all_words[-1].end + 0.25),
                "score": score,
                "adj_score": float(score),
                "breakdown": breakdown,
                "words": all_words,
                "text": text,
            }
        )

    candidates.sort(key=lambda c: c["adj_score"], reverse=True)

    # Greedy NMS for non-overlapping clips (min 1.0s gap or < 15% overlap)
    selected: list[dict] = []
    for cand in candidates:
        if len(selected) >= max_clips:
            break
        overlaps = False
        for s in selected:
            inter = max(0.0, min(cand["end"], s["end"]) - max(cand["start"], s["start"]))
            min_len = max(1.0, min(cand["end"] - cand["start"], s["end"] - s["start"]))
            if inter > 0.15 * min_len:
                overlaps = True
                break
        if not overlaps:
            selected.append(cand)

    selected.sort(key=lambda c: c["score"], reverse=True)
    clips: list[dict] = []
    for idx, c in enumerate(selected):
        title = _build_hook_title(c["text"], idx)
        clips.append(
            {
                "clip_id": uuid.uuid4().hex[:10],
                "index": idx,
                "title": title,
                "hook_text": title,
                "description": c["text"][:190] + ("..." if len(c["text"]) > 190 else ""),
                "hashtags": _build_hashtags(c["text"]),
                "viral_score": int(c["score"]),
                "score_breakdown": c["breakdown"],
                "start": round(float(c["start"]), 3),
                "end": round(float(c["end"]), 3),
                "words": c["words"],
                "text": c["text"],
            }
        )

    # Optional BYO LLM title/description refinement
    if ai_provider and ai_provider != "local":
        full_summary = " ".join(w.display_word for w in words[:250])
        clips = _try_llm_refine(
            full_summary, clips, ai_provider, ai_api_key, ollama_url, ollama_model
        )

    return clips
