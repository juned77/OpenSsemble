"""Pydantic schemas and JSON persistence for OpenSsemble."""

from __future__ import annotations

import json
import os
import threading
import time
import uuid
from pathlib import Path
from typing import Any, Literal, Optional

from pydantic import BaseModel, Field

BASE_DIR = Path(__file__).resolve().parent.parent
DATA_DIR = BASE_DIR / "data"
UPLOADS_DIR = DATA_DIR / "uploads"
DOWNLOADS_DIR = DATA_DIR / "downloads"
JOBS_DIR = DATA_DIR / "jobs"
ASSETS_DIR = DATA_DIR / "assets"
TOOLS_DIR = DATA_DIR / "tools"
CHANNELS_FILE = DATA_DIR / "channels.json"
SETTINGS_FILE = DATA_DIR / "settings.json"

for d in (DATA_DIR, UPLOADS_DIR, DOWNLOADS_DIR, JOBS_DIR, ASSETS_DIR, TOOLS_DIR):
    d.mkdir(parents=True, exist_ok=True)

VideoMode = Literal["talking", "sports", "game"]
PreferredLength = Literal["short", "medium", "long", "original"]
CaptionTemplate = Literal[
    "hormozi", "mrbeast", "karaoke", "box", "letterbox", "neon", "minimal"
]
AspectRatio = Literal["9:16", "1:1", "16:9"]
CropMode = Literal["auto", "fill", "fit_blur", "game_split", "gameplay_underlay"]
FacecamCorner = Literal["auto", "top_left", "top_right", "bottom_left", "bottom_right"]
CaptionPosition = Literal["bottom", "center", "top"]
ColorFilter = Literal["none", "vibrant", "warm", "contrast", "bw"]
BgMusic = Literal["none", "lofi_pulse", "ambient_focus", "custom"]
UnderlayVideo = Literal["none", "kinetic_grid", "custom"]
SourceType = Literal["url", "upload", "demo"]


class BRollOverlay(BaseModel):
    asset_path: str
    asset_url: str
    start: float = Field(ge=0.0)
    end: float = Field(gt=0.0)
    label: str = ""


class ClipStyleConfig(BaseModel):
    template: CaptionTemplate = "hormozi"
    aspect_ratio: AspectRatio = "9:16"
    crop_mode: CropMode = "auto"
    facecam_corner: FacecamCorner = "auto"
    words_per_line: int = Field(default=3, ge=1, le=6)
    font_scale: float = Field(default=1.0, ge=0.7, le=1.5)
    caption_position: CaptionPosition = "bottom"
    primary_color: str = "#FFFFFF"
    highlight_color: str = "#FFE600"
    ai_emojis: bool = True
    auto_cut: bool = True
    auto_zoom: bool = True
    color_filter: ColorFilter = "none"
    hook_title_overlay: bool = True
    cta_text: str = ""
    end_screen_text: str = ""
    bg_music: BgMusic = "none"
    bg_music_volume: float = Field(default=0.12, ge=0.0, le=0.45)
    custom_music_path: Optional[str] = None
    underlay_video: UnderlayVideo = "none"
    custom_underlay_path: Optional[str] = None
    broll_overlays: list[BRollOverlay] = Field(default_factory=list)


class WordItem(BaseModel):
    id: str = Field(default_factory=lambda: uuid.uuid4().hex[:8])
    word: str
    display_word: str
    start: float
    end: float
    probability: float = 1.0
    deleted: bool = False


class ClipItem(BaseModel):
    clip_id: str
    index: int
    title: str
    hook_text: str
    description: str
    hashtags: list[str] = Field(default_factory=list)
    viral_score: int = Field(ge=0, le=100)
    score_breakdown: dict[str, int] = Field(default_factory=dict)
    start: float
    end: float
    duration: float
    raw_duration: float = 0.0
    words: list[WordItem] = Field(default_factory=list)
    style: ClipStyleConfig = Field(default_factory=ClipStyleConfig)
    video_url: str = ""
    srt_url: str = ""
    vtt_url: str = ""
    thumb_url: str = ""
    updated_at: float = Field(default_factory=time.time)


class JobCreateRequest(BaseModel):
    source_type: SourceType = "demo"
    url: Optional[str] = None
    upload_id: Optional[str] = None
    upload_path: Optional[str] = None
    title: Optional[str] = None
    timeframe_start: Optional[float] = None
    timeframe_end: Optional[float] = None
    audio_language_track: Optional[str] = None
    video_mode: VideoMode = "talking"
    preferred_length: PreferredLength = "medium"
    max_clips: int = Field(default=6, ge=1, le=12)
    whisper_model: Literal["tiny", "base", "small"] = "base"
    spoken_language: str = "auto"
    translate_to: Optional[str] = None
    style: ClipStyleConfig = Field(default_factory=ClipStyleConfig)
    ai_provider: Optional[str] = None
    ai_api_key: Optional[str] = None


class ClipUpdateRequest(BaseModel):
    title: Optional[str] = None
    hook_text: Optional[str] = None
    description: Optional[str] = None
    hashtags: Optional[list[str]] = None
    start: Optional[float] = None
    end: Optional[float] = None
    words: Optional[list[WordItem]] = None
    style: Optional[ClipStyleConfig] = None


class JobRecord(BaseModel):
    job_id: str
    status: Literal["queued", "running", "completed", "failed"] = "queued"
    stage: str = "Queued"
    progress: int = Field(default=0, ge=0, le=100)
    message: str = "Waiting to start..."
    error: Optional[str] = None
    created_at: float = Field(default_factory=time.time)
    updated_at: float = Field(default_factory=time.time)
    source_type: SourceType = "demo"
    source_title: str = "Untitled Video"
    source_url: Optional[str] = None
    source_path: Optional[str] = None
    source_duration: float = 0.0
    source_width: int = 0
    source_height: int = 0
    source_fps: float = 30.0
    detected_language: str = "en"
    translated_to: Optional[str] = None
    video_mode: VideoMode = "talking"
    preferred_length: PreferredLength = "medium"
    max_clips: int = 6
    whisper_model: str = "base"
    default_style: ClipStyleConfig = Field(default_factory=ClipStyleConfig)
    clips: list[ClipItem] = Field(default_factory=list)


class ChannelRecord(BaseModel):
    channel_id: str
    name: str
    url: str
    feed_url: str = ""
    min_viral_score: int = Field(default=75, ge=0, le=100)
    preferred_length: PreferredLength = "medium"
    video_mode: VideoMode = "talking"
    template: CaptionTemplate = "hormozi"
    last_checked: Optional[float] = None
    latest_videos: list[dict[str, Any]] = Field(default_factory=list)
    created_at: float = Field(default_factory=time.time)


class AppSettings(BaseModel):
    ai_provider: Literal["local", "gemini", "openai", "ollama"] = "local"
    gemini_api_key: str = ""
    openai_api_key: str = ""
    ollama_url: str = "http://localhost:11434"
    ollama_model: str = "llama3.2"


_IO_LOCK = threading.RLock()


def job_dir(job_id: str) -> Path:
    d = JOBS_DIR / job_id
    d.mkdir(parents=True, exist_ok=True)
    return d


def save_job(job: JobRecord) -> None:
    job.updated_at = time.time()
    path = job_dir(job.job_id) / "job.json"
    tmp = path.with_suffix(".json.tmp")
    with _IO_LOCK:
        tmp.write_text(job.model_dump_json(indent=2), encoding="utf-8")
        os.replace(tmp, path)


def load_job(job_id: str) -> Optional[JobRecord]:
    path = JOBS_DIR / job_id / "job.json"
    if not path.exists():
        return None
    with _IO_LOCK:
        try:
            return JobRecord.model_validate_json(path.read_text(encoding="utf-8"))
        except Exception:
            return None


def list_jobs() -> list[JobRecord]:
    records: list[JobRecord] = []
    if not JOBS_DIR.exists():
        return records
    for child in JOBS_DIR.iterdir():
        if not child.is_dir():
            continue
        rec = load_job(child.name)
        if rec is not None:
            records.append(rec)
    records.sort(key=lambda r: r.created_at, reverse=True)
    return records


def delete_job_files(job_id: str) -> bool:
    import shutil

    target = JOBS_DIR / job_id
    if target.exists() and target.is_dir():
        shutil.rmtree(target, ignore_errors=True)
        return True
    return False


def load_channels() -> list[ChannelRecord]:
    if not CHANNELS_FILE.exists():
        return []
    with _IO_LOCK:
        try:
            raw = json.loads(CHANNELS_FILE.read_text(encoding="utf-8"))
            return [ChannelRecord.model_validate(item) for item in raw]
        except Exception:
            return []


def save_channels(channels: list[ChannelRecord]) -> None:
    tmp = CHANNELS_FILE.with_suffix(".json.tmp")
    with _IO_LOCK:
        tmp.write_text(
            json.dumps([c.model_dump() for c in channels], indent=2),
            encoding="utf-8",
        )
        os.replace(tmp, CHANNELS_FILE)


def load_settings() -> AppSettings:
    if not SETTINGS_FILE.exists():
        return AppSettings()
    with _IO_LOCK:
        try:
            return AppSettings.model_validate_json(SETTINGS_FILE.read_text(encoding="utf-8"))
        except Exception:
            return AppSettings()


def save_settings(settings: AppSettings) -> None:
    tmp = SETTINGS_FILE.with_suffix(".json.tmp")
    with _IO_LOCK:
        tmp.write_text(settings.model_dump_json(indent=2), encoding="utf-8")
        os.replace(tmp, SETTINGS_FILE)


def aspect_dimensions(aspect_ratio: AspectRatio) -> tuple[int, int]:
    if aspect_ratio == "1:1":
        return 1080, 1080
    if aspect_ratio == "16:9":
        return 1920, 1080
    return 1080, 1920


def resolve_media_url(path: Path) -> str:
    try:
        rel = path.resolve().relative_to(DATA_DIR.resolve())
        return f"/media/{rel.as_posix()}"
    except Exception:
        return ""
