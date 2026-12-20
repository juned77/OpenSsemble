"""FFmpeg 9.0.2 video/audio rendering pipeline (auto-cut, tracking, split-screen, filters, B-roll, RGBA captions)."""

from __future__ import annotations

import math
import shutil
import subprocess
from pathlib import Path
from typing import Optional

from backend.captions import build_caption_concat, export_srt, export_vtt
from backend.ingest import FFMPEG_BIN, ensure_builtin_assets, probe_media
from backend.models import ClipItem, ClipStyleConfig, WordItem, aspect_dimensions
from backend.tracker import (
    compute_action_track,
    compute_face_track,
    detect_facecam_box,
    keyframes_to_ffmpeg_x_expr,
)


def _compute_kept_intervals(
    clip_start: float,
    clip_end: float,
    words: list[WordItem],
    auto_cut: bool,
    max_gap: float = 0.55,
    pad: float = 0.14,
) -> tuple[list[tuple[float, float]], list[WordItem]]:
    """Build compacted kept intervals excluding deleted words and compressing long dead-air gaps."""
    active_words = sorted(
        [w for w in words if not w.deleted and w.end > clip_start and w.start < clip_end],
        key=lambda w: w.start,
    )

    if not active_words:
        return [(clip_start, max(clip_start + 0.5, clip_end))], []

    if not auto_cut and len(active_words) == len([w for w in words if w.end > clip_start and w.start < clip_end]):
        # Preserve entire clip window continuously
        remapped = [
            w.model_copy(
                update={
                    "start": round(max(0.0, w.start - clip_start), 3),
                    "end": round(max(0.05, min(clip_end, w.end) - clip_start), 3),
                }
            )
            for w in active_words
        ]
        return [(clip_start, max(clip_start + 0.5, clip_end))], remapped

    # Build speech spans merged across natural pauses <= max_gap
    intervals: list[list[float]] = []
    for w in active_words:
        ws = max(clip_start, w.start - pad)
        we = min(clip_end, w.end + pad)
        if not intervals:
            intervals.append([ws, we])
        elif ws - intervals[-1][1] <= max_gap:
            intervals[-1][1] = max(intervals[-1][1], we)
        else:
            intervals.append([ws, we])

    # Cap interval count at 18 so concat filtergraph stays super fast
    while len(intervals) > 18:
        gaps = [intervals[i + 1][0] - intervals[i][1] for i in range(len(intervals) - 1)]
        min_idx = gaps.index(min(gaps))
        intervals[min_idx][1] = intervals[min_idx + 1][1]
        intervals.pop(min_idx + 1)

    kept = [(round(a, 3), round(b, 3)) for a, b in intervals if b - a >= 0.08]
    if not kept:
        kept = [(clip_start, max(clip_start + 0.5, clip_end))]

    # Remap word timestamps onto compacted timeline
    offsets: list[float] = []
    cursor = 0.0
    for a, b in kept:
        offsets.append(cursor)
        cursor += (b - a)

    remapped_words: list[WordItem] = []
    for w in active_words:
        mid = (w.start + w.end) / 2.0
        target_idx = 0
        best_dist = 1e9
        for i, (a, b) in enumerate(kept):
            if a <= mid <= b:
                target_idx = i
                best_dist = 0.0
                break
            d = min(abs(mid - a), abs(mid - b))
            if d < best_dist:
                best_dist = d
                target_idx = i
        a, b = kept[target_idx]
        off = offsets[target_idx]
        rs = off + max(0.0, w.start - a)
        re_ = off + min(b - a, max(rs - off + 0.04, w.end - a))
        remapped_words.append(w.model_copy(update={"start": round(rs, 3), "end": round(re_, 3)}))

    return kept, remapped_words


def _extract_compacted_base(
    source_path: Path,
    intervals: list[tuple[float, float]],
    out_base: Path,
    has_audio: bool,
) -> float:
    """Cut and concatenate kept intervals cleanly into a temporary MP4."""
    if len(intervals) == 1:
        st, en = intervals[0]
        cmd = [
            FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
            "-ss", f"{st:.3f}", "-to", f"{en:.3f}",
            "-i", str(source_path),
            "-vf", "fps=30,setsar=1",
            "-c:v", "libx264", "-preset", "ultrafast", "-crf", "19", "-pix_fmt", "yuv420p",
        ]
        if has_audio:
            cmd += ["-c:a", "aac", "-b:a", "192k", "-ar", "44100", "-ac", "2"]
        else:
            cmd += ["-an"]
        cmd.append(str(out_base))
        subprocess.run(cmd, check=True)
    else:
        parts: list[str] = []
        concat_inputs: list[str] = []
        for idx, (st, en) in enumerate(intervals):
            seg_dur = max(0.08, en - st)
            parts.append(f"[0:v]trim=start={st:.3f}:end={en:.3f},setpts=PTS-STARTPTS,fps=30,setsar=1[v{idx}]")
            if has_audio:
                fade_d = min(0.015, seg_dur / 4.0)
                parts.append(
                    f"[0:a]atrim=start={st:.3f}:end={en:.3f},asetpts=PTS-STARTPTS,"
                    f"afade=t=in:st=0:d={fade_d:.3f},afade=t=out:st={max(0.0, seg_dur - fade_d):.3f}:d={fade_d:.3f},"
                    f"aformat=sample_rates=44100:channel_layouts=stereo[a{idx}]"
                )
                concat_inputs.append(f"[v{idx}][a{idx}]")
            else:
                concat_inputs.append(f"[v{idx}]")

        if has_audio:
            parts.append(f"{''.join(concat_inputs)}concat=n={len(intervals)}:v=1:a=1[vout][aout]")
            maps = ["-map", "[vout]", "-map", "[aout]", "-c:a", "aac", "-b:a", "192k"]
        else:
            parts.append(f"{''.join(concat_inputs)}concat=n={len(intervals)}:v=1:a=0[vout]")
            maps = ["-map", "[vout]", "-an"]

        cmd = [
            FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
            "-i", str(source_path),
            "-filter_complex", ";".join(parts),
            *maps,
            "-c:v", "libx264", "-preset", "ultrafast", "-crf", "19", "-pix_fmt", "yuv420p",
            str(out_base),
        ]
        subprocess.run(cmd, check=True)

    return probe_media(out_base)["duration"]


def _color_filter_expr(color_filter: str) -> str:
    mapping = {
        "vibrant": "eq=saturation=1.28:contrast=1.06",
        "warm": "colorbalance=rs=0.08:gs=0.02:bs=-0.08,eq=saturation=1.08",
        "contrast": "eq=contrast=1.18:brightness=-0.02:saturation=1.10",
        "bw": "hue=s=0,eq=contrast=1.14",
    }
    return mapping.get(color_filter, "")


def _auto_zoom_scale_expr(duration: float) -> str:
    """Build smooth alternating punch-in zoom factor (1.0 → 1.11) on key beat intervals."""
    if duration < 5.0:
        return "1"
    pulses: list[str] = []
    t = 3.2
    while t < duration - 2.0 and len(pulses) < 8:
        end_t = min(duration - 0.5, t + 2.8)
        pulses.append(f"between(t,{t:.2f},{end_t:.2f})")
        t += 6.2
    if not pulses:
        return "1"
    return f"(1+0.10*({'+'.join(pulses)}))"


def _encode_with_fallback(cmd_prefix: list[str], out_path: Path) -> None:
    """Prefer Apple Silicon VideoToolbox H.264 encoder with automatic libx264 fallback."""
    vt_cmd = cmd_prefix + ["-c:v", "h264_videotoolbox", "-b:v", "6M", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", str(out_path)]
    try:
        res = subprocess.run(vt_cmd, capture_output=True, text=True)
        if res.returncode == 0 and out_path.exists() and out_path.stat().st_size > 1000:
            return
    except Exception:
        pass

    x264_cmd = cmd_prefix + ["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart", str(out_path)]
    res = subprocess.run(x264_cmd, capture_output=True, text=True)
    if res.returncode != 0:
        raise RuntimeError(f"FFmpeg render failed:\n{res.stderr[-1500:]}")


def render_clip(
    source_path: Path,
    clip: ClipItem,
    work_dir: Path,
    video_mode: str = "talking",
    src_has_audio: bool = True,
) -> dict[str, str | float]:
    """Render a full styled clip MP4, SRT, VTT, and thumbnail JPEG."""
    work_dir.mkdir(parents=True, exist_ok=True)
    style: ClipStyleConfig = clip.style
    out_w, out_h = aspect_dimensions(style.aspect_ratio)
    assets = ensure_builtin_assets()

    tmp_dir = work_dir / "_tmp"
    tmp_dir.mkdir(parents=True, exist_ok=True)
    base_mp4 = tmp_dir / "base.mp4"

    try:
        # 1. Timeline compaction (auto-cut silence + exclude deleted editor words)
        intervals, remapped_words = _compute_kept_intervals(
            clip.start, clip.end, clip.words, auto_cut=style.auto_cut
        )
        compacted_dur = _extract_compacted_base(source_path, intervals, base_mp4, src_has_audio)
        compacted_dur = max(0.5, compacted_dur)
        base_meta = probe_media(base_mp4)
        bw, bh = max(2, base_meta["width"]), max(2, base_meta["height"])
        has_audio = bool(base_meta["has_audio"])

        # 2. Build RGBA Pillow animated captions + hook/CTA/end screen concat
        concat_path, chunks = build_caption_concat(
            out_dir=tmp_dir,
            words=remapped_words,
            total_duration=compacted_dur,
            out_w=out_w,
            out_h=out_h,
            style=style,
            hook_text=clip.hook_text or clip.title,
        )
        srt_path = work_dir / f"{clip.clip_id}.srt"
        vtt_path = work_dir / f"{clip.clip_id}.vtt"
        export_srt(chunks, srt_path)
        export_vtt(chunks, vtt_path)

        # 3. Framing / Tracking filtergraph
        inputs = ["-i", str(base_mp4), "-f", "concat", "-safe", "0", "-i", str(concat_path)]
        next_in = 2
        filter_parts: list[str] = []

        # Track crop mode
        crop_mode = style.crop_mode
        if crop_mode == "auto" and video_mode == "game":
            crop_mode = "game_split"

        zoom_expr = _auto_zoom_scale_expr(compacted_dur) if style.auto_zoom else "1"

        if crop_mode == "fit_blur":
            filter_parts.append(
                f"[0:v]split=2[bg_in][fg_in];"
                f"[bg_in]scale={out_w}:{out_h}:force_original_aspect_ratio=increase,"
                f"crop={out_w}:{out_h},gblur=sigma=28,eq=brightness=-0.12[bg_v];"
                f"[fg_in]scale={out_w}:{out_h}:force_original_aspect_ratio=decrease[fg_v];"
                f"[bg_v][fg_v]overlay=(W-w)/2:(H-h)/2,setsar=1[framed]"
            )
        elif crop_mode == "game_split":
            top_h = int(round(out_h * 0.38 / 2) * 2)
            bot_h = out_h - top_h
            fx, fy, fw, fh = detect_facecam_box(base_mp4, bw, bh, 0.0, compacted_dur, style.facecam_corner)
            filter_parts.append(
                f"[0:v]split=2[cam_in][play_in];"
                f"[cam_in]crop={fw}:{fh}:{fx}:{fy},"
                f"scale={out_w}:{top_h}:force_original_aspect_ratio=increase,crop={out_w}:{top_h}[cam_v];"
                f"[play_in]scale={out_w}:{bot_h}:force_original_aspect_ratio=increase,crop={out_w}:{bot_h}[play_v];"
                f"[cam_v][play_v]vstack=inputs=2,setsar=1[framed]"
            )
        elif crop_mode == "gameplay_underlay":
            top_h = out_h // 2
            bot_h = out_h - top_h
            underlay_path = Path(style.custom_underlay_path) if (style.underlay_video == "custom" and style.custom_underlay_path and Path(style.custom_underlay_path).exists()) else assets["kinetic_grid"]
            inputs += ["-stream_loop", "-1", "-i", str(underlay_path)]
            u_idx = next_in
            next_in += 1
            filter_parts.append(
                f"[0:v]scale={out_w}:{top_h}:force_original_aspect_ratio=increase,crop={out_w}:{top_h}[top_v];"
                f"[{u_idx}:v]trim=duration={compacted_dur:.3f},setpts=PTS-STARTPTS,"
                f"scale={out_w}:{bot_h}:force_original_aspect_ratio=increase,crop={out_w}:{bot_h}[bot_v];"
                f"[top_v][bot_v]vstack=inputs=2,setsar=1[framed]"
            )
        else:
            # "auto" (face/action tracking) or "fill" (center)
            scale_ratio = max(out_w / bw, out_h / bh)
            base_sw = max(out_w, int(math.ceil(bw * scale_ratio / 2.0) * 2))
            base_sh = max(out_h, int(math.ceil(bh * scale_ratio / 2.0) * 2))

            if crop_mode == "auto" and base_sw > out_w + 8:
                if video_mode == "sports":
                    kfs = compute_action_track(base_mp4, 0.0, compacted_dur)
                else:
                    kfs = compute_face_track(base_mp4, 0.0, compacted_dur)
                x_expr = keyframes_to_ffmpeg_x_expr(kfs, base_sw, out_w)
                if style.auto_zoom and zoom_expr != "1":
                    filter_parts.append(
                        f"[0:v]scale=w='trunc({base_sw}*{zoom_expr}/2)*2':h='trunc({base_sh}*{zoom_expr}/2)*2':eval=frame,"
                        f"crop={out_w}:{out_h}:'clip({x_expr}+(iw-{base_sw})/2,0,iw-{out_w})':'(ih-{out_h})/2',setsar=1[framed]"
                    )
                else:
                    filter_parts.append(
                        f"[0:v]scale={base_sw}:{base_sh},"
                        f"crop={out_w}:{out_h}:'{x_expr}':'(ih-{out_h})/2',setsar=1[framed]"
                    )
            else:
                if style.auto_zoom and zoom_expr != "1":
                    filter_parts.append(
                        f"[0:v]scale=w='trunc({base_sw}*{zoom_expr}/2)*2':h='trunc({base_sh}*{zoom_expr}/2)*2':eval=frame,"
                        f"crop={out_w}:{out_h}:'(iw-{out_w})/2':'(ih-{out_h})/2',setsar=1[framed]"
                    )
                else:
                    filter_parts.append(
                        f"[0:v]scale={base_sw}:{base_sh},"
                        f"crop={out_w}:{out_h}:'(iw-{out_w})/2':'(ih-{out_h})/2',setsar=1[framed]"
                    )

        # 4. Color filter
        cf = _color_filter_expr(style.color_filter)
        if cf:
            filter_parts.append(f"[framed]{cf}[graded]")
            cur_v = "graded"
        else:
            cur_v = "framed"

        # 5. Optional B-Roll cutaway overlays
        for b_idx, br in enumerate(style.broll_overlays or []):
            b_path = Path(br.asset_path)
            if not b_path.exists():
                continue
            b_start = max(0.0, float(br.start))
            b_end = min(compacted_dur, float(br.end))
            if b_end <= b_start + 0.1:
                continue
            is_img = b_path.suffix.lower() in (".png", ".jpg", ".jpeg", ".webp")
            if is_img:
                inputs += ["-loop", "1", "-i", str(b_path)]
            else:
                inputs += ["-stream_loop", "-1", "-i", str(b_path)]
            in_id = next_in
            next_in += 1
            filter_parts.append(
                f"[{in_id}:v]scale={out_w}:{out_h}:force_original_aspect_ratio=increase,crop={out_w}:{out_h}[br{b_idx}];"
                f"[{cur_v}][br{b_idx}]overlay=0:0:enable='between(t,{b_start:.2f},{b_end:.2f})':shortest=1[vb{b_idx}]"
            )
            cur_v = f"vb{b_idx}"

        # 6. Composite RGBA animated caption & overlay stream
        filter_parts.append(
            f"[1:v]fps=30,format=rgba[ovr];"
            f"[{cur_v}][ovr]overlay=0:0:format=auto:eof_action=pass[vfinal]"
        )

        # 7. Audio mastering + optional background music
        music_path: Optional[Path] = None
        if style.bg_music == "lofi_pulse":
            music_path = assets["lofi_pulse"]
        elif style.bg_music == "ambient_focus":
            music_path = assets["ambient_focus"]
        elif style.bg_music == "custom" and style.custom_music_path and Path(style.custom_music_path).exists():
            music_path = Path(style.custom_music_path)

        audio_maps: list[str]
        if music_path is not None and music_path.exists() and style.bg_music_volume > 0.005:
            inputs += ["-stream_loop", "-1", "-i", str(music_path)]
            m_idx = next_in
            next_in += 1
            vol = min(0.45, max(0.01, float(style.bg_music_volume)))
            if has_audio:
                filter_parts.append(
                    f"[{m_idx}:a]atrim=duration={compacted_dur:.3f},asetpts=PTS-STARTPTS,volume={vol:.3f}[bgm];"
                    f"[0:a][bgm]amix=inputs=2:duration=first:dropout_transition=0,"
                    f"loudnorm=I=-16:TP=-1.5:LRA=11[afinal]"
                )
            else:
                filter_parts.append(
                    f"[{m_idx}:a]atrim=duration={compacted_dur:.3f},asetpts=PTS-STARTPTS,volume={vol:.3f}[afinal]"
                )
            audio_maps = ["-map", "[vfinal]", "-map", "[afinal]"]
        elif has_audio:
            filter_parts.append("[0:a]loudnorm=I=-16:TP=-1.5:LRA=11[afinal]")
            audio_maps = ["-map", "[vfinal]", "-map", "[afinal]"]
        else:
            # Generate silent stereo track so every MP4 has a valid audio stream
            inputs += ["-f", "lavfi", "-t", f"{compacted_dur:.3f}", "-i", "anullsrc=channel_layout=stereo:sample_rate=44100"]
            s_idx = next_in
            next_in += 1
            audio_maps = ["-map", "[vfinal]", "-map", f"{s_idx}:a"]

        out_mp4 = work_dir / f"{clip.clip_id}.mp4"
        cmd_prefix = [
            FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
            *inputs,
            "-filter_complex", ";".join(filter_parts),
            *audio_maps,
            "-t", f"{compacted_dur:.3f}",
        ]
        _encode_with_fallback(cmd_prefix, out_mp4)

        # 8. Extract poster thumbnail
        thumb_path = work_dir / f"{clip.clip_id}_thumb.jpg"
        thumb_t = min(1.2, compacted_dur * 0.3)
        subprocess.run(
            [
                FFMPEG_BIN, "-y", "-hide_banner", "-loglevel", "error",
                "-ss", f"{thumb_t:.2f}", "-i", str(out_mp4),
                "-frames:v", "1", "-q:v", "3", str(thumb_path),
            ],
            check=True,
        )

        return {
            "mp4": str(out_mp4),
            "srt": str(srt_path),
            "vtt": str(vtt_path),
            "thumb": str(thumb_path),
            "duration": round(compacted_dur, 2),
        }
    finally:
        shutil.rmtree(tmp_dir, ignore_errors=True)
