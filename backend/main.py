"""FastAPI server for OpenSsemble — AI Video Clipping, Captioning, Quick Tools, Channel Automation & REST API."""

from __future__ import annotations

import shutil
import subprocess
import threading
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any, Optional

from fastapi import FastAPI, File, Form, HTTPException, UploadFile
from fastapi.middleware.cors import CORSMiddleware
from fastapi.responses import FileResponse
from fastapi.staticfiles import StaticFiles
from pydantic import BaseModel

from backend.automation import add_channel, check_channel, remove_channel
from backend.curator import curate_clips
from backend.ingest import (
    FFMPEG_BIN,
    download_url,
    ensure_builtin_assets,
    generate_demo_video,
    probe_media,
    probe_url,
)
from backend.models import (
    AppSettings,
    BASE_DIR,
    ClipItem,
    ClipStyleConfig,
    ClipUpdateRequest,
    DATA_DIR,
    DOWNLOADS_DIR,
    JobCreateRequest,
    JobRecord,
    TOOLS_DIR,
    UPLOADS_DIR,
    delete_job_files,
    job_dir,
    list_jobs,
    load_channels,
    load_job,
    load_settings,
    resolve_media_url,
    save_job,
    save_settings,
)
from backend.renderer import render_clip
from backend.transcribe import extract_wav_16k, transcribe_media, translate_words

app = FastAPI(
    title="OpenSsemble API",
    version="1.0.0",
    description="Free local AI long-to-short video clipping, animated captioning & repurposing studio.",
)

app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],
    allow_credentials=True,
    allow_methods=["*"],
    allow_headers=["*"],
)

EXECUTOR = ThreadPoolExecutor(max_workers=2)
FRONTEND_DIR = BASE_DIR / "frontend"

# Ensure built-in assets directory exists immediately
app.mount("/media", StaticFiles(directory=str(DATA_DIR)), name="media")
app.mount("/static", StaticFiles(directory=str(FRONTEND_DIR)), name="static")


def _update_job(job: JobRecord, **kwargs: Any) -> None:
    for k, v in kwargs.items():
        setattr(job, k, v)
    save_job(job)


def _run_job_pipeline(job_id: str, req: JobCreateRequest) -> None:
    job = load_job(job_id)
    if job is None:
        return
    jdir = job_dir(job_id)
    try:
        # Step 1: Ingest source media
        _update_job(job, status="running", stage="Ingesting Video", progress=8, message="Preparing source video...")
        if req.source_type == "demo":
            source_path = jdir / "demo_source.mp4"
            _update_job(job, progress=12, message="Generating sample 16:9 spoken creator video...")
            generate_demo_video(source_path)
            source_title = req.title or "Demo: Creator Podcast & Shorts Tips"
        elif req.source_type == "url":
            if not req.url:
                raise ValueError("URL is required when source_type='url'.")
            _update_job(job, progress=14, message="Downloading video via yt-dlp...")
            source_path, dl_title = download_url(
                req.url,
                dest_dir=DOWNLOADS_DIR / job_id,
                start_sec=req.timeframe_start,
                end_sec=req.timeframe_end,
                audio_lang=req.audio_language_track,
            )
            source_title = req.title or dl_title
        else:
            candidate = Path(req.upload_path) if req.upload_path else None
            if (candidate is None or not candidate.exists()) and req.upload_id:
                matches = list(UPLOADS_DIR.glob(f"{req.upload_id}*"))
                candidate = matches[0] if matches else None
            if candidate is None or not candidate.exists():
                raise ValueError("Uploaded source file not found.")
            source_path = candidate
            source_title = req.title or source_path.stem

            # Optional timeframe trim on uploaded file
            if req.timeframe_start is not None and req.timeframe_end is not None and req.timeframe_end > req.timeframe_start:
                trimmed = jdir / "source_trimmed.mp4"
                _update_job(job, progress=16, message="Trimming requested timeframe...")
                subprocess.run(
                    [
                        FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
                        "-ss", f"{req.timeframe_start:.3f}", "-to", f"{req.timeframe_end:.3f}",
                        "-i", str(source_path),
                        "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-c:a", "aac", "-b:a", "192k",
                        str(trimmed),
                    ],
                    check=True,
                )
                source_path = trimmed

        meta = probe_media(source_path)
        if not meta["has_video"] or meta["duration"] <= 0.2:
            raise RuntimeError("Source file does not contain a valid video stream.")

        _update_job(
            job,
            source_title=source_title,
            source_path=str(source_path),
            source_duration=round(meta["duration"], 2),
            source_width=meta["width"],
            source_height=meta["height"],
            source_fps=meta["fps"],
            stage="Transcribing Audio",
            progress=26,
            message=f"Extracting audio & running local Whisper ({req.whisper_model})...",
        )

        # Step 2: Audio extraction + Whisper word-level transcription
        wav_path = jdir / "audio_16k.wav"
        words = []
        detected_lang = req.spoken_language if req.spoken_language != "auto" else "en"
        if meta["has_audio"]:
            extract_wav_16k(source_path, wav_path)
            words, _segments, detected_lang = transcribe_media(
                wav_path,
                model_size=req.whisper_model,
                spoken_language=req.spoken_language,
            )
        else:
            # Silent dummy wave for energy curve
            subprocess.run(
                [
                    FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
                    "-f", "lavfi", "-t", f"{meta['duration']:.2f}", "-i", "anullsrc=r=16000:cl=mono",
                    str(wav_path),
                ],
                check=True,
            )

        # Step 3: Optional caption translation (keeps original audio!)
        translated_to = None
        if req.translate_to and req.translate_to.lower() not in ("", "none", detected_lang.lower()):
            _update_job(
                job,
                stage="Translating Captions",
                progress=46,
                message=f"Translating captions into {req.translate_to.upper()}...",
            )
            words = translate_words(words, target_lang=req.translate_to, source_lang=detected_lang)
            translated_to = req.translate_to

        # Step 4: Multimodal Viral Clip Curation
        _update_job(
            job,
            detected_language=detected_lang,
            translated_to=translated_to,
            stage="Scoring Viral Moments",
            progress=55,
            message="Analyzing hooks, vocal energy & pacing to curate clips...",
        )

        settings = load_settings()
        ai_provider = req.ai_provider or settings.ai_provider
        ai_key = req.ai_api_key or (
            settings.gemini_api_key if ai_provider == "gemini" else settings.openai_api_key
        )

        curated = curate_clips(
            words=words,
            wav_path=wav_path,
            total_duration=meta["duration"],
            preferred_length=req.preferred_length,
            max_clips=req.max_clips,
            ai_provider=ai_provider,
            ai_api_key=ai_key,
            ollama_url=settings.ollama_url,
            ollama_model=settings.ollama_model,
        )

        # Step 5: Smart Tracking & FFmpeg Rendering per clip
        clips_dir = jdir / "clips"
        clips_dir.mkdir(parents=True, exist_ok=True)
        total_clips = max(1, len(curated))
        rendered_clips: list[ClipItem] = []

        for idx, c in enumerate(curated):
            pct = 62 + int(round((idx / total_clips) * 34))
            _update_job(
                job,
                stage="Rendering Clips",
                progress=pct,
                message=f"Tracking & rendering clip {idx + 1} of {total_clips}: {c['title'][:42]}",
            )
            clip_style = req.style.model_copy(deep=True)
            clip_item = ClipItem(
                clip_id=c["clip_id"],
                index=idx,
                title=c["title"],
                hook_text=c["hook_text"],
                description=c["description"],
                hashtags=c["hashtags"],
                viral_score=c["viral_score"],
                score_breakdown=c["score_breakdown"],
                start=c["start"],
                end=c["end"],
                duration=round(c["end"] - c["start"], 2),
                raw_duration=round(c["end"] - c["start"], 2),
                words=c["words"],
                style=clip_style,
            )

            outputs = render_clip(
                source_path=source_path,
                clip=clip_item,
                work_dir=clips_dir,
                video_mode=req.video_mode,
                src_has_audio=bool(meta["has_audio"]),
            )
            clip_item.duration = float(outputs["duration"])
            clip_item.video_url = resolve_media_url(Path(str(outputs["mp4"])))
            clip_item.srt_url = resolve_media_url(Path(str(outputs["srt"])))
            clip_item.vtt_url = resolve_media_url(Path(str(outputs["vtt"])))
            clip_item.thumb_url = resolve_media_url(Path(str(outputs["thumb"])))
            clip_item.updated_at = time.time()
            rendered_clips.append(clip_item)

            _update_job(job, clips=rendered_clips)

        _update_job(
            job,
            status="completed",
            stage="Completed",
            progress=100,
            message=f"Ready! Generated {len(rendered_clips)} viral clip(s).",
            clips=rendered_clips,
        )
    except Exception as exc:
        _update_job(
            job,
            status="failed",
            stage="Failed",
            message=str(exc),
            error=str(exc),
        )


@app.on_event("startup")
def _startup_assets() -> None:
    threading.Thread(target=ensure_builtin_assets, daemon=True).start()


@app.get("/")
def serve_index():
    return FileResponse(str(FRONTEND_DIR / "index.html"))


@app.get("/api/health")
def api_health() -> dict[str, Any]:
    has_vt = False
    try:
        res = subprocess.run([FFMPEG_BIN, "-encoders"], capture_output=True, text=True, timeout=5)
        has_vt = "h264_videotoolbox" in res.stdout
    except Exception:
        pass
    caps = {"ffmpeg": Path(FFMPEG_BIN).exists(), "videotoolbox": has_vt}
    for name, mod in [
        ("whisper", "faster_whisper"),
        ("opencv", "cv2"),
        ("pillow", "PIL"),
        ("yt_dlp", "yt_dlp"),
        ("translator", "deep_translator"),
    ]:
        try:
            __import__(mod)
            caps[name] = True
        except Exception:
            caps[name] = False
    return {"status": "ok", "version": "1.0.0", "capabilities": caps}


class ProbeUrlRequest(BaseModel):
    url: str


@app.post("/api/probe-url")
def api_probe_url(payload: ProbeUrlRequest) -> dict[str, Any]:
    try:
        return probe_url(payload.url.strip())
    except Exception as exc:
        raise HTTPException(status_code=400, detail=f"Could not inspect URL: {exc}")


@app.post("/api/upload")
async def api_upload_source(file: UploadFile = File(...)) -> dict[str, Any]:
    ext = Path(file.filename or "video.mp4").suffix.lower() or ".mp4"
    upload_id = uuid.uuid4().hex[:10]
    dest = UPLOADS_DIR / f"{upload_id}{ext}"
    with dest.open("wb") as f:
        while True:
            chunk = await file.read(1024 * 1024)
            if not chunk:
                break
            f.write(chunk)
    meta = probe_media(dest)
    return {
        "upload_id": upload_id,
        "filename": file.filename or dest.name,
        "path": str(dest),
        "url": resolve_media_url(dest),
        **meta,
    }


@app.post("/api/assets/upload")
async def api_upload_asset(file: UploadFile = File(...), kind: str = Form("broll")) -> dict[str, Any]:
    ext = Path(file.filename or "asset.bin").suffix.lower()
    asset_id = uuid.uuid4().hex[:10]
    dest = UPLOADS_DIR / f"asset_{kind}_{asset_id}{ext}"
    with dest.open("wb") as f:
        while True:
            chunk = await file.read(1024 * 1024)
            if not chunk:
                break
            f.write(chunk)
    return {
        "asset_id": asset_id,
        "kind": kind,
        "filename": file.filename or dest.name,
        "path": str(dest),
        "url": resolve_media_url(dest),
    }


@app.post("/api/jobs/create")
def api_create_job(req: JobCreateRequest) -> dict[str, Any]:
    job_id = uuid.uuid4().hex[:10]
    job = JobRecord(
        job_id=job_id,
        status="queued",
        stage="Queued",
        progress=2,
        message="Job queued...",
        source_type=req.source_type,
        source_title=req.title or ("Demo: Creator Podcast" if req.source_type == "demo" else "Processing Video..."),
        source_url=req.url,
        video_mode=req.video_mode,
        preferred_length=req.preferred_length,
        max_clips=req.max_clips,
        whisper_model=req.whisper_model,
        default_style=req.style,
    )
    save_job(job)
    EXECUTOR.submit(_run_job_pipeline, job_id, req)
    return job.model_dump()


@app.get("/api/jobs")
def api_list_jobs() -> list[dict[str, Any]]:
    return [j.model_dump() for j in list_jobs()]


@app.get("/api/jobs/{job_id}")
def api_get_job(job_id: str) -> dict[str, Any]:
    job = load_job(job_id)
    if job is None:
        raise HTTPException(status_code=404, detail="Job not found")
    return job.model_dump()


@app.delete("/api/jobs/{job_id}")
def api_delete_job(job_id: str) -> dict[str, Any]:
    ok = delete_job_files(job_id)
    if not ok:
        raise HTTPException(status_code=404, detail="Job not found")
    return {"deleted": True, "job_id": job_id}


@app.put("/api/jobs/{job_id}/clips/{clip_id}")
def api_update_clip(job_id: str, clip_id: str, payload: ClipUpdateRequest) -> dict[str, Any]:
    """No-Timeline Clip Editor: update trim, words, hook, style & immediately re-render clip."""
    job = load_job(job_id)
    if job is None:
        raise HTTPException(status_code=404, detail="Job not found")
    if not job.source_path or not Path(job.source_path).exists():
        raise HTTPException(status_code=400, detail="Source video missing for re-render.")

    target: Optional[ClipItem] = next((c for c in job.clips if c.clip_id == clip_id), None)
    if target is None:
        raise HTTPException(status_code=404, detail="Clip not found")

    if payload.title is not None:
        target.title = payload.title.strip()[:100] or target.title
    if payload.hook_text is not None:
        target.hook_text = payload.hook_text.strip()[:90]
    if payload.description is not None:
        target.description = payload.description.strip()[:260]
    if payload.hashtags is not None:
        target.hashtags = payload.hashtags[:8]
    if payload.start is not None:
        target.start = max(0.0, float(payload.start))
    if payload.end is not None:
        target.end = max(target.start + 1.0, min(job.source_duration or 99999.0, float(payload.end)))
    if payload.words is not None:
        target.words = payload.words
    if payload.style is not None:
        target.style = payload.style

    meta = probe_media(job.source_path)
    clips_dir = job_dir(job_id) / "clips"
    outputs = render_clip(
        source_path=Path(job.source_path),
        clip=target,
        work_dir=clips_dir,
        video_mode=job.video_mode,
        src_has_audio=bool(meta["has_audio"]),
    )
    ts_bust = int(time.time())
    target.duration = float(outputs["duration"])
    target.video_url = f"{resolve_media_url(Path(str(outputs['mp4'])))}?v={ts_bust}"
    target.srt_url = f"{resolve_media_url(Path(str(outputs['srt'])))}?v={ts_bust}"
    target.vtt_url = f"{resolve_media_url(Path(str(outputs['vtt'])))}?v={ts_bust}"
    target.thumb_url = f"{resolve_media_url(Path(str(outputs['thumb'])))}?v={ts_bust}"
    target.updated_at = time.time()
    save_job(job)
    return target.model_dump()


# ── Standalone Quick Tools ──────────────────────────────────────────────────

@app.post("/api/tools/trim")
async def api_tool_trim(
    file: UploadFile = File(...),
    start: float = Form(0.0),
    end: float = Form(10.0),
) -> dict[str, Any]:
    tid = uuid.uuid4().hex[:10]
    ext = Path(file.filename or "in.mp4").suffix.lower() or ".mp4"
    src = TOOLS_DIR / f"trim_in_{tid}{ext}"
    out = TOOLS_DIR / f"trimmed_{tid}.mp4"
    with src.open("wb") as f:
        shutil.copyfileobj(file.file, f)
    try:
        meta = probe_media(src)
        s = max(0.0, float(start))
        e = min(meta["duration"], max(s + 0.5, float(end)))
        subprocess.run(
            [
                FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
                "-ss", f"{s:.3f}", "-to", f"{e:.3f}",
                "-i", str(src),
                "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p",
                "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart",
                str(out),
            ],
            check=True,
        )
        out_meta = probe_media(out)
        return {"url": resolve_media_url(out), "duration": round(out_meta["duration"], 2), "filename": out.name}
    finally:
        src.unlink(missing_ok=True)


@app.post("/api/tools/crop")
async def api_tool_crop(
    file: UploadFile = File(...),
    aspect_ratio: str = Form("9:16"),
    crop_mode: str = Form("auto"),
) -> dict[str, Any]:
    tid = uuid.uuid4().hex[:10]
    ext = Path(file.filename or "in.mp4").suffix.lower() or ".mp4"
    src = TOOLS_DIR / f"crop_in_{tid}{ext}"
    with src.open("wb") as f:
        shutil.copyfileobj(file.file, f)
    try:
        meta = probe_media(src)
        style = ClipStyleConfig(
            aspect_ratio=aspect_ratio if aspect_ratio in ("9:16", "1:1", "16:9") else "9:16",  # type: ignore[arg-type]
            crop_mode=crop_mode if crop_mode in ("auto", "fill", "fit_blur") else "auto",  # type: ignore[arg-type]
            auto_cut=False,
            auto_zoom=False,
            hook_title_overlay=False,
            ai_emojis=False,
        )
        clip = ClipItem(
            clip_id=f"crop_{tid}",
            index=0,
            title="Cropped Video",
            hook_text="",
            description="",
            viral_score=0,
            start=0.0,
            end=max(0.5, meta["duration"]),
            duration=meta["duration"],
            words=[],
            style=style,
        )
        outputs = render_clip(src, clip, TOOLS_DIR, video_mode="talking", src_has_audio=bool(meta["has_audio"]))
        return {
            "url": resolve_media_url(Path(str(outputs["mp4"]))),
            "thumb_url": resolve_media_url(Path(str(outputs["thumb"]))),
            "duration": outputs["duration"],
            "filename": Path(str(outputs["mp4"])).name,
        }
    finally:
        src.unlink(missing_ok=True)


@app.post("/api/tools/caption")
async def api_tool_caption(
    file: UploadFile = File(...),
    template: str = Form("hormozi"),
    spoken_language: str = Form("auto"),
    translate_to: str = Form(""),
    aspect_ratio: str = Form("9:16"),
    highlight_color: str = Form("#FFE600"),
) -> dict[str, Any]:
    tid = uuid.uuid4().hex[:10]
    ext = Path(file.filename or "in.mp4").suffix.lower() or ".mp4"
    src = TOOLS_DIR / f"cap_in_{tid}{ext}"
    wav = TOOLS_DIR / f"cap_{tid}.wav"
    with src.open("wb") as f:
        shutil.copyfileobj(file.file, f)
    try:
        meta = probe_media(src)
        extract_wav_16k(src, wav)
        words, _segs, det_lang = transcribe_media(wav, model_size="base", spoken_language=spoken_language)
        if translate_to and translate_to not in ("none", "", det_lang):
            words = translate_words(words, target_lang=translate_to, source_lang=det_lang)
        style = ClipStyleConfig(
            template=template if template in ("hormozi", "mrbeast", "karaoke", "box", "letterbox", "neon", "minimal") else "hormozi",  # type: ignore[arg-type]
            aspect_ratio=aspect_ratio if aspect_ratio in ("9:16", "1:1", "16:9") else "9:16",  # type: ignore[arg-type]
            crop_mode="fit_blur" if aspect_ratio != "16:9" else "fill",
            highlight_color=highlight_color,
            auto_cut=False,
            auto_zoom=False,
            hook_title_overlay=False,
        )
        clip = ClipItem(
            clip_id=f"cap_{tid}",
            index=0,
            title="Captioned Video",
            hook_text="",
            description="",
            viral_score=0,
            start=0.0,
            end=max(0.5, meta["duration"]),
            duration=meta["duration"],
            words=words,
            style=style,
        )
        outputs = render_clip(src, clip, TOOLS_DIR, video_mode="talking", src_has_audio=bool(meta["has_audio"]))
        return {
            "url": resolve_media_url(Path(str(outputs["mp4"]))),
            "srt_url": resolve_media_url(Path(str(outputs["srt"]))),
            "vtt_url": resolve_media_url(Path(str(outputs["vtt"]))),
            "detected_language": det_lang,
            "word_count": len(words),
            "duration": outputs["duration"],
        }
    finally:
        src.unlink(missing_ok=True)
        wav.unlink(missing_ok=True)


# ── Channel Automation ──────────────────────────────────────────────────────

class AddChannelRequest(BaseModel):
    url: str
    min_viral_score: int = 75
    preferred_length: str = "medium"
    video_mode: str = "talking"
    template: str = "hormozi"


@app.get("/api/channels")
def api_list_channels() -> list[dict[str, Any]]:
    return [c.model_dump() for c in load_channels()]


@app.post("/api/channels")
def api_add_channel(payload: AddChannelRequest) -> dict[str, Any]:
    rec = add_channel(
        url=payload.url.strip(),
        min_viral_score=payload.min_viral_score,
        preferred_length=payload.preferred_length,
        video_mode=payload.video_mode,
        template=payload.template,
    )
    return rec.model_dump()


@app.post("/api/channels/{channel_id}/check")
def api_check_channel(channel_id: str) -> dict[str, Any]:
    rec = check_channel(channel_id)
    if rec is None:
        raise HTTPException(status_code=404, detail="Channel not found")
    return rec.model_dump()


@app.delete("/api/channels/{channel_id}")
def api_delete_channel(channel_id: str) -> dict[str, Any]:
    if not remove_channel(channel_id):
        raise HTTPException(status_code=404, detail="Channel not found")
    return {"deleted": True}


# ── Optional BYO AI Settings ────────────────────────────────────────────────

@app.get("/api/settings")
def api_get_settings() -> dict[str, Any]:
    s = load_settings()
    return {
        "ai_provider": s.ai_provider,
        "has_gemini_key": bool(s.gemini_api_key),
        "has_openai_key": bool(s.openai_api_key),
        "ollama_url": s.ollama_url,
        "ollama_model": s.ollama_model,
    }


@app.put("/api/settings")
def api_save_settings(payload: AppSettings) -> dict[str, Any]:
    existing = load_settings()
    merged = AppSettings(
        ai_provider=payload.ai_provider,
        gemini_api_key=payload.gemini_api_key if payload.gemini_api_key else existing.gemini_api_key,
        openai_api_key=payload.openai_api_key if payload.openai_api_key else existing.openai_api_key,
        ollama_url=payload.ollama_url or existing.ollama_url,
        ollama_model=payload.ollama_model or existing.ollama_model,
    )
    save_settings(merged)
    return api_get_settings()


# ── Ssemble-Compatible Developer REST API v1 ────────────────────────────────

@app.post("/api/v1/shorts/create")
def api_v1_create_shorts(req: JobCreateRequest) -> dict[str, Any]:
    created = api_create_job(req)
    return {
        "requestId": created["job_id"],
        "status": created["status"],
        "statusUrl": f"/api/v1/shorts/{created['job_id']}",
    }


@app.get("/api/v1/shorts/{job_id}")
def api_v1_get_shorts(job_id: str) -> dict[str, Any]:
    job = load_job(job_id)
    if job is None:
        raise HTTPException(status_code=404, detail="Request not found")
    return {
        "requestId": job.job_id,
        "status": job.status,
        "stage": job.stage,
        "progress": job.progress,
        "title": job.source_title,
        "clips": [
            {
                "id": c.clip_id,
                "title": c.title,
                "viralScore": c.viral_score,
                "duration": c.duration,
                "videoUrl": c.video_url,
                "srtUrl": c.srt_url,
                "vttUrl": c.vtt_url,
                "hashtags": c.hashtags,
            }
            for c in job.clips
        ],
        "error": job.error,
    }
