use anyhow::{anyhow, Context, Result};
use image::{Rgb, RgbImage};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::bins::{ensure_yt_dlp_bin, ffmpeg_bin, ffprobe_bin, js_runtime_arg};
use crate::captions::{draw_filled_rounded_rect, draw_text_left, load_display_font};
use crate::models::{assets_dir, downloads_dir};

#[derive(Debug, Clone, Serialize)]
pub struct MediaMeta {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: f64,
    pub has_video: bool,
    pub has_audio: bool,
    pub size_bytes: u64,
    pub codec_video: Option<String>,
    pub codec_audio: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioTrack {
    pub code: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct UrlProbeInfo {
    pub title: String,
    pub duration: f64,
    pub thumbnail: String,
    pub uploader: String,
    pub extractor: String,
    pub webpage_url: String,
    pub audio_tracks: Vec<AudioTrack>,
}

pub fn probe_media(path: &Path) -> Result<MediaMeta> {
    let out = Command::new(ffprobe_bin())
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .context("Failed to execute ffprobe")?;
    if !out.status.success() {
        return Err(anyhow!("ffprobe failed on {}", path.display()));
    }
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let fmt = &v["format"];

    let vs = streams.iter().find(|s| s["codec_type"] == "video");
    let as_ = streams.iter().find(|s| s["codec_type"] == "audio");

    let width = vs
        .and_then(|s| s["width"].as_u64())
        .unwrap_or(0) as u32;
    let height = vs
        .and_then(|s| s["height"].as_u64())
        .unwrap_or(0) as u32;

    let mut fps = 30.0;
    if let Some(rate_str) = vs
        .and_then(|s| s["avg_frame_rate"].as_str().or_else(|| s["r_frame_rate"].as_str()))
    {
        if let Some((num, den)) = rate_str.split_once('/') {
            if let (Ok(n), Ok(d)) = (num.parse::<f64>(), den.parse::<f64>()) {
                if d > 0.0 {
                    let val = n / d;
                    if (5.0..=120.0).contains(&val) {
                        fps = (val * 1000.0).round() / 1000.0;
                    }
                }
            }
        }
    }

    let parse_f64 = |val: &Value| -> Option<f64> {
        val.as_f64()
            .or_else(|| val.as_str().and_then(|s| s.parse::<f64>().ok()))
    };
    let mut duration = parse_f64(&fmt["duration"])
        .or_else(|| vs.and_then(|s| parse_f64(&s["duration"])))
        .unwrap_or(0.0);
    if duration <= 0.0 {
        duration = as_.and_then(|s| parse_f64(&s["duration"])).unwrap_or(0.0);
    }

    let size_bytes = fmt["size"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .or_else(|| fmt["size"].as_u64())
        .unwrap_or(0);

    Ok(MediaMeta {
        width,
        height,
        fps,
        duration,
        has_video: vs.is_some(),
        has_audio: as_.is_some(),
        size_bytes,
        codec_video: vs.and_then(|s| s["codec_name"].as_str().map(String::from)),
        codec_audio: as_.and_then(|s| s["codec_name"].as_str().map(String::from)),
    })
}

fn base_yt_dlp_args(cmd: &mut Command) {
    cmd.arg("--no-playlist")
        .arg("--remote-components")
        .arg("ejs:github")
        .arg("--ffmpeg-location")
        .arg(ffmpeg_bin())
        .arg("--retries")
        .arg("5")
        .arg("--fragment-retries")
        .arg("5")
        .arg("--extractor-retries")
        .arg("3");
    if let Some(jsr) = js_runtime_arg() {
        cmd.arg("--js-runtimes").arg(jsr);
    }
}

pub async fn probe_url(url: &str) -> Result<UrlProbeInfo> {
    let bin = ensure_yt_dlp_bin().await?;
    let url_owned = url.to_string();
    tokio::task::spawn_blocking(move || {
        let mut cmd = Command::new(&bin);
        base_yt_dlp_args(&mut cmd);
        cmd.args(["--dump-single-json", "--skip-download", "--no-warnings"])
            .arg(&url_owned);
        let out = cmd.output().context("Failed to run yt-dlp")?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(anyhow!("Could not inspect URL: {}", err.trim()));
        }
        let info: Value = serde_json::from_slice(&out.stdout)
            .context("Failed to parse yt-dlp metadata JSON")?;

        let mut tracks = Vec::new();
        let mut seen = HashSet::new();
        if let Some(formats) = info["formats"].as_array() {
            for f in formats {
                let acodec = f["acodec"].as_str().unwrap_or("none");
                if acodec == "none" {
                    continue;
                }
                if let Some(lang) = f["language"].as_str() {
                    if !lang.is_empty() && seen.insert(lang.to_string()) {
                        let note = f["format_note"].as_str().unwrap_or(lang);
                        tracks.push(AudioTrack {
                            code: lang.to_string(),
                            label: format!("{} ({})", lang.to_uppercase(), note),
                        });
                    }
                }
            }
        }

        Ok(UrlProbeInfo {
            title: info["title"].as_str().unwrap_or("Untitled Video").into(),
            duration: info["duration"].as_f64().unwrap_or(0.0),
            thumbnail: info["thumbnail"].as_str().unwrap_or("").into(),
            uploader: info["uploader"]
                .as_str()
                .or_else(|| info["channel"].as_str())
                .unwrap_or("")
                .into(),
            extractor: info["extractor_key"].as_str().unwrap_or("").into(),
            webpage_url: info["webpage_url"].as_str().unwrap_or(&url_owned).into(),
            audio_tracks: tracks,
        })
    })
    .await?
}

fn cleanup_partial(dir: &Path) {
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
            if matches!(ext, "part" | "ytdl" | "temp") {
                let _ = fs::remove_file(p);
            }
        }
    }
}

pub async fn download_url(
    url: &str,
    dest_dir: Option<PathBuf>,
    start_sec: Option<f64>,
    end_sec: Option<f64>,
    audio_lang: Option<&str>,
) -> Result<(PathBuf, String)> {
    let bin = ensure_yt_dlp_bin().await?;
    let out_dir = dest_dir.unwrap_or_else(downloads_dir);
    fs::create_dir_all(&out_dir)?;
    let url_owned = url.to_string();
    let audio_owned = audio_lang.map(|s| s.to_string());

    tokio::task::spawn_blocking(move || {
        let base_fmt = "bestvideo[height<=1080][vcodec^=avc1]+bestaudio[ext=m4a]/bestvideo[height<=1080][ext=mp4]+bestaudio[ext=m4a]/bestvideo[height<=1080]+bestaudio/best[height<=1080]/best";
        let fmt_sel = if let Some(ref lang) = audio_owned {
            if !lang.is_empty() && lang != "auto" {
                format!(
                    "bestvideo[height<=1080][vcodec^=avc1]+bestaudio[language={lang}]/bestvideo[height<=1080]+bestaudio[language={lang}]/{base_fmt}"
                )
            } else {
                base_fmt.to_string()
            }
        } else {
            base_fmt.to_string()
        };

        let out_tmpl = out_dir.join("source_%(id)s.%(ext)s");
        let attempts = vec![
            (fmt_sel, false),
            (
                "best[height<=1080]/bestvideo[height<=1080]+bestaudio/best".to_string(),
                true,
            ),
        ];

        let mut last_err = String::new();
        for (idx, (fmt, fallback_clients)) in attempts.into_iter().enumerate() {
            let mut cmd = Command::new(&bin);
            base_yt_dlp_args(&mut cmd);
            cmd.arg("-f")
                .arg(&fmt)
                .arg("--merge-output-format")
                .arg("mp4")
                .arg("--concurrent-fragments")
                .arg("4")
                .arg("--no-warnings")
                .arg("--print")
                .arg("after_move:filepath")
                .arg("--print")
                .arg("title")
                .arg("-o")
                .arg(&out_tmpl);
            if fallback_clients {
                cmd.arg("--extractor-args")
                    .arg("youtube:player_client=default,mweb,tv");
            }
            if let (Some(st), Some(en)) = (start_sec, end_sec) {
                if en > st {
                    cmd.arg("--download-sections")
                        .arg(format!("*{st:.2}-{en:.2}"))
                        .arg("--force-keyframes-at-cuts");
                }
            }
            cmd.arg(&url_owned);

            let out = cmd.output().context("Failed to execute yt-dlp")?;
            if out.status.success() {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let lines: Vec<&str> = stdout.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
                let mut title = String::from("Downloaded Video");
                let mut file_path: Option<PathBuf> = None;
                for line in &lines {
                    let p = PathBuf::from(line);
                    if p.is_file() {
                        file_path = Some(p);
                    } else if title == "Downloaded Video" {
                        title = line.to_string();
                    }
                }
                if file_path.is_none() {
                    // Fallback: newest file starting with source_
                    if let Ok(entries) = fs::read_dir(&out_dir) {
                        let mut cands: Vec<(std::time::SystemTime, PathBuf)> = entries
                            .flatten()
                            .filter(|e| {
                                let n = e.file_name().to_string_lossy().to_string();
                                n.starts_with("source_") && !n.ends_with(".part")
                            })
                            .filter_map(|e| {
                                let mt = e.metadata().ok()?.modified().ok()?;
                                Some((mt, e.path()))
                            })
                            .collect();
                        cands.sort_by(|a, b| b.0.cmp(&a.0));
                        file_path = cands.into_iter().next().map(|(_, p)| p);
                    }
                }
                if let Some(p) = file_path {
                    return Ok((p, title));
                }
                last_err = "yt-dlp finished but output file was not found.".into();
            } else {
                last_err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if idx == 0 {
                    cleanup_partial(&out_dir);
                }
            }
        }
        Err(anyhow!("yt-dlp download failed: {last_err}"))
    })
    .await?
}

pub fn ensure_builtin_assets() -> (PathBuf, PathBuf, PathBuf) {
    let dir = assets_dir();
    let _ = fs::create_dir_all(&dir);
    let lofi = dir.join("lofi_pulse.mp3");
    let ambient = dir.join("ambient_focus.mp3");
    let grid = dir.join("kinetic_grid.mp4");
    let ff = ffmpeg_bin();

    if !lofi.is_file() {
        let expr = "0.22*(sin(2*PI*220*t)+0.6*sin(2*PI*261.63*t)+0.5*sin(2*PI*329.63*t)+0.35*sin(2*PI*392*t))*(0.65+0.35*sin(2*PI*1.5*t))+0.14*sin(2*PI*110*t)*exp(-4*mod(t,0.5))";
        let _ = Command::new(&ff)
            .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg(format!("aevalsrc='{expr}':s=44100:d=16"))
            .args(["-af", "lowpass=f=1100,afade=t=in:st=0:d=0.6,afade=t=out:st=15.4:d=0.6,volume=0.8", "-c:a", "libmp3lame", "-b:a", "128k"])
            .arg(&lofi)
            .status();
    }
    if !ambient.is_file() {
        let expr = "0.18*(sin(2*PI*174.61*t)+0.7*sin(2*PI*220*t)+0.55*sin(2*PI*261.63*t))*(0.75+0.25*sin(2*PI*0.25*t))+0.08*sin(2*PI*349.23*t)*(0.5+0.5*sin(2*PI*0.5*t))";
        let _ = Command::new(&ff)
            .args(["-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg(format!("aevalsrc='{expr}':s=44100:d=16"))
            .args(["-af", "lowpass=f=850,afade=t=in:st=0:d=1.0,afade=t=out:st=15.0:d=1.0,volume=0.75", "-c:a", "libmp3lame", "-b:a", "128k"])
            .arg(&ambient)
            .status();
    }
    if !grid.is_file() {
        let _ = Command::new(&ff)
            .args([
                "-y", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
                "gradients=size=1080x960:rate=30:duration=10:speed=0.04:c0=0x09090b:c1=0x27272a:c2=0x3f3f46:c3=0x18181b:nb_colors=4:type=circular",
                "-vf", "drawgrid=width=90:height=90:thickness=1:color=white@0.10,eq=contrast=1.18",
                "-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p",
            ])
            .arg(&grid)
            .status();
    }
    (lofi, ambient, grid)
}

fn synth_speech_wav(work_dir: &Path, segments: &[&str]) -> Result<(PathBuf, Vec<(f64, f64)>)> {
    let sr: u32 = 22050;
    let pause = vec![0i16; (sr as f64 * 1.2) as usize];
    let lead = vec![0i16; (sr as f64 * 0.4) as usize];
    let mut full: Vec<i16> = lead.clone();
    let mut timeline = Vec::new();
    let mut cursor = lead.len() as f64 / sr as f64;
    let ff = ffmpeg_bin();

    for (idx, text) in segments.iter().enumerate() {
        let raw_wav = work_dir.join(format!("seg_{idx}.wav"));
        let mut ok = false;

        #[cfg(target_os = "macos")]
        {
            let aiff = work_dir.join(format!("seg_{idx}.aiff"));
            if Command::new("/usr/bin/say")
                .args(["-r", "184", "-o"])
                .arg(&aiff)
                .arg(text)
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
            {
                ok = Command::new(&ff)
                    .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
                    .arg(&aiff)
                    .args(["-ac", "1", "-ar", "22050", "-c:a", "pcm_s16le"])
                    .arg(&raw_wav)
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
            }
        }
        #[cfg(target_os = "windows")]
        {
            let ps_wav = work_dir.join(format!("seg_ps_{idx}.wav"));
            let safe_text = text.replace('\'', "''");
            let ps = format!(
                "Add-Type -AssemblyName System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Rate=1; $s.SetOutputToWaveFile('{}'); $s.Speak('{}'); $s.Dispose()",
                ps_wav.display(),
                safe_text
            );
            if Command::new("powershell")
                .args(["-NoProfile", "-Command", &ps])
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
            {
                ok = Command::new(&ff)
                    .args(["-y", "-hide_banner", "-loglevel", "error", "-i"])
                    .arg(&ps_wav)
                    .args(["-ac", "1", "-ar", "22050", "-c:a", "pcm_s16le"])
                    .arg(&raw_wav)
                    .status()
                    .map(|s| s.success())
                    .unwrap_or(false);
            }
        }

        let samples: Vec<i16> = if ok && raw_wav.is_file() {
            let reader = hound::WavReader::open(&raw_wav)?;
            reader.into_samples::<i16>().filter_map(Result::ok).collect()
        } else {
            let dur = (text.split_whitespace().count() as f64 * 0.34).max(7.0);
            let n = (sr as f64 * dur) as usize;
            (0..n)
                .map(|i| {
                    let t = i as f64 / sr as f64;
                    let sig = 0.25 * (2.0 * std::f64::consts::PI * 210.0 * t).sin()
                        * (0.5 + 0.5 * (2.0 * std::f64::consts::PI * 3.2 * t).sin());
                    (sig * 32000.0) as i16
                })
                .collect()
        };

        let dur = samples.len() as f64 / sr as f64;
        timeline.push((cursor, cursor + dur));
        full.extend_from_slice(&samples);
        cursor += dur;
        if idx + 1 < segments.len() {
            full.extend_from_slice(&pause);
            cursor += pause.len() as f64 / sr as f64;
        }
    }

    full.extend(vec![0i16; (sr as f64 * 0.6) as usize]);
    let out_wav = work_dir.join("demo_audio.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: sr,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&out_wav, spec)?;
    for s in full {
        writer.write_sample(s)?;
    }
    writer.finalize()?;
    Ok((out_wav, timeline))
}

pub fn generate_demo_video(dest_path: &Path) -> Result<PathBuf> {
    if let Some(parent) = dest_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let work_dir = dest_path.with_extension("demo_tmp");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir)?;

    let segments = [
        "Stop scrolling for three seconds, because here is the biggest mistake creators make when clipping podcasts. Ninety percent of people waste the first two seconds introducing the guest instead of dropping the boldest claim right away. If you open with a shocking number or a direct question, your viewer retention jumps almost immediately. Always cut the throat clearing, tighten every pause, and make your first line impossible to ignore.",
        "Why do some short videos hit one million views while nearly identical clips die at three hundred? The secret comes down to pacing and visual motion. Every time there is a dead air pause longer than half a second, viewers swipe away to the next video. When you automatically remove silence, add dynamic punch in zooms, and highlight each spoken word on screen, even a simple talking head clip feels fast, sharp, and addictive to watch.",
        "How much money are creators spending every year on cloud clipping subscriptions when your own laptop can do it for free? With FFmpeg, local Whisper transcription, and smart face tracking, you get unlimited vertical shorts, custom animated captions, and instant multi language subtitles with zero credits and zero watermarks. Take one long interview today, turn it into three killer clips, and test which hook wins the feed.",
    ];

    let result = (|| -> Result<PathBuf> {
        let (audio_wav, timeline) = synth_speech_wav(&work_dir, &segments)?;
        let reader = hound::WavReader::open(&audio_wav)?;
        let sr = reader.spec().sample_rate as usize;
        let samples: Vec<f32> = reader
            .into_samples::<i16>()
            .filter_map(Result::ok)
            .map(|s| s as f32 / 32768.0)
            .collect();

        let w: u32 = 1280;
        let h: u32 = 720;
        let fps: u32 = 24;
        let total_dur = samples.len() as f64 / sr as f64;
        let total_frames = (total_dur * fps as f64).ceil() as usize;
        let spf = (sr / fps as usize).max(1);

        let mut rms = Vec::with_capacity(total_frames);
        let mut max_r = 1e-4f32;
        for fi in 0..total_frames {
            let s = fi * spf;
            let e = (s + spf).min(samples.len());
            let val = if e > s {
                (samples[s..e].iter().map(|x| x * x).sum::<f32>() / (e - s) as f32).sqrt()
            } else {
                0.0
            };
            if val > max_r {
                max_r = val;
            }
            rms.push(val);
        }
        for v in &mut rms {
            *v = (*v / max_r).clamp(0.0, 1.0);
        }

        // Build clean monochrome studio base canvas
        let mut bg = RgbImage::from_pixel(w, h, Rgb([9, 9, 11]));
        for gx in (0..w).step_by(64) {
            for y in 0..h {
                bg.put_pixel(gx, y, Rgb([20, 20, 24]));
            }
        }
        for gy in (0..h).step_by(64) {
            for x in 0..w {
                bg.put_pixel(x, gy, Rgb([20, 20, 24]));
            }
        }

        let font = load_display_font();
        let chapters = [
            ("01", "The 3-Second Viral Hook Formula"),
            ("02", "Why Auto-Cutting Silence Doubles Retention"),
            ("03", "Build Your Free Local Creator Studio"),
        ];

        let mut child = Command::new(ffmpeg_bin())
            .args([
                "-y", "-hide_banner", "-loglevel", "error",
                "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "1280x720", "-r", "24", "-i", "-",
                "-i",
            ])
            .arg(&audio_wav)
            .args([
                "-shortest",
                "-c:v", "libx264", "-preset", "veryfast", "-crf", "22", "-pix_fmt", "yuv420p",
                "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart",
            ])
            .arg(dest_path)
            .stdin(Stdio::piped())
            .spawn()
            .context("Failed to spawn ffmpeg for demo generation")?;

        let mut stdin = child.stdin.take().ok_or_else(|| anyhow!("No ffmpeg stdin"))?;
        for fi in 0..total_frames {
            let t = fi as f64 / fps as f64;
            let energy = rms[fi];
            let mut seg_idx = 0usize;
            for (idx, (st, _)) in timeline.iter().enumerate() {
                if t >= st - 0.5 {
                    seg_idx = idx;
                }
            }
            let (chap_num, chap_title) = chapters[seg_idx.min(2)];
            let targets = [380.0f64, 640.0, 900.0];
            let speaker_x = if seg_idx == 0 {
                targets[0]
            } else {
                let st = timeline[seg_idx].0;
                let a = ((t - (st - 0.8)) / 1.2).clamp(0.0, 1.0);
                targets[seg_idx - 1] + (targets[seg_idx] - targets[seg_idx - 1]) * a
            };

            let mut frame = bg.clone();
            let mut rgba = image::DynamicImage::ImageRgb8(frame).to_rgba8();

            // Minimal top studio header bar
            draw_filled_rounded_rect(&mut rgba, 40, 30, 180, 40, 20, [24, 24, 27, 255]);
            draw_text_left(&mut rgba, 58, 40, &format!("DEMO  •  {chap_num}"), &font, 17.0, [244, 244, 245, 255]);
            draw_text_left(&mut rgba, 248, 37, chap_title, &font, 24.0, [250, 250, 250, 255]);

            // Monochrome speaker card moving across frame (exercises smart face/motion tracking)
            let cx = speaker_x as i32;
            let cy = 340i32;
            let cw = 320i32;
            let ch = 360i32;
            draw_filled_rounded_rect(&mut rgba, cx - cw / 2 - 2, cy - ch / 2 - 2, cw + 4, ch + 4, 28, [63, 63, 70, 255]);
            draw_filled_rounded_rect(&mut rgba, cx - cw / 2, cy - ch / 2, cw, ch, 26, [20, 20, 24, 255]);

            // Shoulders & head (warm skin tone so YCbCr tracker locks onto it directly!)
            draw_filled_rounded_rect(&mut rgba, cx - 96, cy + 28, 192, 118, 52, [63, 63, 70, 255]);
            let pulse = (8.0 * energy) as i32;
            draw_filled_rounded_rect(&mut rgba, cx - 58 - pulse, cy - 118 - pulse, 116 + pulse * 2, 116 + pulse * 2, 58 + pulse, [224, 172, 138, 255]);
            // Minimal eyes
            draw_filled_rounded_rect(&mut rgba, cx - 26, cy - 72, 12, 14, 6, [18, 18, 22, 255]);
            draw_filled_rounded_rect(&mut rgba, cx + 14, cy - 72, 12, 14, 6, [18, 18, 22, 255]);
            // Animated speech mouth
            let mh = (6.0 + 18.0 * energy) as i32;
            draw_filled_rounded_rect(&mut rgba, cx - 18, cy - 38, 36, mh, 6, [110, 44, 48, 255]);

            draw_filled_rounded_rect(&mut rgba, cx - 80, cy + 126, 160, 34, 17, [9, 9, 11, 255]);
            draw_text_left(&mut rgba, cx - 54, cy + 134, "ALEX  HOST", &font, 15.0, [212, 212, 216, 255]);

            // Crisp monochrome waveform bars
            let bars = 36i32;
            let bw = 14i32;
            let gap = 10i32;
            let sx = (w as i32 - (bars * (bw + gap) - gap)) / 2;
            let by = 626i32;
            for bi in 0..bars {
                let mod_v = 0.55 + 0.45 * (t * 8.5 + bi as f64 * 0.45).sin();
                let bh = (8.0 + 68.0 * energy as f64 * mod_v) as i32;
                let col = if energy > 0.14 { [244, 244, 245, 255] } else { [63, 63, 70, 255] };
                draw_filled_rounded_rect(&mut rgba, sx + bi * (bw + gap), by - bh / 2, bw, bh, 4, col);
            }

            frame = image::DynamicImage::ImageRgba8(rgba).to_rgb8();
            stdin.write_all(frame.as_raw())?;
        }
        drop(stdin);
        let status = child.wait()?;
        if !status.success() {
            return Err(anyhow!("ffmpeg demo encoding exited with status {status}"));
        }
        Ok(dest_path.to_path_buf())
    })();

    let _ = fs::remove_dir_all(&work_dir);
    result
}
