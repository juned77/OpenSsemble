use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::bins::ffmpeg_bin;

const SAMPLE_W: usize = 320;
const SAMPLE_H: usize = 180;

fn smooth_and_thin(samples: &[(f64, f64)], max_kfs: usize, deadband: f64) -> Vec<(f64, f64)> {
    if samples.is_empty() {
        return vec![(0.0, 0.5)];
    }
    if samples.len() == 1 {
        return vec![(round3(samples[0].0), round4(samples[0].1.clamp(0.08, 0.92)))];
    }

    let alpha = 0.28;
    let mut fwd = Vec::with_capacity(samples.len());
    fwd.push(samples[0].1);
    for (_, v) in &samples[1..] {
        let prev = *fwd.last().unwrap();
        fwd.push(alpha * v + (1.0 - alpha) * prev);
    }

    let mut bwd = vec![0.0; fwd.len()];
    *bwd.last_mut().unwrap() = *fwd.last().unwrap();
    for i in (0..fwd.len() - 1).rev() {
        bwd[i] = alpha * fwd[i] + (1.0 - alpha) * bwd[i + 1];
    }

    let smoothed: Vec<(f64, f64)> = samples
        .iter()
        .zip(bwd.iter())
        .map(|((t, _), v)| (*t, v.clamp(0.08, 0.92)))
        .collect();

    let mut kept = vec![smoothed[0]];
    for &(t, v) in &smoothed[1..smoothed.len() - 1] {
        if (v - kept.last().unwrap().1).abs() >= deadband {
            kept.push((t, v));
        }
    }
    kept.push(*smoothed.last().unwrap());

    if kept.len() > max_kfs {
        let mut thinned = Vec::with_capacity(max_kfs);
        for i in 0..max_kfs {
            let idx = (i * (kept.len() - 1)) / (max_kfs - 1);
            thinned.push(kept[idx]);
        }
        kept = thinned;
    }

    kept.into_iter().map(|(t, v)| (round3(t), round4(v))).collect()
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
fn round4(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

fn is_skin_rgb(r: u8, g: u8, b: u8) -> bool {
    let rf = r as f32;
    let gf = g as f32;
    let bf = b as f32;
    let y = 0.299 * rf + 0.587 * gf + 0.114 * bf;
    if y < 45.0 {
        return false;
    }
    let cb = 128.0 - 0.168736 * rf - 0.331264 * gf + 0.5 * bf;
    let cr = 128.0 + 0.5 * rf - 0.418688 * gf - 0.081312 * bf;
    (77.0..=127.0).contains(&cb) && (133.0..=175.0).contains(&cr)
}

fn pipe_rgb_frames(video_path: &Path, start: f64, duration: f64, fps: u32) -> Vec<Vec<u8>> {
    let mut cmd = Command::new(ffmpeg_bin());
    cmd.args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{start:.3}")]);
    if duration > 0.1 {
        cmd.args(["-t", &format!("{duration:.3}")]);
    }
    cmd.arg("-i")
        .arg(video_path)
        .args([
            "-vf",
            &format!("fps={fps},scale={SAMPLE_W}:{SAMPLE_H}"),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let Ok(mut child) = cmd.spawn() else {
        return Vec::new();
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.wait();
        return Vec::new();
    };

    let frame_bytes = SAMPLE_W * SAMPLE_H * 3;
    let mut frames = Vec::new();
    loop {
        let mut buf = vec![0u8; frame_bytes];
        match stdout.read_exact(&mut buf) {
            Ok(()) => frames.push(buf),
            Err(_) => break,
        }
        if frames.len() >= 240 {
            break;
        }
    }
    let _ = child.wait();
    frames
}

/// Pure Rust speaker tracker combining YCbCr skin-tone saliency + motion energy centroid.
pub fn compute_face_track(video_path: &Path, start: f64, duration: f64) -> Vec<(f64, f64)> {
    let fps = 2u32;
    let frames = pipe_rgb_frames(video_path, start, duration, fps);
    if frames.is_empty() {
        return vec![(0.0, 0.5)];
    }

    let roi_h = (SAMPLE_H * 78) / 100;
    let mut samples = Vec::with_capacity(frames.len());
    let mut last_cx = 0.5f64;
    let mut prev_gray: Option<Vec<u8>> = None;

    for (fi, frame) in frames.iter().enumerate() {
        let t_rel = fi as f64 / fps as f64;
        let mut gray = vec![0u8; SAMPLE_W * SAMPLE_H];
        let mut skin_wsum = 0.0f64;
        let mut skin_xsum = 0.0f64;
        let mut mot_wsum = 0.0f64;
        let mut mot_xsum = 0.0f64;

        for y in 0..roi_h {
            let row = y * SAMPLE_W;
            for x in 0..SAMPLE_W {
                let idx = (row + x) * 3;
                let r = frame[idx];
                let g = frame[idx + 1];
                let b = frame[idx + 2];
                let lum = ((r as u32 * 77 + g as u32 * 150 + b as u32 * 29) >> 8) as u8;
                gray[row + x] = lum;

                if is_skin_rgb(r, g, b) {
                    skin_wsum += 1.0;
                    skin_xsum += x as f64;
                }
                if let Some(ref pg) = prev_gray {
                    let diff = (lum as i32 - pg[row + x] as i32).abs();
                    if diff > 20 {
                        let w = diff as f64;
                        mot_wsum += w;
                        mot_xsum += x as f64 * w;
                    }
                }
            }
        }

        let skin_cx = if skin_wsum > 180.0 {
            Some((skin_xsum / skin_wsum) / SAMPLE_W as f64)
        } else {
            None
        };
        let mot_cx = if mot_wsum > 3000.0 {
            Some((mot_xsum / mot_wsum) / SAMPLE_W as f64)
        } else {
            None
        };

        last_cx = match (skin_cx, mot_cx) {
            (Some(s), Some(m)) => 0.68 * s + 0.32 * m,
            (Some(s), None) => s,
            (None, Some(m)) => 0.62 * m + 0.38 * last_cx,
            (None, None) => last_cx,
        };
        samples.push((t_rel, last_cx));
        prev_gray = Some(gray);
    }

    smooth_and_thin(&samples, 24, 0.032)
}

/// Fast motion-energy centroid tracker for sports & action clips.
pub fn compute_action_track(video_path: &Path, start: f64, duration: f64) -> Vec<(f64, f64)> {
    let fps = 4u32;
    let frames = pipe_rgb_frames(video_path, start, duration, fps);
    if frames.is_empty() {
        return vec![(0.0, 0.5)];
    }

    let mut samples = Vec::with_capacity(frames.len());
    let mut prev_gray: Option<Vec<u8>> = None;
    let mut last_cx = 0.5f64;

    for (fi, frame) in frames.iter().enumerate() {
        let t_rel = fi as f64 / fps as f64;
        let mut gray = vec![0u8; SAMPLE_W * SAMPLE_H];
        let mut mot_w = 0.0f64;
        let mut mot_x = 0.0f64;

        for y in 0..SAMPLE_H {
            let row = y * SAMPLE_W;
            for x in 0..SAMPLE_W {
                let idx = (row + x) * 3;
                let lum = ((frame[idx] as u32 * 77 + frame[idx + 1] as u32 * 150 + frame[idx + 2] as u32 * 29) >> 8) as u8;
                gray[row + x] = lum;
                if let Some(ref pg) = prev_gray {
                    let diff = (lum as i32 - pg[row + x] as i32).abs();
                    if diff > 22 {
                        let w = diff as f64;
                        mot_w += w;
                        mot_x += x as f64 * w;
                    }
                }
            }
        }
        if mot_w > 2500.0 {
            last_cx = (mot_x / mot_w) / SAMPLE_W as f64;
        }
        samples.push((t_rel, last_cx));
        prev_gray = Some(gray);
    }

    smooth_and_thin(&samples, 26, 0.028)
}

/// Detect which corner holds a streamer's webcam by skin-tone presence.
pub fn detect_facecam_box(
    video_path: &Path,
    src_w: u32,
    src_h: u32,
    duration: f64,
    preferred_corner: &str,
) -> (u32, u32, u32, u32) {
    let cw = (((src_w as f64 * 0.28) / 2.0).round() as u32 * 2).max(64);
    let ch = (((src_h as f64 * 0.34) / 2.0).round() as u32 * 2).max(64);

    let corners = [
        ("top_left", (0, 0, cw, ch)),
        ("top_right", (src_w.saturating_sub(cw), 0, cw, ch)),
        ("bottom_left", (0, src_h.saturating_sub(ch), cw, ch)),
        ("bottom_right", (src_w.saturating_sub(cw), src_h.saturating_sub(ch), cw, ch)),
    ];
    for (name, rect) in corners {
        if preferred_corner == name {
            return rect;
        }
    }

    let frames = pipe_rgb_frames(video_path, 0.0, duration.min(12.0), 1);
    if frames.is_empty() {
        return corners[1].1;
    }

    let mut scores = [0u64; 4];
    for frame in &frames {
        for y in 0..SAMPLE_H {
            for x in 0..SAMPLE_W {
                let idx = (y * SAMPLE_W + x) * 3;
                if is_skin_rgb(frame[idx], frame[idx + 1], frame[idx + 2]) {
                    let q = match (y >= SAMPLE_H / 2, x >= SAMPLE_W / 2) {
                        (false, false) => 0,
                        (false, true) => 1,
                        (true, false) => 2,
                        (true, true) => 3,
                    };
                    scores[q] += 1;
                }
            }
        }
    }
    let best = scores
        .iter()
        .enumerate()
        .max_by_key(|(_, s)| *s)
        .map(|(i, _)| i)
        .unwrap_or(1);
    corners[best].1
}

/// Converts normalized [(t_rel, cx_norm)] keyframes into a flat piecewise-linear FFmpeg crop x expr.
pub fn keyframes_to_ffmpeg_x_expr(keyframes: &[(f64, f64)], scaled_w: u32, crop_w: u32) -> String {
    let max_x = scaled_w.saturating_sub(crop_w) as f64;
    if max_x <= 0.0 {
        return "0".into();
    }
    if keyframes.is_empty() {
        return format!("{:.0}", max_x / 2.0);
    }

    let pts: Vec<(f64, f64)> = keyframes
        .iter()
        .map(|&(t, cx)| (t, (cx * scaled_w as f64 - crop_w as f64 / 2.0).clamp(0.0, max_x)))
        .collect();

    if pts.len() == 1 {
        return format!("{:.1}", pts[0].1);
    }

    let mut terms = Vec::new();
    if pts[0].0 > 0.01 {
        terms.push(format!("lt(t,{:.3})*{:.1}", pts[0].0, pts[0].1));
    }
    for i in 0..pts.len() - 1 {
        let (t0, x0) = pts[i];
        let (t1, x1) = pts[i + 1];
        if t1 <= t0 + 1e-4 {
            continue;
        }
        let slope = (x1 - x0) / (t1 - t0);
        if slope.abs() < 0.01 {
            terms.push(format!("gte(t,{t0:.3})*lt(t,{t1:.3})*{x0:.1}"));
        } else {
            terms.push(format!("gte(t,{t0:.3})*lt(t,{t1:.3})*({x0:.1}+({slope:.2})*(t-{t0:.3}))"));
        }
    }
    let last = pts.last().unwrap();
    terms.push(format!("gte(t,{:.3})*{:.1}", last.0, last.1));
    format!("clip({},{},{:.0})", terms.join("+"), 0, max_x)
}
