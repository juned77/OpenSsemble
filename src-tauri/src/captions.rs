use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use anyhow::Result;
use image::{Rgba, RgbaImage};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::models::{ClipStyleConfig, WordItem};

static FONT_CACHE: OnceLock<FontArc> = OnceLock::new();

pub fn load_display_font() -> FontArc {
    FONT_CACHE
        .get_or_init(|| {
            let bytes = include_bytes!("../resources/fonts/Montserrat-ExtraBold.ttf");
            FontArc::try_from_slice(bytes).expect("embedded Montserrat-ExtraBold.ttf must be valid")
        })
        .clone()
}

fn hex_to_rgb(hex: &str, fallback: [u8; 3]) -> [u8; 3] {
    let s = hex.trim().trim_start_matches('#');
    let full = if s.len() == 3 {
        s.chars().flat_map(|c| [c, c]).collect::<String>()
    } else {
        s.to_string()
    };
    if full.len() != 6 {
        return fallback;
    }
    let r = u8::from_str_radix(&full[0..2], 16).unwrap_or(fallback[0]);
    let g = u8::from_str_radix(&full[2..4], 16).unwrap_or(fallback[1]);
    let b = u8::from_str_radix(&full[4..6], 16).unwrap_or(fallback[2]);
    [r, g, b]
}

fn contrast_ink(rgb: [u8; 3]) -> [u8; 4] {
    let lum = 0.299 * rgb[0] as f32 + 0.587 * rgb[1] as f32 + 0.114 * rgb[2] as f32;
    if lum > 145.0 {
        [9, 9, 11, 255]
    } else {
        [250, 250, 250, 255]
    }
}

fn strip_astral(text: &str) -> String {
    text.chars()
        .filter(|&c| (c as u32) <= 0xFFFF && !(0x2600..=0x27BF).contains(&(c as u32)))
        .collect()
}

fn pick_keyword_badge(chunk: &[WordItem]) -> Option<&'static str> {
    let map: &[(&[&str], &str)] = &[
        (&["money", "dollar", "dollars", "cash", "revenue", "price", "spending", "paid", "cost", "free"], "MONEY"),
        (&["viral", "fire", "killer", "views", "million", "addictive"], "VIRAL"),
        (&["growth", "grow", "jump", "jumps", "fast", "scale", "boost"], "GROWTH"),
        (&["secret", "formula", "hack", "tip", "idea", "truth", "strategy"], "INSIGHT"),
        (&["mistake", "mistakes", "wrong", "stop", "warning", "never", "waste"], "ALERT"),
        (&["second", "seconds", "time", "pause", "hour", "minute", "quick"], "TIMING"),
        (&["win", "wins", "best", "top", "number", "percent"], "KEY STAT"),
        (&["ffmpeg", "whisper", "local", "tool", "tools", "laptop", "rust"], "LOCAL"),
    ];
    for w in chunk {
        let tok: String = w
            .display_word
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .collect::<String>()
            .to_lowercase();
        for (kws, label) in map {
            if kws.iter().any(|k| *k == tok) {
                return Some(label);
            }
        }
    }
    None
}

pub fn group_words_into_chunks(words: &[WordItem], words_per_line: usize) -> Vec<Vec<WordItem>> {
    let active: Vec<WordItem> = words
        .iter()
        .filter(|w| !w.deleted && !w.display_word.trim().is_empty())
        .cloned()
        .collect();
    if active.is_empty() {
        return Vec::new();
    }
    let max_w = words_per_line.clamp(1, 6);
    let mut chunks = Vec::new();
    let mut cur = Vec::new();
    for (i, w) in active.iter().enumerate() {
        cur.push(w.clone());
        let next_gap = if i + 1 < active.len() {
            active[i + 1].start - w.end
        } else {
            9.9
        };
        let t = w.display_word.trim_end_matches(|c| c == '"' || c == '\'' || c == ')');
        let punct = t.ends_with('.') || t.ends_with('!') || t.ends_with('?');
        let soft = (t.ends_with(',') || t.ends_with(';') || t.ends_with(':'))
            && cur.len() >= max_w.saturating_sub(1).max(2);
        if cur.len() >= max_w || punct || soft || next_gap >= 0.48 {
            chunks.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }
    chunks
}

fn format_ts_srt(sec: f64) -> String {
    let s = sec.max(0.0);
    let total_ms = (s * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let h = total_s / 3600;
    let m = (total_s % 3600) / 60;
    let sec_r = total_s % 60;
    format!("{h:02}:{m:02}:{sec_r:02},{ms:03}")
}

pub fn export_srt(chunks: &[Vec<WordItem>], out_path: &Path) -> Result<()> {
    let mut parts = Vec::new();
    for (i, ch) in chunks.iter().enumerate() {
        let st = ch[0].start;
        let en = ch.last().map(|w| w.end).unwrap_or(st + 0.2).max(st + 0.2);
        let txt = ch
            .iter()
            .map(|w| w.display_word.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        parts.push(format!("{}\n{} --> {}\n{}\n", i + 1, format_ts_srt(st), format_ts_srt(en), txt.trim()));
    }
    fs::write(out_path, parts.join("\n"))?;
    Ok(())
}

pub fn export_vtt(chunks: &[Vec<WordItem>], out_path: &Path) -> Result<()> {
    let mut parts = vec!["WEBVTT\n".to_string()];
    for ch in chunks {
        let st = ch[0].start;
        let en = ch.last().map(|w| w.end).unwrap_or(st + 0.2).max(st + 0.2);
        let txt = ch
            .iter()
            .map(|w| w.display_word.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        parts.push(format!(
            "{} --> {}\n{}\n",
            format_ts_srt(st).replace(',', "."),
            format_ts_srt(en).replace(',', "."),
            txt.trim()
        ));
    }
    fs::write(out_path, parts.join("\n"))?;
    Ok(())
}

#[inline]
fn blend_pixel(img: &mut RgbaImage, x: i32, y: i32, color: [u8; 4]) {
    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 || color[3] == 0 {
        return;
    }
    let p = img.get_pixel_mut(x as u32, y as u32);
    let sa = color[3] as f32 / 255.0;
    let da = p[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0001 {
        return;
    }
    for c in 0..3 {
        let src = color[c] as f32 / 255.0;
        let dst = p[c] as f32 / 255.0;
        p[c] = (((src * sa + dst * da * (1.0 - sa)) / out_a) * 255.0).clamp(0.0, 255.0) as u8;
    }
    p[3] = (out_a * 255.0).clamp(0.0, 255.0) as u8;
}

pub fn draw_filled_rounded_rect(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    radius: i32,
    color: [u8; 4],
) {
    if w <= 0 || h <= 0 {
        return;
    }
    let r = radius.min(w / 2).min(h / 2).max(0) as f32;
    let cx = x as f32 + w as f32 / 2.0;
    let cy = y as f32 + h as f32 / 2.0;
    let hw = w as f32 / 2.0;
    let hh = h as f32 / 2.0;
    for py in (y - 1)..=(y + h + 1) {
        for px in (x - 1)..=(x + w + 1) {
            let qx = (px as f32 + 0.5 - cx).abs() - hw + r;
            let qy = (py as f32 + 0.5 - cy).abs() - hh + r;
            let dist = (qx.max(0.0).hypot(qy.max(0.0))) + qx.max(qy).min(0.0) - r;
            if dist < 1.0 {
                let cov = (0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.01 {
                    let a = (color[3] as f32 * cov) as u8;
                    blend_pixel(img, px, py, [color[0], color[1], color[2], a]);
                }
            }
        }
    }
}

pub fn measure_text_width(text: &str, font: &FontArc, px_size: f32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(px_size));
    let mut w = 0.0f32;
    let mut prev = None;
    for ch in text.chars() {
        let g = scaled.glyph_id(ch);
        if let Some(p) = prev {
            w += scaled.kern(p, g);
        }
        w += scaled.h_advance(g);
        prev = Some(g);
    }
    w
}

pub fn draw_text_left(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    text: &str,
    font: &FontArc,
    px_size: f32,
    color: [u8; 4],
) {
    let scaled = font.as_scaled(PxScale::from(px_size));
    let ascent = scaled.ascent();
    let mut pen_x = x as f32;
    let baseline = y as f32 + ascent;
    let mut prev = None;
    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(p) = prev {
            pen_x += scaled.kern(p, gid);
        }
        let glyph = gid.with_scale_and_position(PxScale::from(px_size), ab_glyph::point(pen_x, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                if cov > 0.01 {
                    let a = (color[3] as f32 * cov) as u8;
                    blend_pixel(
                        img,
                        bounds.min.x as i32 + gx as i32,
                        bounds.min.y as i32 + gy as i32,
                        [color[0], color[1], color[2], a],
                    );
                }
            });
        }
        pen_x += scaled.h_advance(gid);
        prev = Some(gid);
    }
}

fn draw_text_stroked(
    img: &mut RgbaImage,
    x: i32,
    y: i32,
    text: &str,
    font: &FontArc,
    px_size: f32,
    fill: [u8; 4],
    stroke: [u8; 4],
    stroke_px: i32,
    shadow: bool,
) {
    if shadow {
        draw_text_left(img, x + 4, y + 5, text, font, px_size, [0, 0, 0, 155]);
    }
    if stroke_px > 0 {
        // Fast circular ring outline
        let r2 = stroke_px * stroke_px;
        let step = if stroke_px >= 6 { 2 } else { 1 };
        let mut dy = -stroke_px;
        while dy <= stroke_px {
            let mut dx = -stroke_px;
            while dx <= stroke_px {
                if (dx != 0 || dy != 0) && (dx * dx + dy * dy <= r2) {
                    draw_text_left(img, x + dx, y + dy, text, font, px_size, stroke);
                }
                dx += step;
            }
            dy += step;
        }
    }
    draw_text_left(img, x, y, text, font, px_size, fill);
}

fn wrap_lines(text: &str, font: &FontArc, px_size: f32, max_w: f32) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut cur = words[0].to_string();
    for w in &words[1..] {
        let test = format!("{cur} {w}");
        if measure_text_width(&test, font, px_size) <= max_w {
            cur = test;
        } else {
            lines.push(cur);
            cur = (*w).to_string();
        }
    }
    lines.push(cur);
    lines
}

fn draw_hook_banner(
    canvas: &mut RgbaImage,
    hook_text: &str,
    out_w: u32,
    out_h: u32,
    highlight_rgb: [u8; 3],
    font: &FontArc,
) {
    let clean = strip_astral(hook_text).trim().to_uppercase();
    if clean.is_empty() {
        return;
    }
    let px = ((out_w as f32 * 0.042).clamp(28.0, 50.0)) as f32;
    let lines: Vec<String> = wrap_lines(&clean, font, px, out_w as f32 * 0.78)
        .into_iter()
        .take(3)
        .collect();
    let lh = (px * 1.24) as i32;
    let max_lw = lines
        .iter()
        .map(|l| measure_text_width(l, font, px))
        .fold(0.0f32, f32::max) as i32;
    let pad_x = 34;
    let pad_y = 20;
    let box_w = (max_lw + pad_x * 2).min((out_w as f32 * 0.88) as i32);
    let box_h = lines.len() as i32 * lh + pad_y * 2;
    let bx0 = (out_w as i32 - box_w) / 2;
    let by0 = (out_h as f32 * if out_h > out_w { 0.085 } else { 0.06 }) as i32;

    draw_filled_rounded_rect(canvas, bx0 + 3, by0 + 6, box_w, box_h, 20, [0, 0, 0, 120]);
    draw_filled_rounded_rect(canvas, bx0 - 2, by0 - 2, box_w + 4, box_h + 4, 22, [highlight_rgb[0], highlight_rgb[1], highlight_rgb[2], 255]);
    draw_filled_rounded_rect(canvas, bx0, by0, box_w, box_h, 20, [250, 250, 252, 246]);
    draw_filled_rounded_rect(canvas, bx0 + 12, by0 + 16, 8, box_h - 32, 4, [highlight_rgb[0], highlight_rgb[1], highlight_rgb[2], 255]);

    let mut ty = by0 + pad_y;
    for ln in &lines {
        let lw = measure_text_width(ln, font, px) as i32;
        let tx = (out_w as i32 - lw) / 2 + 4;
        draw_text_left(canvas, tx, ty, ln, font, px, [12, 12, 16, 255]);
        ty += lh;
    }
}

fn draw_cta_badge(
    canvas: &mut RgbaImage,
    cta_text: &str,
    out_w: u32,
    out_h: u32,
    highlight_rgb: [u8; 3],
    font: &FontArc,
) {
    let clean = strip_astral(cta_text).trim().to_uppercase();
    if clean.is_empty() {
        return;
    }
    let px = (out_w as f32 * 0.028).clamp(20.0, 30.0);
    let tw = measure_text_width(&clean, font, px) as i32;
    let pad_x = 26;
    let pad_y = 12;
    let bw = tw + pad_x * 2;
    let bh = (px as i32) + pad_y * 2;
    let bx0 = (out_w as i32 - bw) / 2;
    let by0 = (out_h as f32 * if out_h > out_w { 0.895 } else { 0.885 }) as i32;
    draw_filled_rounded_rect(canvas, bx0 + 2, by0 + 4, bw, bh, bh / 2, [0, 0, 0, 120]);
    draw_filled_rounded_rect(canvas, bx0, by0, bw, bh, bh / 2, [highlight_rgb[0], highlight_rgb[1], highlight_rgb[2], 242]);
    draw_text_left(canvas, bx0 + pad_x, by0 + pad_y - 2, &clean, font, px, contrast_ink(highlight_rgb));
}

fn draw_end_screen(
    canvas: &mut RgbaImage,
    end_text: &str,
    out_w: u32,
    out_h: u32,
    highlight_rgb: [u8; 3],
    font: &FontArc,
) {
    let clean = strip_astral(end_text).trim().to_uppercase();
    if clean.is_empty() {
        return;
    }
    for p in canvas.pixels_mut() {
        *p = Rgba([9, 9, 11, 200]);
    }
    let px = (out_w as f32 * 0.056).clamp(38.0, 68.0);
    let lines: Vec<String> = wrap_lines(&clean, font, px, out_w as f32 * 0.82)
        .into_iter()
        .take(3)
        .collect();
    let lh = (px * 1.28) as i32;
    let total_h = lines.len() as i32 * lh;
    let mut ty = (out_h as i32 - total_h) / 2;
    for ln in &lines {
        let lw = measure_text_width(ln, font, px) as i32;
        draw_text_stroked(
            canvas,
            (out_w as i32 - lw) / 2,
            ty,
            ln,
            font,
            px,
            [highlight_rgb[0], highlight_rgb[1], highlight_rgb[2], 255],
            [0, 0, 0, 230],
            4,
            true,
        );
        ty += lh;
    }
}

fn draw_caption_chunk(
    canvas: &mut RgbaImage,
    chunk: &[WordItem],
    active_idx: usize,
    out_w: u32,
    out_h: u32,
    style: &ClipStyleConfig,
    font: &FontArc,
) {
    let tpl = style.template.as_str();
    let primary_rgb = hex_to_rgb(&style.primary_color, [255, 255, 255]);
    let mut highlight_rgb = hex_to_rgb(&style.highlight_color, [255, 230, 0]);
    if tpl == "mrbeast" && style.highlight_color.eq_ignore_ascii_case("#FFE600") {
        highlight_rgb = [0, 240, 255];
    }

    let is_vertical = out_h > out_w;
    let mut base_px = (if is_vertical { 72.0 } else { 54.0 }) * style.font_scale as f32;
    base_px *= match tpl {
        "hormozi" => 1.08,
        "minimal" => 0.78,
        "letterbox" | "box" => 0.86,
        _ => 1.0,
    };

    let uppercase = matches!(tpl, "hormozi" | "mrbeast" | "neon" | "box");
    let tokens: Vec<String> = chunk
        .iter()
        .map(|w| {
            let s = strip_astral(&w.display_word);
            let s = if uppercase { s.to_uppercase() } else { s };
            if s.trim().is_empty() { "...".into() } else { s }
        })
        .collect();

    let space_w = (base_px * 0.30).max(12.0);
    let max_row_w = out_w as f32 * 0.88;
    let stroke_px: i32 = match tpl {
        "hormozi" | "mrbeast" => 6,
        "karaoke" | "neon" => 4,
        "minimal" => 2,
        _ => 2,
    };

    // Row wrapping
    let mut rows: Vec<Vec<(usize, String, f32, f32)>> = Vec::new();
    let mut cur_row = Vec::new();
    let mut cur_w = 0.0f32;
    for (i, tok) in tokens.iter().enumerate() {
        let px = if i == active_idx && matches!(tpl, "hormozi" | "mrbeast") {
            base_px * 1.11
        } else {
            base_px
        };
        let tw = measure_text_width(tok, font, px);
        let add_w = if cur_row.is_empty() { tw } else { space_w + tw };
        if !cur_row.is_empty() && cur_w + add_w > max_row_w {
            rows.push(std::mem::take(&mut cur_row));
            cur_row.push((i, tok.clone(), tw, px));
            cur_w = tw;
        } else {
            cur_row.push((i, tok.clone(), tw, px));
            cur_w += add_w;
        }
    }
    if !cur_row.is_empty() {
        rows.push(cur_row);
    }

    let line_h = (base_px * 1.24) as i32;
    let total_h = rows.len() as i32 * line_h;
    let mut anchor_y = match style.caption_position.as_str() {
        "top" => (out_h as f32 * if is_vertical { 0.20 } else { 0.14 }) as i32,
        "center" => (out_h as i32 - total_h) / 2,
        _ => (out_h as f32 * if is_vertical { 0.71 } else { 0.76 }) as i32 - total_h / 2,
    };
    anchor_y = anchor_y.clamp((out_h as f32 * 0.08) as i32, out_h as i32 - total_h - (out_h as f32 * 0.09) as i32);

    // Optional clean monochrome/accent keyword badge (replaces tofu-prone emoji fonts!)
    if style.ai_emojis {
        if let Some(badge) = pick_keyword_badge(chunk) {
            let bp = 21.0f32;
            let btw = measure_text_width(badge, font, bp) as i32;
            let bw = btw + 30;
            let bh = 36;
            let bx0 = (out_w as i32 - bw) / 2;
            let by0 = (anchor_y - bh - 18).max(24);
            draw_filled_rounded_rect(canvas, bx0 + 2, by0 + 4, bw, bh, bh / 2, [0, 0, 0, 120]);
            draw_filled_rounded_rect(canvas, bx0, by0, bw, bh, bh / 2, [highlight_rgb[0], highlight_rgb[1], highlight_rgb[2], 235]);
            draw_text_left(canvas, bx0 + 15, by0 + 7, badge, font, bp, contrast_ink(highlight_rgb));
        }
    }

    // Letterbox backdrop bar
    if tpl == "letterbox" {
        let max_rw = rows
            .iter()
            .map(|r| {
                r.iter().map(|it| it.2).sum::<f32>() + space_w * r.len().saturating_sub(1) as f32
            })
            .fold(0.0f32, f32::max) as i32;
        let bx0 = ((out_w as i32 - max_rw) / 2 - 36).max(24);
        let bw = (max_rw + 72).min(out_w as i32 - 48);
        draw_filled_rounded_rect(canvas, bx0, anchor_y - 18, bw, total_h + 36, 20, [10, 10, 14, 215]);
    }

    let mut y_cursor = anchor_y;
    for row in &rows {
        let row_w: f32 = row.iter().map(|it| it.2).sum::<f32>() + space_w * row.len().saturating_sub(1) as f32;
        let mut x_cursor = (out_w as f32 - row_w) / 2.0;

        for (w_idx, tok, tw, px) in row {
            let is_act = *w_idx == active_idx;
            let is_spoken = *w_idx <= active_idx;
            let wy = y_cursor + (line_h - *px as i32) / 2;

            if tpl == "box" && is_act {
                let pad_x = 14;
                let pad_y = 8;
                draw_filled_rounded_rect(
                    canvas,
                    x_cursor as i32 - pad_x + 2,
                    wy - pad_y + 4,
                    *tw as i32 + pad_x * 2,
                    *px as i32 + pad_y * 2,
                    16,
                    [0, 0, 0, 120],
                );
                draw_filled_rounded_rect(
                    canvas,
                    x_cursor as i32 - pad_x,
                    wy - pad_y,
                    *tw as i32 + pad_x * 2,
                    *px as i32 + pad_y * 2,
                    16,
                    [highlight_rgb[0], highlight_rgb[1], highlight_rgb[2], 255],
                );
                draw_text_left(canvas, x_cursor as i32, wy - 2, tok, font, *px, contrast_ink(highlight_rgb));
            } else {
                let fill_rgb = if tpl == "karaoke" {
                    if is_spoken { highlight_rgb } else { primary_rgb }
                } else if is_act {
                    highlight_rgb
                } else {
                    primary_rgb
                };

                if tpl == "neon" && is_act {
                    // Subtle soft colored halo around active word
                    let glow = [highlight_rgb[0], highlight_rgb[1], highlight_rgb[2], 70];
                    draw_text_stroked(canvas, x_cursor as i32, wy, tok, font, *px, glow, glow, 10, false);
                }
                draw_text_stroked(
                    canvas,
                    x_cursor as i32,
                    wy,
                    tok,
                    font,
                    *px,
                    [fill_rgb[0], fill_rgb[1], fill_rgb[2], 255],
                    [0, 0, 0, 255],
                    stroke_px,
                    true,
                );
            }
            x_cursor += *tw + space_w;
        }
        y_cursor += line_h;
    }
}

pub fn build_caption_concat(
    out_dir: &Path,
    words: &[WordItem],
    total_duration: f64,
    out_w: u32,
    out_h: u32,
    style: &ClipStyleConfig,
    hook_text: &str,
) -> Result<(PathBuf, Vec<Vec<WordItem>>)> {
    let ovr_dir = out_dir.join("ovr");
    let _ = fs::remove_dir_all(&ovr_dir);
    fs::create_dir_all(&ovr_dir)?;

    let font = load_display_font();
    let chunks = group_words_into_chunks(words, style.words_per_line);
    let highlight_rgb = hex_to_rgb(&style.highlight_color, [255, 230, 0]);

    let hook_end = if style.hook_title_overlay && !hook_text.trim().is_empty() {
        (total_duration * 0.4).min(3.2)
    } else {
        0.0
    };
    let end_start = if !style.end_screen_text.trim().is_empty() && total_duration > 3.5 {
        (total_duration - 1.8).max(0.0)
    } else {
        total_duration + 1.0
    };

    // Collect integer-millisecond sorted cut points
    let to_ms = |t: f64| (t.max(0.0) * 1000.0).round() as u64;
    let total_ms = to_ms(total_duration.max(0.1));
    let mut cuts: BTreeSet<u64> = BTreeSet::new();
    cuts.insert(0);
    cuts.insert(total_ms);
    if hook_end > 0.05 {
        cuts.insert(to_ms(hook_end).min(total_ms));
    }
    if end_start < total_duration {
        cuts.insert(to_ms(end_start).min(total_ms));
    }

    let mut chunk_ranges = Vec::new();
    for ch in &chunks {
        let cs = ch[0].start.max(0.0);
        let ce = ch.last().map(|w| w.end).unwrap_or(cs + 0.2).max(cs + 0.08).min(total_duration);
        cuts.insert(to_ms(cs).min(total_ms));
        cuts.insert(to_ms(ce).min(total_ms));
        for w in ch {
            if w.start >= 0.0 && w.start <= total_duration {
                cuts.insert(to_ms(w.start));
            }
            if w.end >= 0.0 && w.end <= total_duration {
                cuts.insert(to_ms(w.end));
            }
        }
        chunk_ranges.push((cs, ce, ch));
    }

    let sorted: Vec<u64> = cuts.into_iter().collect();
    let blank_path = ovr_dir.join("blank.png");
    RgbaImage::from_pixel(out_w, out_h, Rgba([0, 0, 0, 0])).save(&blank_path)?;

    let mut cache: HashMap<String, PathBuf> = HashMap::new();
    let mut segments: Vec<(PathBuf, f64)> = Vec::new();

    for pair in sorted.windows(2) {
        let t0 = pair[0] as f64 / 1000.0;
        let t1 = pair[1] as f64 / 1000.0;
        let dur = t1 - t0;
        if dur < 0.02 {
            continue;
        }
        let mid = (t0 + t1) / 2.0;
        let show_hook = mid < hook_end;
        let show_cta = !style.cta_text.trim().is_empty() && mid < end_start;
        let show_end = mid >= end_start;

        let mut act_chunk: Option<usize> = None;
        let mut act_word: usize = 0;
        if !show_end {
            for (ci, &(cs, ce, ch)) in chunk_ranges.iter().enumerate() {
                if mid >= cs && mid < ce {
                    act_chunk = Some(ci);
                    for (wi, w) in ch.iter().enumerate() {
                        if w.start <= mid {
                            act_word = wi;
                        }
                    }
                    break;
                }
            }
        }

        let img_path = if act_chunk.is_none() && !show_hook && !show_cta && !show_end {
            blank_path.clone()
        } else {
            let sig = format!("{act_chunk:?}:{act_word}:{show_hook}:{show_cta}:{show_end}");
            let key = format!("{:x}", md5::compute(sig.as_bytes()));
            let short_k = &key[..12];
            if let Some(cached) = cache.get(short_k) {
                cached.clone()
            } else {
                let mut canvas = RgbaImage::from_pixel(out_w, out_h, Rgba([0, 0, 0, 0]));
                if show_end {
                    draw_end_screen(&mut canvas, &style.end_screen_text, out_w, out_h, highlight_rgb, &font);
                } else {
                    if show_hook {
                        draw_hook_banner(&mut canvas, hook_text, out_w, out_h, highlight_rgb, &font);
                    }
                    if let Some(ci) = act_chunk {
                        draw_caption_chunk(&mut canvas, chunk_ranges[ci].2, act_word, out_w, out_h, style, &font);
                    }
                    if show_cta {
                        draw_cta_badge(&mut canvas, &style.cta_text, out_w, out_h, highlight_rgb, &font);
                    }
                }
                let p = ovr_dir.join(format!("f_{short_k}.png"));
                canvas.save(&p)?;
                cache.insert(short_k.to_string(), p.clone());
                p
            }
        };

        if let Some(last) = segments.last_mut() {
            if last.0 == img_path {
                last.1 += dur;
                continue;
            }
        }
        segments.push((img_path, dur));
    }

    if segments.is_empty() {
        segments.push((blank_path, total_duration.max(0.1)));
    }

    let concat_path = out_dir.join("overlays.txt");
    let mut lines = vec!["ffconcat version 1.0".to_string()];
    for (p, dur) in &segments {
        let abs = p.canonicalize().unwrap_or_else(|_| p.clone());
        let esc = abs.to_string_lossy().replace('\'', "'\\''");
        lines.push(format!("file '{esc}'"));
        lines.push(format!("duration {dur:.4}"));
    }
    let last_abs = segments
        .last()
        .unwrap()
        .0
        .canonicalize()
        .unwrap_or_else(|_| segments.last().unwrap().0.clone());
    lines.push(format!("file '{}'", last_abs.to_string_lossy().replace('\'', "'\\''")));
    fs::write(&concat_path, lines.join("\n") + "\n")?;

    Ok((concat_path, chunks))
}
