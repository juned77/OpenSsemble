"""Media probing, yt-dlp multi-track URL ingestion, built-in assets & demo video generator."""

from __future__ import annotations

import json
import math
import shutil
import subprocess
import wave
from pathlib import Path
from typing import Any, Optional

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from backend.models import ASSETS_DIR, DOWNLOADS_DIR

def _discover_binary(name: str, extra_paths: tuple[str, ...] = ()) -> str:
    found = shutil.which(name)
    if found:
        return found
    for candidate in extra_paths:
        if Path(candidate).exists():
            return candidate
    return name


FFMPEG_BIN = _discover_binary(
    "ffmpeg",
    ("/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg", "/usr/bin/ffmpeg"),
)
FFPROBE_BIN = _discover_binary(
    "ffprobe",
    ("/opt/homebrew/bin/ffprobe", "/usr/local/bin/ffprobe", "/usr/bin/ffprobe"),
)
SAY_BIN = shutil.which("say") or "/usr/bin/say"

FONT_CANDIDATES_BOLD = [
    # macOS
    "/System/Library/Fonts/Supplemental/Arial Black.ttf",
    "/System/Library/Fonts/Supplemental/DIN Condensed Bold.ttf",
    "/System/Library/Fonts/Supplemental/Arial Rounded Bold.ttf",
    "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    "/System/Library/Fonts/Helvetica.ttc",
    # Linux
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/truetype/freefont/FreeSansBold.ttf",
    # Windows
    "C:/Windows/Fonts/ariblk.ttf",
    "C:/Windows/Fonts/arialbd.ttf",
    "C:/Windows/Fonts/impact.ttf",
]


def load_font(size: int, candidates: Optional[list[str]] = None) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    for path in (candidates or FONT_CANDIDATES_BOLD):
        if Path(path).exists():
            try:
                return ImageFont.truetype(path, size=size)
            except Exception:
                continue
    return ImageFont.load_default(size=size)


def probe_media(path: str | Path) -> dict[str, Any]:
    cmd = [
        FFPROBE_BIN,
        "-v",
        "quiet",
        "-print_format",
        "json",
        "-show_format",
        "-show_streams",
        str(path),
    ]
    res = subprocess.run(cmd, capture_output=True, text=True, check=True)
    data = json.loads(res.stdout or "{}")
    streams = data.get("streams", [])
    fmt = data.get("format", {})

    video_stream = next((s for s in streams if s.get("codec_type") == "video"), None)
    audio_stream = next((s for s in streams if s.get("codec_type") == "audio"), None)

    width = int(video_stream.get("width", 0)) if video_stream else 0
    height = int(video_stream.get("height", 0)) if video_stream else 0
    fps = 30.0
    if video_stream:
        r_rate = video_stream.get("avg_frame_rate") or video_stream.get("r_frame_rate") or "30/1"
        try:
            num, den = r_rate.split("/")
            fps_val = float(num) / float(den) if float(den) > 0 else 30.0
            if 5.0 <= fps_val <= 120.0:
                fps = round(fps_val, 3)
        except Exception:
            fps = 30.0

    duration = float(fmt.get("duration") or (video_stream or {}).get("duration") or 0.0)
    if duration <= 0 and audio_stream:
        duration = float(audio_stream.get("duration") or 0.0)

    return {
        "width": width,
        "height": height,
        "fps": fps,
        "duration": duration,
        "has_video": video_stream is not None,
        "has_audio": audio_stream is not None,
        "size_bytes": int(fmt.get("size") or 0),
        "codec_video": video_stream.get("codec_name") if video_stream else None,
        "codec_audio": audio_stream.get("codec_name") if audio_stream else None,
    }


def _discover_node_bin() -> Optional[str]:
    found = shutil.which("node")
    if found:
        return found
    nvm_matches = sorted(Path.home().glob(".nvm/versions/node/*/bin/node"))
    if nvm_matches:
        return str(nvm_matches[-1])
    for candidate in ("/opt/homebrew/bin/node", "/usr/local/bin/node"):
        if Path(candidate).exists():
            return candidate
    return None


def _base_ydl_opts() -> dict[str, Any]:
    js_runtimes: dict[str, dict[str, Optional[str]]] = {
        "deno": {"path": shutil.which("deno")},
    }
    node_bin = _discover_node_bin()
    if node_bin:
        js_runtimes["node"] = {"path": node_bin}

    return {
        "js_runtimes": js_runtimes,
        "remote_components": ["ejs:github"],
        "ffmpeg_location": FFMPEG_BIN,
        "retries": 5,
        "fragment_retries": 5,
        "file_access_retries": 3,
        "extractor_retries": 3,
        "concurrent_fragment_downloads": 4,
    }


def _cleanup_partial_downloads(out_dir: Path) -> None:
    for pattern in ("*.part", "*.ytdl", "*.temp"):
        for f in out_dir.glob(pattern):
            try:
                f.unlink(missing_ok=True)
            except Exception:
                pass


def probe_url(url: str) -> dict[str, Any]:
    import yt_dlp

    opts = {
        **_base_ydl_opts(),
        "quiet": True,
        "no_warnings": True,
        "skip_download": True,
        "noplaylist": True,
    }
    with yt_dlp.YoutubeDL(opts) as ydl:
        info = ydl.extract_info(url, download=False)

    audio_tracks: list[dict[str, str]] = []
    seen_langs: set[str] = set()
    for fmt in info.get("formats", []) or []:
        if fmt.get("acodec") in (None, "none"):
            continue
        lang = fmt.get("language") or ""
        if lang and lang not in seen_langs:
            seen_langs.add(lang)
            note = fmt.get("format_note") or lang
            audio_tracks.append({"code": lang, "label": f"{lang.upper()} ({note})"})

    return {
        "title": info.get("title") or "Untitled Video",
        "duration": float(info.get("duration") or 0.0),
        "thumbnail": info.get("thumbnail") or "",
        "uploader": info.get("uploader") or info.get("channel") or "",
        "extractor": info.get("extractor_key") or "",
        "webpage_url": info.get("webpage_url") or url,
        "audio_tracks": audio_tracks,
    }


def download_url(
    url: str,
    dest_dir: Optional[Path] = None,
    start_sec: Optional[float] = None,
    end_sec: Optional[float] = None,
    audio_lang: Optional[str] = None,
) -> tuple[Path, str]:
    import yt_dlp
    from yt_dlp.utils import download_range_func

    out_dir = dest_dir or DOWNLOADS_DIR
    out_dir.mkdir(parents=True, exist_ok=True)
    out_tmpl = str(out_dir / "source_%(id)s.%(ext)s")

    base_fmt = (
        "bestvideo[height<=1080][vcodec^=avc1]+bestaudio[ext=m4a]/"
        "bestvideo[height<=1080][ext=mp4]+bestaudio[ext=m4a]/"
        "bestvideo[height<=1080]+bestaudio/"
        "best[height<=1080]/best"
    )
    if audio_lang and audio_lang != "auto":
        fmt_sel = (
            f"bestvideo[height<=1080][vcodec^=avc1]+bestaudio[language={audio_lang}]/"
            f"bestvideo[height<=1080]+bestaudio[language={audio_lang}]/"
            + base_fmt
        )
    else:
        fmt_sel = base_fmt

    common_opts: dict[str, Any] = {
        **_base_ydl_opts(),
        "outtmpl": out_tmpl,
        "merge_output_format": "mp4",
        "noplaylist": True,
        "quiet": True,
        "no_warnings": True,
    }

    if start_sec is not None and end_sec is not None and end_sec > start_sec:
        common_opts["download_ranges"] = download_range_func(None, [(float(start_sec), float(end_sec))])
        common_opts["force_keyframes_at_cuts"] = True

    attempts = [
        {**common_opts, "format": fmt_sel},
        {
            **common_opts,
            "format": "best[height<=1080]/bestvideo[height<=1080]+bestaudio/best",
            "extractor_args": {"youtube": {"player_client": ["default", "mweb", "tv"]}},
        },
    ]

    last_err: Optional[Exception] = None
    for idx, opts in enumerate(attempts):
        try:
            with yt_dlp.YoutubeDL(opts) as ydl:
                info = ydl.extract_info(url, download=True)
                title = info.get("title") or "Downloaded Video"
                filename = Path(ydl.prepare_filename(info))
                mp4_candidate = filename.with_suffix(".mp4")
                if mp4_candidate.exists():
                    return mp4_candidate, title
                if filename.exists():
                    return filename, title
                # Fallback: pick newest mp4 in out_dir
                files = sorted(out_dir.glob("source_*"), key=lambda p: p.stat().st_mtime, reverse=True)
                if files:
                    return files[0], title
            raise RuntimeError("yt-dlp completed but output file was not found.")
        except Exception as exc:
            last_err = exc
            if idx == 0:
                _cleanup_partial_downloads(out_dir)
                continue
            raise last_err
    raise last_err or RuntimeError("yt-dlp failed to download video.")


def ensure_builtin_assets() -> dict[str, Path]:
    """Synthesize built-in royalty-free music loops and a procedural gameplay/abstract underlay."""
    ASSETS_DIR.mkdir(parents=True, exist_ok=True)
    lofi_path = ASSETS_DIR / "lofi_pulse.mp3"
    ambient_path = ASSETS_DIR / "ambient_focus.mp3"
    grid_path = ASSETS_DIR / "kinetic_grid.mp4"

    if not lofi_path.exists():
        # Warm lofi chord pulse loop (16 seconds)
        expr = (
            "0.22*(sin(2*PI*220*t)+0.6*sin(2*PI*261.63*t)+0.5*sin(2*PI*329.63*t)+0.35*sin(2*PI*392*t))"
            "*(0.65+0.35*sin(2*PI*1.5*t))"
            "+0.14*sin(2*PI*110*t)*exp(-4*mod(t,0.5))"
        )
        subprocess.run(
            [
                FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
                "-f", "lavfi", "-i", f"aevalsrc='{expr}':s=44100:d=16",
                "-af", "lowpass=f=1100,afade=t=in:st=0:d=0.6,afade=t=out:st=15.4:d=0.6,volume=0.8",
                "-c:a", "libmp3lame", "-b:a", "128k", str(lofi_path),
            ],
            check=True,
        )

    if not ambient_path.exists():
        # Soft ambient pad (16 seconds)
        expr = (
            "0.18*(sin(2*PI*174.61*t)+0.7*sin(2*PI*220*t)+0.55*sin(2*PI*261.63*t))"
            "*(0.75+0.25*sin(2*PI*0.25*t))"
            "+0.08*sin(2*PI*349.23*t)*(0.5+0.5*sin(2*PI*0.5*t))"
        )
        subprocess.run(
            [
                FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
                "-f", "lavfi", "-i", f"aevalsrc='{expr}':s=44100:d=16",
                "-af", "lowpass=f=850,afade=t=in:st=0:d=1.0,afade=t=out:st=15.0:d=1.0,volume=0.75",
                "-c:a", "libmp3lame", "-b:a", "128k", str(ambient_path),
            ],
            check=True,
        )

    if not grid_path.exists():
        # 10-second loopable neon gradient wave underlay (1080x960, 30fps)
        subprocess.run(
            [
                FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
                "-f", "lavfi",
                "-i", "gradients=size=1080x960:rate=30:duration=10:speed=0.04:c0=0x0f172a:c1=0x4f46e5:c2=0x06b6d4:c3=0x9333ea:nb_colors=4:type=circular",
                "-vf", "drawgrid=width=90:height=90:thickness=2:color=white@0.09,eq=contrast=1.15:saturation=1.25",
                "-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p",
                str(grid_path),
            ],
            check=True,
        )

    return {
        "lofi_pulse": lofi_path,
        "ambient_focus": ambient_path,
        "kinetic_grid": grid_path,
    }


def _synthesize_speech_segments(work_dir: Path, segments: list[str]) -> tuple[Path, list[tuple[float, float, str]]]:
    """Generate a single WAV containing spoken segments separated by deliberate 1.25s pauses."""
    sr = 22050
    pause_samples = np.zeros(int(sr * 1.25), dtype=np.int16)
    lead_samples = np.zeros(int(sr * 0.4), dtype=np.int16)

    chunks: list[np.ndarray] = [lead_samples]
    timeline: list[tuple[float, float, str]] = []
    cursor = len(lead_samples) / sr

    for idx, text in enumerate(segments):
        seg_aiff = work_dir / f"seg_{idx}.aiff"
        seg_wav = work_dir / f"seg_{idx}.wav"
        used_say = False
        if Path(SAY_BIN).exists():
            try:
                subprocess.run([SAY_BIN, "-r", "182", "-o", str(seg_aiff), text], check=True)
                subprocess.run(
                    [
                        FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
                        "-i", str(seg_aiff), "-ac", "1", "-ar", str(sr), "-c:a", "pcm_s16le",
                        str(seg_wav),
                    ],
                    check=True,
                )
                used_say = True
            except Exception:
                used_say = False

        if not used_say:
            # Synthesize pleasant fallback tone sequence
            dur = max(6.0, len(text.split()) * 0.35)
            t = np.linspace(0, dur, int(sr * dur), endpoint=False)
            sig = (0.28 * np.sin(2 * np.pi * 220 * t) * (0.5 + 0.5 * np.sin(2 * np.pi * 3.5 * t)))
            samples = np.clip(sig * 32767, -32768, 32767).astype(np.int16)
        else:
            with wave.open(str(seg_wav), "rb") as wf:
                raw = wf.readframes(wf.getnframes())
                samples = np.frombuffer(raw, dtype=np.int16)

        dur = len(samples) / sr
        timeline.append((cursor, cursor + dur, text))
        chunks.append(samples)
        cursor += dur
        if idx < len(segments) - 1:
            chunks.append(pause_samples)
            cursor += len(pause_samples) / sr

    # Tail pad
    chunks.append(np.zeros(int(sr * 0.6), dtype=np.int16))
    full_audio = np.concatenate(chunks)
    out_wav = work_dir / "demo_audio.wav"
    with wave.open(str(out_wav), "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(sr)
        wf.writeframes(full_audio.tobytes())

    return out_wav, timeline


def _render_demo_frames(
    out_path: Path,
    audio_wav: Path,
    timeline: list[tuple[float, float, str]],
) -> None:
    """Create a sleek 1280x720 16:9 dark studio creator video with shifting speaker card & live waveform."""
    w, h = 1280, 720
    fps = 24

    with wave.open(str(audio_wav), "rb") as wf:
        sr = wf.getframerate()
        raw = wf.readframes(wf.getnframes())
        samples = np.frombuffer(raw, dtype=np.int16).astype(np.float32) / 32768.0
    total_dur = len(samples) / sr
    total_frames = int(math.ceil(total_dur * fps))

    # Precompute RMS per frame
    spf = max(1, int(sr / fps))
    frame_rms = np.zeros(total_frames, dtype=np.float32)
    for i in range(total_frames):
        s = i * spf
        e = min(len(samples), s + spf)
        if e > s:
            frame_rms[i] = float(np.sqrt(np.mean(samples[s:e] ** 2)))
    max_rms = max(float(np.max(frame_rms)), 1e-4)
    frame_rms = np.clip(frame_rms / max_rms, 0.0, 1.0)

    # Pre-render static dark studio background
    bg = Image.new("RGB", (w, h), (11, 14, 24))
    bg_draw = ImageDraw.Draw(bg)
    # Subtle studio grid
    for gx in range(0, w, 64):
        bg_draw.line([(gx, 0), (gx, h)], fill=(23, 28, 46), width=1)
    for gy in range(0, h, 64):
        bg_draw.line([(0, gy), (w, gy)], fill=(23, 28, 46), width=1)
    # Warm glow rings
    bg_draw.ellipse((-120, -180, 560, 500), outline=(79, 70, 229), width=2)
    bg_draw.ellipse((780, 260, 1440, 920), outline=(6, 182, 212), width=2)

    title_font = load_font(30)
    sub_font = load_font(20)
    badge_font = load_font(18)

    chapter_labels = [
        ("TOPIC 01", "The 3-Second Viral Hook Formula", (250, 204, 21)),
        ("TOPIC 02", "Why Auto-Cutting Silence Doubles Retention", (56, 189, 248)),
        ("TOPIC 03", "Build Your Free Creator Workflow", (168, 85, 247)),
    ]

    # Stream raw RGB frames directly into FFmpeg
    ffmpeg_cmd = [
        FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
        "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{w}x{h}", "-r", str(fps),
        "-i", "-",
        "-i", str(audio_wav),
        "-shortest",
        "-c:v", "libx264", "-preset", "veryfast", "-crf", "22", "-pix_fmt", "yuv420p",
        "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart",
        str(out_path),
    ]
    proc = subprocess.Popen(ffmpeg_cmd, stdin=subprocess.PIPE)
    assert proc.stdin is not None

    try:
        for fi in range(total_frames):
            t = fi / fps
            energy = float(frame_rms[fi])

            # Determine active topic
            seg_idx = 0
            for idx, (st, en, _) in enumerate(timeline):
                if t >= st - 0.5:
                    seg_idx = idx
            label, headline, accent = chapter_labels[min(seg_idx, len(chapter_labels) - 1)]

            # Speaker position smoothly shifts across topics (tests dynamic tracking!)
            target_positions = [390, 640, 890]
            if seg_idx == 0:
                speaker_x = target_positions[0]
            elif seg_idx == 1:
                st = timeline[1][0]
                alpha = max(0.0, min(1.0, (t - (st - 0.8)) / 1.2))
                speaker_x = target_positions[0] + (target_positions[1] - target_positions[0]) * alpha
            else:
                st = timeline[2][0]
                alpha = max(0.0, min(1.0, (t - (st - 0.8)) / 1.2))
                speaker_x = target_positions[1] + (target_positions[2] - target_positions[1]) * alpha

            frame = bg.copy()
            d = ImageDraw.Draw(frame)

            # Top broadcast badge
            d.rounded_rectangle([36, 30, 326, 72], radius=21, fill=(24, 30, 48), outline=accent, width=2)
            d.ellipse([54, 43, 70, 59], fill=(239, 68, 68) if int(t * 2) % 2 == 0 else (180, 40, 40))
            d.text((82, 40), f"STUDIO DEMO • {label}", font=badge_font, fill=(236, 240, 255))

            # Subtle headline in top right
            d.text((352, 36), headline, font=title_font, fill=(245, 247, 255))

            # Studio speaker avatar/card centered at speaker_x
            cx = int(speaker_x)
            cy = 340
            card_w, card_h = 340, 390
            d.rounded_rectangle(
                [cx - card_w // 2, cy - card_h // 2, cx + card_w // 2, cy + card_h // 2],
                radius=32,
                fill=(20, 26, 44),
                outline=(accent[0], accent[1], accent[2]),
                width=4 if energy > 0.25 else 2,
            )

            # Head & shoulders silhouette (clean geometric studio portrait)
            pulse_r = int(12 * energy)
            d.ellipse([cx - 64 - pulse_r, cy - 124 - pulse_r, cx + 64 + pulse_r, cy + 4 + pulse_r], outline=accent, width=2)
            # Shoulders
            d.rounded_rectangle([cx - 102, cy + 20, cx + 102, cy + 145], radius=56, fill=(55, 65, 105))
            # Head
            d.ellipse([cx - 56, cy - 116, cx + 56, cy - 4], fill=(240, 200, 172))
            # Eyes (simple clean studio look)
            d.ellipse([cx - 22, cy - 72, cx - 10, cy - 58], fill=(24, 28, 42))
            d.ellipse([cx + 10, cy - 72, cx + 22, cy - 58], fill=(24, 28, 42))
            # Expressive animated mouth driven by speech RMS energy
            mouth_h = max(4, int(4 + 18 * energy))
            d.rounded_rectangle([cx - 18, cy - 38 - mouth_h // 3, cx + 18, cy - 32 + mouth_h], radius=8, fill=(140, 56, 62))

            # Speaker name tag
            d.rounded_rectangle([cx - 95, cy + 140, cx + 95, cy + 178], radius=16, fill=(10, 13, 22))
            d.text((cx - 72, cy + 148), "ALEX • HOST", font=badge_font, fill=(240, 244, 255))

            # Audio waveform bars along bottom
            bar_count = 40
            bar_w = 18
            gap = 8
            start_x = (w - (bar_count * (bar_w + gap) - gap)) // 2
            base_y = 635
            for bi in range(bar_count):
                wave_mod = 0.55 + 0.45 * math.sin(t * 9.0 + bi * 0.48)
                bar_h = int(10 + 72 * energy * wave_mod)
                bx = start_x + bi * (bar_w + gap)
                d.rounded_rectangle(
                    [bx, base_y - bar_h // 2, bx + bar_w, base_y + bar_h // 2],
                    radius=6,
                    fill=accent if energy > 0.12 else (60, 72, 102),
                )

            d.text((40, h - 42), "OpenSsemble Local Demo  •  16:9 Source → Auto 9:16 Vertical Shorts", font=sub_font, fill=(138, 152, 185))
            proc.stdin.write(frame.tobytes())
    finally:
        proc.stdin.close()
        ret = proc.wait()
        if ret != 0:
            raise RuntimeError(f"FFmpeg demo frame render failed with code {ret}")


def generate_demo_video(dest_path: Path) -> Path:
    """Create a realistic ~65-72s spoken 16:9 video with 3 distinct viral topics and deliberate dead-air pauses."""
    dest_path.parent.mkdir(parents=True, exist_ok=True)
    work_dir = dest_path.parent / "_demo_build"
    work_dir.mkdir(parents=True, exist_ok=True)

    segments = [
        (
            "Stop scrolling for three seconds, because here is the biggest mistake creators make when clipping podcasts. "
            "Ninety percent of people waste the first two seconds introducing the guest instead of dropping the boldest claim right away. "
            "If you open with a shocking number or a direct question, your viewer retention jumps almost immediately. "
            "Always cut the throat clearing, tighten every pause, and make your first line impossible to ignore."
        ),
        (
            "Why do some short videos hit one million views while nearly identical clips die at three hundred? "
            "The secret comes down to pacing and visual motion. "
            "Every time there is a dead air pause longer than half a second, viewers swipe away to the next video. "
            "When you automatically remove silence, add dynamic punch in zooms, and highlight each spoken word on screen, "
            "even a simple talking head clip feels fast, sharp, and addictive to watch."
        ),
        (
            "How much money are creators spending every year on cloud clipping subscriptions when your own laptop can do it for free? "
            "With FFmpeg, local Whisper transcription, and smart face tracking, you get unlimited vertical shorts, custom animated captions, "
            "and instant multi language subtitles with zero credits and zero watermarks. "
            "Take one long interview today, turn it into three killer clips, and test which hook wins the feed."
        ),
    ]

    try:
        audio_wav, timeline = _synthesize_speech_segments(work_dir, segments)
        _render_demo_frames(dest_path, audio_wav, timeline)
    finally:
        shutil.rmtree(work_dir, ignore_errors=True)

    return dest_path
