use anyhow::{anyhow, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::bins::ffmpeg_bin;
use crate::captions::{build_caption_concat, export_srt, export_vtt};
use crate::ingest::{ensure_builtin_assets, probe_media};
use crate::models::{aspect_dimensions, ClipItem, WordItem};
use crate::tracker::{
    compute_action_track, compute_face_track, detect_facecam_box, keyframes_to_ffmpeg_x_expr,
};

pub struct RenderOutputs {
    pub mp4: PathBuf,
    pub srt: PathBuf,
    pub vtt: PathBuf,
    pub thumb: PathBuf,
    pub duration: f64,
}

fn compute_kept_intervals(
    clip_start: f64,
    clip_end: f64,
    words: &[WordItem],
    auto_cut: bool,
) -> (Vec<(f64, f64)>, Vec<WordItem>) {
    let max_gap = 0.55;
    let pad = 0.14;
    let mut active: Vec<WordItem> = words
        .iter()
        .filter(|w| !w.deleted && w.end > clip_start && w.start < clip_end)
        .cloned()
        .collect();
    active.sort_by(|a, b| a.start.partial_cmp(&b.start).unwrap_or(std::cmp::Ordering::Equal));

    if active.is_empty() {
        return (vec![(clip_start, clip_end.max(clip_start + 0.5))], Vec::new());
    }

    let total_in_window = words
        .iter()
        .filter(|w| w.end > clip_start && w.start < clip_end)
        .count();
    if !auto_cut && active.len() == total_in_window {
        let remapped = active
            .into_iter()
            .map(|mut w| {
                w.start = ((w.start - clip_start).max(0.0) * 1000.0).round() / 1000.0;
                w.end = (((w.end.min(clip_end)) - clip_start).max(0.05) * 1000.0).round() / 1000.0;
                w
            })
            .collect();
        return (vec![(clip_start, clip_end.max(clip_start + 0.5))], remapped);
    }

    let mut intervals: Vec<[f64; 2]> = Vec::new();
    for w in &active {
        let ws = (w.start - pad).max(clip_start);
        let we = (w.end + pad).min(clip_end);
        if let Some(last) = intervals.last_mut() {
            if ws - last[1] <= max_gap {
                last[1] = last[1].max(we);
                continue;
            }
        }
        intervals.push([ws, we]);
    }

    while intervals.len() > 18 {
        let mut min_idx = 0usize;
        let mut min_gap = f64::MAX;
        for i in 0..intervals.len() - 1 {
            let g = intervals[i + 1][0] - intervals[i][1];
            if g < min_gap {
                min_gap = g;
                min_idx = i;
            }
        }
        intervals[min_idx][1] = intervals[min_idx + 1][1];
        intervals.remove(min_idx + 1);
    }

    let mut kept: Vec<(f64, f64)> = intervals
        .into_iter()
        .filter(|x| x[1] - x[0] >= 0.08)
        .map(|x| ((x[0] * 1000.0).round() / 1000.0, (x[1] * 1000.0).round() / 1000.0))
        .collect();
    if kept.is_empty() {
        kept.push((clip_start, clip_end.max(clip_start + 0.5)));
    }

    let mut offsets = Vec::with_capacity(kept.len());
    let mut cursor = 0.0;
    for &(a, b) in &kept {
        offsets.push(cursor);
        cursor += b - a;
    }

    let remapped = active
        .into_iter()
        .map(|mut w| {
            let mid = (w.start + w.end) / 2.0;
            let mut best_i = 0usize;
            let mut best_d = f64::MAX;
            for (i, &(a, b)) in kept.iter().enumerate() {
                if mid >= a && mid <= b {
                    best_i = i;
                    break;
                }
                let d = (mid - a).abs().min((mid - b).abs());
                if d < best_d {
                    best_d = d;
                    best_i = i;
                }
            }
            let (a, b) = kept[best_i];
            let off = offsets[best_i];
            let rs = off + (w.start - a).max(0.0);
            let re = off + (w.end - a).max(rs - off + 0.04).min(b - a);
            w.start = (rs * 1000.0).round() / 1000.0;
            w.end = (re * 1000.0).round() / 1000.0;
            w
        })
        .collect();

    (kept, remapped)
}

fn extract_compacted_base(
    source_path: &Path,
    intervals: &[(f64, f64)],
    out_base: &Path,
    has_audio: bool,
) -> Result<f64> {
    let ff = ffmpeg_bin();
    if intervals.len() == 1 {
        let (st, en) = intervals[0];
        let mut cmd = Command::new(&ff);
        cmd.args(["-y", "-hide_banner", "-loglevel", "error"])
            .args(["-ss", &format!("{st:.3}"), "-to", &format!("{en:.3}"), "-i"])
            .arg(source_path)
            .args(["-vf", "fps=30,setsar=1", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "19", "-pix_fmt", "yuv420p"]);
        if has_audio {
            cmd.args(["-c:a", "aac", "-b:a", "192k", "-ar", "44100", "-ac", "2"]);
        } else {
            cmd.arg("-an");
        }
        let out = cmd.arg(out_base).output()?;
        if !out.status.success() {
            return Err(anyhow!("Base extract failed: {}", String::from_utf8_lossy(&out.stderr)));
        }
    } else {
        let mut parts = Vec::new();
        let mut c_ins = Vec::new();
        for (i, &(st, en)) in intervals.iter().enumerate() {
            let sd = (en - st).max(0.08);
            parts.push(format!("[0:v]trim=start={st:.3}:end={en:.3},setpts=PTS-STARTPTS,fps=30,setsar=1[v{i}]"));
            if has_audio {
                let fd = (sd / 4.0).min(0.015);
                parts.push(format!(
                    "[0:a]atrim=start={st:.3}:end={en:.3},asetpts=PTS-STARTPTS,afade=t=in:st=0:d={fd:.3},afade=t=out:st={:.3}:d={fd:.3},aformat=sample_rates=44100:channel_layouts=stereo[a{i}]",
                    (sd - fd).max(0.0)
                ));
                c_ins.push(format!("[v{i}][a{i}]"));
            } else {
                c_ins.push(format!("[v{i}]"));
            }
        }
        let mut cmd = Command::new(&ff);
        cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-i"]).arg(source_path);
        if has_audio {
            parts.push(format!("{}concat=n={}:v=1:a=1[vout][aout]", c_ins.join(""), intervals.len()));
            cmd.args(["-filter_complex", &parts.join(";"), "-map", "[vout]", "-map", "[aout]", "-c:a", "aac", "-b:a", "192k"]);
        } else {
            parts.push(format!("{}concat=n={}:v=1:a=0[vout]", c_ins.join(""), intervals.len()));
            cmd.args(["-filter_complex", &parts.join(";"), "-map", "[vout]", "-an"]);
        }
        let out = cmd
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-crf", "19", "-pix_fmt", "yuv420p"])
            .arg(out_base)
            .output()?;
        if !out.status.success() {
            return Err(anyhow!("Base concat failed: {}", String::from_utf8_lossy(&out.stderr)));
        }
    }
    Ok(probe_media(out_base)?.duration)
}

fn color_filter_expr(cf: &str) -> &'static str {
    match cf {
        "vibrant" => "eq=saturation=1.28:contrast=1.06",
        "warm" => "colorbalance=rs=0.08:gs=0.02:bs=-0.08,eq=saturation=1.08",
        "contrast" => "eq=contrast=1.18:brightness=-0.02:saturation=1.10",
        "bw" => "hue=s=0,eq=contrast=1.14",
        _ => "",
    }
}

fn auto_zoom_expr(duration: f64) -> String {
    if duration < 5.0 {
        return "1".into();
    }
    let mut pulses = Vec::new();
    let mut t = 3.2;
    while t < duration - 2.0 && pulses.len() < 8 {
        let e = (t + 2.8).min(duration - 0.5);
        pulses.push(format!("between(t,{t:.2},{e:.2})"));
        t += 6.2;
    }
    if pulses.is_empty() {
        "1".into()
    } else {
        format!("(1+0.10*({}))", pulses.join("+"))
    }
}

fn encode_with_fallback(base_args: &[String], out_path: &Path) -> Result<()> {
    let ff = ffmpeg_bin();
    // Prefer VideoToolbox on macOS for fast hardware H.264 encode
    #[cfg(target_os = "macos")]
    {
        let mut vt = Command::new(&ff);
        vt.args(base_args)
            .args(["-c:v", "h264_videotoolbox", "-b:v", "6M", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"])
            .arg(out_path);
        if let Ok(o) = vt.output() {
            if o.status.success() && out_path.metadata().map(|m| m.len()).unwrap_or(0) > 1000 {
                return Ok(());
            }
        }
    }
    let mut x264 = Command::new(&ff);
    x264.args(base_args)
        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"])
        .arg(out_path);
    let o = x264.output()?;
    if !o.status.success() {
        let err = String::from_utf8_lossy(&o.stderr);
        return Err(anyhow!("FFmpeg render failed: {}", err.chars().rev().take(1200).collect::<String>().chars().rev().collect::<String>()));
    }
    Ok(())
}

pub fn render_clip(
    source_path: &Path,
    clip: &ClipItem,
    work_dir: &Path,
    video_mode: &str,
    src_has_audio: bool,
) -> Result<RenderOutputs> {
    fs::create_dir_all(work_dir)?;
    let style = &clip.style;
    let (out_w, out_h) = aspect_dimensions(&style.aspect_ratio);
    let (lofi_path, ambient_path, grid_path) = ensure_builtin_assets();

    let tmp_dir = work_dir.join(format!("_tmp_{}", clip.clip_id));
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir)?;
    let base_mp4 = tmp_dir.join("base.mp4");

    let res = (|| -> Result<RenderOutputs> {
        let (intervals, remapped) = compute_kept_intervals(clip.start, clip.end, &clip.words, style.auto_cut);
        let dur = extract_compacted_base(source_path, &intervals, &base_mp4, src_has_audio)?.max(0.5);
        let base_meta = probe_media(&base_mp4)?;
        let bw = base_meta.width.max(2);
        let bh = base_meta.height.max(2);
        let has_audio = base_meta.has_audio;

        let hook_txt = if clip.hook_text.trim().is_empty() { &clip.title } else { &clip.hook_text };
        let (concat_path, chunks) = build_caption_concat(&tmp_dir, &remapped, dur, out_w, out_h, style, hook_txt)?;

        let srt_path = work_dir.join(format!("{}.srt", clip.clip_id));
        let vtt_path = work_dir.join(format!("{}.vtt", clip.clip_id));
        export_srt(&chunks, &srt_path)?;
        export_vtt(&chunks, &vtt_path)?;

        let mut args: Vec<String> = vec![
            "-y".into(), "-hide_banner".into(), "-loglevel".into(), "error".into(),
            "-i".into(), base_mp4.to_string_lossy().into(),
            "-f".into(), "concat".into(), "-safe".into(), "0".into(), "-i".into(), concat_path.to_string_lossy().into(),
        ];
        let mut next_in = 2usize;
        let mut filter_parts = Vec::new();

        let crop_mode = if style.crop_mode == "auto" && video_mode == "game" {
            "game_split"
        } else {
            style.crop_mode.as_str()
        };
        let zoom_expr = if style.auto_zoom { auto_zoom_expr(dur) } else { "1".into() };

        match crop_mode {
            "fit_blur" => {
                filter_parts.push(format!(
                    "[0:v]split=2[bg_in][fg_in];\
[bg_in]scale={out_w}:{out_h}:force_original_aspect_ratio=increase,crop={out_w}:{out_h},gblur=sigma=28,eq=brightness=-0.12[bg_v];\
[fg_in]scale={out_w}:{out_h}:force_original_aspect_ratio=decrease[fg_v];\
[bg_v][fg_v]overlay=(W-w)/2:(H-h)/2,setsar=1[framed]"
                ));
            }
            "game_split" => {
                let top_h = (((out_h as f64 * 0.38) / 2.0).round() as u32) * 2;
                let bot_h = out_h - top_h;
                let (fx, fy, fw, fh) = detect_facecam_box(&base_mp4, bw, bh, dur, &style.facecam_corner);
                filter_parts.push(format!(
                    "[0:v]split=2[cam_in][play_in];\
[cam_in]crop={fw}:{fh}:{fx}:{fy},scale={out_w}:{top_h}:force_original_aspect_ratio=increase,crop={out_w}:{top_h}[cam_v];\
[play_in]scale={out_w}:{bot_h}:force_original_aspect_ratio=increase,crop={out_w}:{bot_h}[play_v];\
[cam_v][play_v]vstack=inputs=2,setsar=1[framed]"
                ));
            }
            "gameplay_underlay" => {
                let top_h = out_h / 2;
                let bot_h = out_h - top_h;
                let underlay = style
                    .custom_underlay_path
                    .as_deref()
                    .filter(|p| style.underlay_video == "custom" && Path::new(p).is_file())
                    .map(PathBuf::from)
                    .unwrap_or(grid_path);
                args.extend(["-stream_loop".into(), "-1".into(), "-i".into(), underlay.to_string_lossy().into()]);
                let u_idx = next_in;
                next_in += 1;
                filter_parts.push(format!(
                    "[0:v]scale={out_w}:{top_h}:force_original_aspect_ratio=increase,crop={out_w}:{top_h}[top_v];\
[{u_idx}:v]trim=duration={dur:.3},setpts=PTS-STARTPTS,scale={out_w}:{bot_h}:force_original_aspect_ratio=increase,crop={out_w}:{bot_h}[bot_v];\
[top_v][bot_v]vstack=inputs=2,setsar=1[framed]"
                ));
            }
            _ => {
                let scale_ratio = (out_w as f64 / bw as f64).max(out_h as f64 / bh as f64);
                let base_sw = (((bw as f64 * scale_ratio) / 2.0).ceil() as u32 * 2).max(out_w);
                let base_sh = (((bh as f64 * scale_ratio) / 2.0).ceil() as u32 * 2).max(out_h);

                if crop_mode == "auto" && base_sw > out_w + 8 {
                    let kfs = if video_mode == "sports" {
                        compute_action_track(&base_mp4, 0.0, dur)
                    } else {
                        compute_face_track(&base_mp4, 0.0, dur)
                    };
                    let x_expr = keyframes_to_ffmpeg_x_expr(&kfs, base_sw, out_w);
                    if style.auto_zoom && zoom_expr != "1" {
                        filter_parts.push(format!(
                            "[0:v]scale=w='trunc({base_sw}*{zoom_expr}/2)*2':h='trunc({base_sh}*{zoom_expr}/2)*2':eval=frame,\
crop={out_w}:{out_h}:'clip({x_expr}+(iw-{base_sw})/2,0,iw-{out_w})':'(ih-{out_h})/2',setsar=1[framed]"
                        ));
                    } else {
                        filter_parts.push(format!(
                            "[0:v]scale={base_sw}:{base_sh},crop={out_w}:{out_h}:'{x_expr}':'(ih-{out_h})/2',setsar=1[framed]"
                        ));
                    }
                } else if style.auto_zoom && zoom_expr != "1" {
                    filter_parts.push(format!(
                        "[0:v]scale=w='trunc({base_sw}*{zoom_expr}/2)*2':h='trunc({base_sh}*{zoom_expr}/2)*2':eval=frame,\
crop={out_w}:{out_h}:'(iw-{out_w})/2':'(ih-{out_h})/2',setsar=1[framed]"
                    ));
                } else {
                    filter_parts.push(format!(
                        "[0:v]scale={base_sw}:{base_sh},crop={out_w}:{out_h}:'(iw-{out_w})/2':'(ih-{out_h})/2',setsar=1[framed]"
                    ));
                }
            }
        }

        let cf = color_filter_expr(&style.color_filter);
        let mut cur_v = if !cf.is_empty() {
            filter_parts.push(format!("[framed]{cf}[graded]"));
            "graded".to_string()
        } else {
            "framed".to_string()
        };

        // B-Roll cutaways
        for (bi, br) in style.broll_overlays.iter().enumerate() {
            let bp = Path::new(&br.asset_path);
            if !bp.is_file() {
                continue;
            }
            let bs = br.start.max(0.0);
            let be = br.end.min(dur);
            if be <= bs + 0.1 {
                continue;
            }
            let ext = bp.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
            let is_img = matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp");
            if is_img {
                args.extend(["-loop".into(), "1".into(), "-i".into(), br.asset_path.clone()]);
            } else {
                args.extend(["-stream_loop".into(), "-1".into(), "-i".into(), br.asset_path.clone()]);
            }
            let in_id = next_in;
            next_in += 1;
            filter_parts.push(format!(
                "[{in_id}:v]scale={out_w}:{out_h}:force_original_aspect_ratio=increase,crop={out_w}:{out_h}[br{bi}];\
[{cur_v}][br{bi}]overlay=0:0:enable='between(t,{bs:.2},{be:.2})':shortest=1[vb{bi}]"
            ));
            cur_v = format!("vb{bi}");
        }

        // Caption RGBA overlay
        filter_parts.push(format!("[1:v]fps=30,format=rgba[ovr];[{cur_v}][ovr]overlay=0:0:format=auto:eof_action=pass[vfinal]"));

        // Audio mastering + music
        let music_path: Option<PathBuf> = match style.bg_music.as_str() {
            "lofi_pulse" if lofi_path.is_file() => Some(lofi_path),
            "ambient_focus" if ambient_path.is_file() => Some(ambient_path),
            "custom" => style
                .custom_music_path
                .as_deref()
                .filter(|p| Path::new(p).is_file())
                .map(PathBuf::from),
            _ => None,
        };

        let mut maps = vec!["-map".to_string(), "[vfinal]".to_string()];
        if let Some(mp) = music_path {
            if style.bg_music_volume > 0.005 {
                args.extend(["-stream_loop".into(), "-1".into(), "-i".into(), mp.to_string_lossy().into()]);
                let m_idx = next_in;
                let vol = style.bg_music_volume.clamp(0.01, 0.45);
                if has_audio {
                    filter_parts.push(format!(
                        "[{m_idx}:a]atrim=duration={dur:.3},asetpts=PTS-STARTPTS,volume={vol:.3}[bgm];\
[0:a][bgm]amix=inputs=2:duration=first:dropout_transition=0,loudnorm=I=-16:TP=-1.5:LRA=11[afinal]"
                    ));
                } else {
                    filter_parts.push(format!(
                        "[{m_idx}:a]atrim=duration={dur:.3},asetpts=PTS-STARTPTS,volume={vol:.3}[afinal]"
                    ));
                }
                maps.extend(["-map".into(), "[afinal]".into()]);
            } else if has_audio {
                filter_parts.push("[0:a]loudnorm=I=-16:TP=-1.5:LRA=11[afinal]".into());
                maps.extend(["-map".into(), "[afinal]".into()]);
            }
        } else if has_audio {
            filter_parts.push("[0:a]loudnorm=I=-16:TP=-1.5:LRA=11[afinal]".into());
            maps.extend(["-map".into(), "[afinal]".into()]);
        } else {
            args.extend(["-f".into(), "lavfi".into(), "-t".into(), format!("{dur:.3}"), "-i".into(), "anullsrc=channel_layout=stereo:sample_rate=44100".into()]);
            let s_idx = next_in;
            maps.extend(["-map".into(), format!("{s_idx}:a")]);
        }

        let out_mp4 = work_dir.join(format!("{}.mp4", clip.clip_id));
        args.extend(["-filter_complex".into(), filter_parts.join(";")]);
        args.extend(maps);
        args.extend(["-t".into(), format!("{dur:.3}")]);
        encode_with_fallback(&args, &out_mp4)?;

        let thumb_path = work_dir.join(format!("{}_thumb.jpg", clip.clip_id));
        let thumb_t = (dur * 0.3).min(1.2);
        let _ = Command::new(ffmpeg_bin())
            .args(["-y", "-hide_banner", "-loglevel", "error", "-ss", &format!("{thumb_t:.2}"), "-i"])
            .arg(&out_mp4)
            .args(["-frames:v", "1", "-q:v", "3"])
            .arg(&thumb_path)
            .status();

        Ok(RenderOutputs {
            mp4: out_mp4,
            srt: srt_path,
            vtt: vtt_path,
            thumb: thumb_path,
            duration: (dur * 100.0).round() / 100.0,
        })
    })();

    let _ = fs::remove_dir_all(&tmp_dir);
    res
}
