"""High-DPI Pillow animated word-by-word caption & overlay renderer (zero libass dependency)."""

from __future__ import annotations

import hashlib
import re
from pathlib import Path
from typing import Optional

from PIL import Image, ImageDraw, ImageFilter, ImageFont

from backend.ingest import load_font
from backend.models import ClipStyleConfig, WordItem

EMOJI_FONT_CANDIDATES = [
    "/System/Library/Fonts/Apple Color Emoji.ttc",
    "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf",
    "C:/Windows/Fonts/seguiemj.ttf",
]

# Keyword → contextual emoji mapping (rendered safely via Apple Color Emoji.ttc or vector badge)
EMOJI_MAP: list[tuple[set[str], str, str]] = [
    ({"money", "dollar", "dollars", "cash", "revenue", "price", "spending", "paid", "cost", "free"}, "💰", "MONEY"),
    ({"viral", "fire", "hot", "killer", "views", "million", "blow", "exploding", "addictive"}, "🔥", "VIRAL"),
    ({"rocket", "growth", "grow", "jump", "jumps", "fast", "scale", "skyrocket", "boost"}, "🚀", "GROW"),
    ({"secret", "formula", "hack", "tip", "idea", "smart", "truth", "strategy"}, "💡", "TIP"),
    ({"mistake", "mistakes", "wrong", "stop", "warning", "never", "die", "waste", "lose"}, "⚠️", "WARN"),
    ({"second", "seconds", "time", "pause", "hour", "hours", "minute", "minutes", "quick"}, "⏱️", "TIME"),
    ({"win", "wins", "best", "top", "champion", "number", "percent"}, "🏆", "WIN"),
    ({"question", "why", "how", "what"}, "❓", "WHY"),
    ({"video", "clip", "clips", "camera", "shorts", "podcast", "podcasts", "interview"}, "🎬", "CLIP"),
    ({"laptop", "code", "ffmpeg", "whisper", "local", "tool", "tools"}, "⚡", "TECH"),
]


def _strip_astral(text: str) -> str:
    """Remove astral/emoji characters so standard TTF fonts never render tofu □ boxes."""
    return "".join(ch for ch in text if ord(ch) <= 0xFFFF and not (0x2600 <= ord(ch) <= 0x27BF))


def _hex_to_rgb(hex_color: str, fallback: tuple[int, int, int] = (255, 255, 255)) -> tuple[int, int, int]:
    s = (hex_color or "").strip().lstrip("#")
    if len(s) == 3:
        s = "".join(c * 2 for c in s)
    if len(s) != 6:
        return fallback
    try:
        return int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16)
    except Exception:
        return fallback


def _contrast_ink(rgb: tuple[int, int, int]) -> tuple[int, int, int, int]:
    lum = 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2]
    return (12, 14, 22, 255) if lum > 145 else (255, 255, 255, 255)


def _render_emoji_rgba(emoji_char: str, target_size: int) -> Optional[Image.Image]:
    """Safely render a color emoji across macOS, Linux, and Windows bitmap emoji fonts."""
    for font_path in EMOJI_FONT_CANDIDATES:
        if not Path(font_path).exists():
            continue
        for strike_size in (64, 109):
            try:
                font = ImageFont.truetype(font_path, size=strike_size)
                pad = max(96, strike_size + 32)
                canvas = Image.new("RGBA", (pad, pad), (0, 0, 0, 0))
                d = ImageDraw.Draw(canvas)
                d.text((12, 10), emoji_char, font=font, embedded_color=True)
                bbox = canvas.getbbox()
                if not bbox:
                    continue
                cropped = canvas.crop(bbox)
                return cropped.resize((target_size, target_size), Image.Resampling.LANCZOS)
            except Exception:
                continue
    return None


def _pick_chunk_emoji(chunk_words: list[WordItem]) -> Optional[tuple[str, str]]:
    for w in chunk_words:
        tok = re.sub(r"[^a-zA-Z]", "", w.display_word).lower()
        if not tok:
            continue
        for keywords, emoji_char, label in EMOJI_MAP:
            if tok in keywords:
                return emoji_char, label
    return None


def group_words_into_chunks(
    words: list[WordItem],
    words_per_line: int = 3,
) -> list[list[WordItem]]:
    active = [w for w in words if not w.deleted and w.display_word.strip()]
    if not active:
        return []
    max_w = max(1, min(6, int(words_per_line)))
    chunks: list[list[WordItem]] = []
    cur: list[WordItem] = []

    for i, w in enumerate(active):
        cur.append(w)
        next_gap = (active[i + 1].start - w.end) if i + 1 < len(active) else 9.9
        punct_break = w.display_word.rstrip('"\')').endswith((".", "!", "?"))
        soft_break = w.display_word.rstrip('"\')').endswith((",", ";", ":")) and len(cur) >= max(2, max_w - 1)
        if len(cur) >= max_w or punct_break or soft_break or next_gap >= 0.48:
            chunks.append(cur)
            cur = []
    if cur:
        chunks.append(cur)
    return chunks


def _format_ts_srt(sec: float) -> str:
    sec = max(0.0, sec)
    ms = int(round((sec - int(sec)) * 1000))
    total_s = int(sec)
    if ms >= 1000:
        total_s += 1
        ms -= 1000
    h = total_s // 3600
    m = (total_s % 3600) // 60
    s = total_s % 60
    return f"{h:02d}:{m:02d}:{s:02d},{ms:03d}"


def _format_ts_vtt(sec: float) -> str:
    return _format_ts_srt(sec).replace(",", ".")


def export_srt(chunks: list[list[WordItem]], out_path: Path) -> Path:
    lines: list[str] = []
    for idx, ch in enumerate(chunks, start=1):
        st = ch[0].start
        en = max(st + 0.2, ch[-1].end)
        txt = " ".join(w.display_word for w in ch).strip()
        lines.append(f"{idx}\n{_format_ts_srt(st)} --> {_format_ts_srt(en)}\n{txt}\n")
    out_path.write_text("\n".join(lines), encoding="utf-8")
    return out_path


def export_vtt(chunks: list[list[WordItem]], out_path: Path) -> Path:
    lines = ["WEBVTT", ""]
    for ch in chunks:
        st = ch[0].start
        en = max(st + 0.2, ch[-1].end)
        txt = " ".join(w.display_word for w in ch).strip()
        lines.append(f"{_format_ts_vtt(st)} --> {_format_ts_vtt(en)}\n{txt}\n")
    out_path.write_text("\n".join(lines), encoding="utf-8")
    return out_path


def _template_font_candidates(template: str) -> list[str]:
    cross_platform_fallbacks = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "/usr/share/fonts/truetype/freefont/FreeSansBold.ttf",
        "C:/Windows/Fonts/ariblk.ttf",
        "C:/Windows/Fonts/arialbd.ttf",
        "C:/Windows/Fonts/impact.ttf",
    ]
    if template == "hormozi":
        return [
            "/System/Library/Fonts/Supplemental/DIN Condensed Bold.ttf",
            "/System/Library/Fonts/Supplemental/Arial Black.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            *cross_platform_fallbacks,
        ]
    if template in ("mrbeast", "neon"):
        return [
            "/System/Library/Fonts/Supplemental/Arial Black.ttf",
            "/System/Library/Fonts/Supplemental/Arial Rounded Bold.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            *cross_platform_fallbacks,
        ]
    if template == "minimal":
        return [
            "/System/Library/Fonts/Supplemental/Arial Rounded Bold.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            "/System/Library/Fonts/Helvetica.ttc",
            *cross_platform_fallbacks,
        ]
    return [
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/System/Library/Fonts/Supplemental/Arial Black.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        *cross_platform_fallbacks,
    ]


def _wrap_text(text: str, font, max_width: int, draw: ImageDraw.ImageDraw) -> list[str]:
    words = text.split()
    if not words:
        return []
    lines: list[str] = []
    cur = words[0]
    for w in words[1:]:
        test = f"{cur} {w}"
        bb = draw.textbbox((0, 0), test, font=font)
        if (bb[2] - bb[0]) <= max_width:
            cur = test
        else:
            lines.append(cur)
            cur = w
    lines.append(cur)
    return lines


def _draw_hook_banner(
    canvas: Image.Image,
    hook_text: str,
    out_w: int,
    out_h: int,
    highlight_rgb: tuple[int, int, int],
) -> None:
    clean = _strip_astral(hook_text).strip()
    if not clean:
        return
    d = ImageDraw.Draw(canvas)
    font_sz = int(max(30, min(58, out_w * 0.045)))
    font = load_font(font_sz)
    max_tw = int(out_w * 0.78)
    lines = _wrap_text(clean.upper(), font, max_tw, d)[:3]

    line_h = int(font_sz * 1.24)
    total_th = len(lines) * line_h
    max_lw = 0
    for ln in lines:
        bb = d.textbbox((0, 0), ln, font=font)
        max_lw = max(max_lw, bb[2] - bb[0])

    pad_x, pad_y = 34, 22
    box_w = min(int(out_w * 0.90), max_lw + pad_x * 2)
    box_h = total_th + pad_y * 2
    bx0 = (out_w - box_w) // 2
    by0 = int(out_h * (0.085 if out_h > out_w else 0.06))

    # Subtle drop shadow
    d.rounded_rectangle([bx0 + 4, by0 + 8, bx0 + box_w + 4, by0 + box_h + 8], radius=24, fill=(0, 0, 0, 120))
    # Main crisp hook card
    d.rounded_rectangle([bx0, by0, bx0 + box_w, by0 + box_h], radius=24, fill=(252, 253, 255, 244), outline=(*highlight_rgb, 255), width=4)
    # Left accent pill bar
    d.rounded_rectangle([bx0 + 12, by0 + 18, bx0 + 22, by0 + box_h - 18], radius=5, fill=(*highlight_rgb, 255))

    ty = by0 + pad_y - 2
    for ln in lines:
        bb = d.textbbox((0, 0), ln, font=font)
        lw = bb[2] - bb[0]
        tx = (out_w - lw) // 2 + 4
        d.text((tx, ty), ln, font=font, fill=(14, 17, 26, 255))
        ty += line_h


def _draw_cta_badge(
    canvas: Image.Image,
    cta_text: str,
    out_w: int,
    out_h: int,
    highlight_rgb: tuple[int, int, int],
) -> None:
    clean = _strip_astral(cta_text).strip().upper()
    if not clean:
        return
    d = ImageDraw.Draw(canvas)
    font_sz = int(max(22, min(32, out_w * 0.028)))
    font = load_font(font_sz)
    bb = d.textbbox((0, 0), clean, font=font)
    tw, th = bb[2] - bb[0], bb[3] - bb[1]
    pad_x, pad_y = 26, 12
    bw, bh = tw + pad_x * 2, th + pad_y * 2
    bx0 = (out_w - bw) // 2
    by0 = int(out_h * (0.905 if out_h > out_w else 0.895))
    d.rounded_rectangle([bx0 + 2, by0 + 4, bx0 + bw + 2, by0 + bh + 4], radius=bh // 2, fill=(0, 0, 0, 125))
    d.rounded_rectangle([bx0, by0, bx0 + bw, by0 + bh], radius=bh // 2, fill=(*highlight_rgb, 240))
    d.text((bx0 + pad_x, by0 + pad_y - bb[1]), clean, font=font, fill=_contrast_ink(highlight_rgb))


def _draw_end_screen(
    canvas: Image.Image,
    end_text: str,
    out_w: int,
    out_h: int,
    highlight_rgb: tuple[int, int, int],
) -> None:
    clean = _strip_astral(end_text).strip()
    if not clean:
        return
    overlay = Image.new("RGBA", (out_w, out_h), (8, 10, 18, 195))
    canvas.alpha_composite(overlay)
    d = ImageDraw.Draw(canvas)
    font_sz = int(max(42, min(72, out_w * 0.062)))
    font = load_font(font_sz)
    lines = _wrap_text(clean.upper(), font, int(out_w * 0.82), d)[:3]
    line_h = int(font_sz * 1.28)
    total_h = len(lines) * line_h
    ty = (out_h - total_h) // 2
    for ln in lines:
        bb = d.textbbox((0, 0), ln, font=font)
        lw = bb[2] - bb[0]
        d.text(((out_w - lw) // 2, ty), ln, font=font, fill=(*highlight_rgb, 255), stroke_width=4, stroke_fill=(0, 0, 0, 220))
        ty += line_h


def _draw_caption_chunk(
    canvas: Image.Image,
    chunk: list[WordItem],
    active_idx: int,
    out_w: int,
    out_h: int,
    style: ClipStyleConfig,
) -> None:
    template = style.template
    primary_rgb = _hex_to_rgb(style.primary_color, (255, 255, 255))
    highlight_rgb = _hex_to_rgb(style.highlight_color, (255, 230, 0))
    if template == "mrbeast" and style.highlight_color.upper() == "#FFE600":
        highlight_rgb = (0, 240, 255)

    is_vertical = out_h > out_w
    base_sz = int(round((78 if is_vertical else 58) * style.font_scale))
    if template == "hormozi":
        base_sz = int(round(base_sz * 1.16))
    elif template == "minimal":
        base_sz = int(round(base_sz * 0.78))
    elif template in ("letterbox", "box"):
        base_sz = int(round(base_sz * 0.86))

    cands = _template_font_candidates(template)
    font = load_font(base_sz, cands)
    active_font = load_font(int(round(base_sz * (1.13 if template in ("hormozi", "mrbeast") else 1.04))), cands)

    uppercase = template in ("hormozi", "mrbeast", "neon", "box")
    tokens = [(_strip_astral(w.display_word).upper() if uppercase else _strip_astral(w.display_word)) for w in chunk]
    tokens = [t if t else "..." for t in tokens]

    d = ImageDraw.Draw(canvas)
    space_w = max(14, int(base_sz * 0.28))
    max_row_w = int(out_w * 0.88)

    # Measure & wrap words into rows while remembering original word index
    rows: list[list[tuple[int, str, int, int, object]]] = []
    cur_row: list[tuple[int, str, int, int, object]] = []
    cur_w = 0
    stroke_w = 7 if template in ("hormozi", "mrbeast") else (5 if template in ("karaoke", "neon") else (3 if template == "minimal" else 2))

    for i, tok in enumerate(tokens):
        is_act = (i == active_idx)
        fnt = active_font if is_act else font
        bb = d.textbbox((0, 0), tok, font=fnt, stroke_width=stroke_w)
        tw = bb[2] - bb[0]
        th = bb[3] - bb[1]
        add_w = tw if not cur_row else (space_w + tw)
        if cur_row and cur_w + add_w > max_row_w:
            rows.append(cur_row)
            cur_row = [(i, tok, tw, th, fnt)]
            cur_w = tw
        else:
            cur_row.append((i, tok, tw, th, fnt))
            cur_w += add_w
    if cur_row:
        rows.append(cur_row)

    line_gap = int(base_sz * 0.24)
    row_heights = [max(item[3] for item in r) for r in rows]
    total_h = sum(row_heights) + line_gap * max(0, len(rows) - 1)

    if style.caption_position == "top":
        anchor_y = int(out_h * (0.20 if is_vertical else 0.14))
    elif style.caption_position == "center":
        anchor_y = (out_h - total_h) // 2
    else:
        # Bottom safe zone (above TikTok/Reels/Shorts UI buttons)
        anchor_y = int(out_h * (0.71 if is_vertical else 0.76)) - total_h // 2

    anchor_y = max(int(out_h * 0.08), min(out_h - total_h - int(out_h * 0.09), anchor_y))

    # Optional contextual emoji above caption
    if style.ai_emojis:
        picked = _pick_chunk_emoji(chunk)
        if picked:
            emoji_char, label = picked
            emoji_sz = int(max(56, min(92, base_sz * 0.96)))
            emoji_img = _render_emoji_rgba(emoji_char, emoji_sz)
            ex = (out_w - emoji_sz) // 2
            ey = max(24, anchor_y - emoji_sz - 18)
            if emoji_img is not None:
                canvas.alpha_composite(emoji_img, (ex, ey))
            else:
                # Fallback clean vector pill badge (zero tofu risk!)
                bf = load_font(22)
                b_bb = d.textbbox((0, 0), label, font=bf)
                bw, bh = (b_bb[2] - b_bb[0]) + 28, (b_bb[3] - b_bb[1]) + 14
                d.rounded_rectangle([(out_w - bw) // 2, ey + 18, (out_w + bw) // 2, ey + 18 + bh], radius=bh // 2, fill=(*highlight_rgb, 235))
                d.text(((out_w - (b_bb[2] - b_bb[0])) // 2, ey + 23), label, font=bf, fill=_contrast_ink(highlight_rgb))

    # Letterbox backdrop bar behind all rows
    if template == "letterbox":
        max_rw = max(sum(it[2] for it in r) + space_w * (len(r) - 1) for r in rows)
        pad_x, pad_y = 38, 22
        bx0 = max(24, (out_w - max_rw) // 2 - pad_x)
        bx1 = min(out_w - 24, (out_w + max_rw) // 2 + pad_x)
        by0 = anchor_y - pad_y
        by1 = anchor_y + total_h + pad_y
        d.rounded_rectangle([bx0, by0, bx1, by1], radius=24, fill=(10, 12, 20, 212), outline=(255, 255, 255, 35), width=2)

    # Neon glow layer
    glow_layer = Image.new("RGBA", (out_w, out_h), (0, 0, 0, 0)) if template == "neon" else None
    glow_draw = ImageDraw.Draw(glow_layer) if glow_layer is not None else None

    y_cursor = anchor_y
    for r_idx, row in enumerate(rows):
        row_w = sum(it[2] for it in row) + space_w * (len(row) - 1)
        x_cursor = (out_w - row_w) // 2
        rh = row_heights[r_idx]

        for (w_idx, tok, tw, th, fnt) in row:
            is_act = (w_idx == active_idx)
            is_spoken = (w_idx <= active_idx)
            bb = d.textbbox((0, 0), tok, font=fnt, stroke_width=stroke_w)
            wy = y_cursor + (rh - th) // 2 - bb[1]

            if template == "box" and is_act:
                px, py = 16, 10
                d.rounded_rectangle(
                    [x_cursor - px + 2, y_cursor + (rh - th) // 2 - py + 4, x_cursor + tw + px + 2, y_cursor + (rh + th) // 2 + py + 4],
                    radius=18,
                    fill=(0, 0, 0, 120),
                )
                d.rounded_rectangle(
                    [x_cursor - px, y_cursor + (rh - th) // 2 - py, x_cursor + tw + px, y_cursor + (rh + th) // 2 + py],
                    radius=18,
                    fill=(*highlight_rgb, 255),
                )
                d.text((x_cursor - bb[0], wy), tok, font=fnt, fill=_contrast_ink(highlight_rgb))
            else:
                if template == "karaoke":
                    fill_rgb = highlight_rgb if is_spoken else primary_rgb
                elif template in ("hormozi", "mrbeast", "letterbox", "neon", "minimal", "box"):
                    fill_rgb = highlight_rgb if is_act else primary_rgb
                else:
                    fill_rgb = primary_rgb

                if glow_draw is not None and is_act:
                    glow_draw.text(
                        (x_cursor - bb[0], wy),
                        tok,
                        font=fnt,
                        fill=(*highlight_rgb, 235),
                        stroke_width=10,
                        stroke_fill=(*highlight_rgb, 200),
                    )

                # Drop shadow
                d.text(
                    (x_cursor - bb[0] + 4, wy + 5),
                    tok,
                    font=fnt,
                    fill=(0, 0, 0, 165),
                    stroke_width=max(2, stroke_w - 1),
                    stroke_fill=(0, 0, 0, 145),
                )
                d.text(
                    (x_cursor - bb[0], wy),
                    tok,
                    font=fnt,
                    fill=(*fill_rgb, 255),
                    stroke_width=stroke_w,
                    stroke_fill=(0, 0, 0, 255),
                )

            x_cursor += tw + space_w
        y_cursor += rh + line_gap

    if glow_layer is not None:
        blurred = glow_layer.filter(ImageFilter.GaussianBlur(radius=10))
        # Composite glow behind main text by redrawing active layer over glow
        base_glow = Image.new("RGBA", (out_w, out_h), (0, 0, 0, 0))
        base_glow.alpha_composite(blurred)
        base_glow.alpha_composite(canvas)
        canvas.paste(base_glow, (0, 0))


def build_caption_concat(
    out_dir: Path,
    words: list[WordItem],
    total_duration: float,
    out_w: int,
    out_h: int,
    style: ClipStyleConfig,
    hook_text: str = "",
) -> tuple[Path, list[list[WordItem]]]:
    """Generate RGBA PNG overlay frames + ffconcat version 1.0 script covering [0, total_duration]."""
    ovr_dir = out_dir / "ovr"
    ovr_dir.mkdir(parents=True, exist_ok=True)
    # Clean previous frames
    for old in ovr_dir.glob("*.png"):
        try:
            old.unlink()
        except Exception:
            pass

    chunks = group_words_into_chunks(words, style.words_per_line)
    highlight_rgb = _hex_to_rgb(style.highlight_color, (255, 230, 0))

    hook_end = min(3.2, total_duration * 0.4) if (style.hook_title_overlay and hook_text.strip()) else 0.0
    end_screen_start = max(0.0, total_duration - 1.8) if (style.end_screen_text.strip() and total_duration > 3.5) else total_duration + 1.0

    # Collect state transition timestamps
    cuts = {0.0, round(max(0.05, total_duration), 3)}
    if hook_end > 0.05:
        cuts.add(round(hook_end, 3))
    if end_screen_start < total_duration:
        cuts.add(round(end_screen_start, 3))

    chunk_ranges: list[tuple[float, float, list[WordItem]]] = []
    for ch in chunks:
        cs = max(0.0, ch[0].start)
        ce = min(total_duration, max(cs + 0.08, ch[-1].end))
        chunk_ranges.append((cs, ce, ch))
        cuts.add(round(cs, 3))
        cuts.add(round(ce, 3))
        for w in ch:
            if 0.0 <= w.start <= total_duration:
                cuts.add(round(w.start, 3))
            if 0.0 <= w.end <= total_duration:
                cuts.add(round(w.end, 3))

    sorted_cuts = sorted(c for c in cuts if 0.0 <= c <= total_duration + 0.01)
    if len(sorted_cuts) < 2:
        sorted_cuts = [0.0, max(0.1, round(total_duration, 3))]

    # Shared transparent blank PNG
    blank_path = ovr_dir / "blank.png"
    Image.new("RGBA", (out_w, out_h), (0, 0, 0, 0)).save(blank_path, format="PNG", compress_level=1)

    state_cache: dict[str, Path] = {}
    segments: list[tuple[Path, float]] = []

    for i in range(len(sorted_cuts) - 1):
        t0, t1 = sorted_cuts[i], sorted_cuts[i + 1]
        dur = t1 - t0
        if dur < 0.02:
            continue
        mid = (t0 + t1) / 2.0

        show_hook = mid < hook_end
        show_cta = bool(style.cta_text.strip()) and mid < end_screen_start
        show_end = mid >= end_screen_start

        # Find active chunk & active word index at midpoint
        act_chunk_idx = -1
        act_word_idx = -1
        if not show_end:
            for c_idx, (cs, ce, ch) in enumerate(chunk_ranges):
                if cs <= mid < ce:
                    act_chunk_idx = c_idx
                    act_word_idx = 0
                    for w_idx, w in enumerate(ch):
                        if w.start <= mid:
                            act_word_idx = w_idx
                    break

        if act_chunk_idx == -1 and not show_hook and not show_cta and not show_end:
            img_path = blank_path
        else:
            key = hashlib.md5(
                f"{act_chunk_idx}:{act_word_idx}:{int(show_hook)}:{int(show_cta)}:{int(show_end)}".encode()
            ).hexdigest()[:12]
            if key in state_cache:
                img_path = state_cache[key]
            else:
                canvas = Image.new("RGBA", (out_w, out_h), (0, 0, 0, 0))
                if show_end:
                    _draw_end_screen(canvas, style.end_screen_text, out_w, out_h, highlight_rgb)
                else:
                    if show_hook:
                        _draw_hook_banner(canvas, hook_text, out_w, out_h, highlight_rgb)
                    if act_chunk_idx >= 0:
                        _draw_caption_chunk(canvas, chunk_ranges[act_chunk_idx][2], act_word_idx, out_w, out_h, style)
                    if show_cta:
                        _draw_cta_badge(canvas, style.cta_text, out_w, out_h, highlight_rgb)
                img_path = ovr_dir / f"f_{key}.png"
                canvas.save(img_path, format="PNG", compress_level=1)
                state_cache[key] = img_path

        # Merge adjacent identical frames
        if segments and segments[-1][0] == img_path:
            segments[-1] = (img_path, segments[-1][1] + dur)
        else:
            segments.append((img_path, dur))

    if not segments:
        segments = [(blank_path, max(0.1, total_duration))]

    concat_path = out_dir / "overlays.txt"
    lines = ["ffconcat version 1.0"]
    for path, dur in segments:
        escaped = str(path.resolve()).replace("'", "'\\''")
        lines.append(f"file '{escaped}'")
        lines.append(f"duration {dur:.4f}")
    # Repeat final file entry without duration (mandatory FFmpeg concat demuxer rule!)
    last_escaped = str(segments[-1][0].resolve()).replace("'", "'\\''")
    lines.append(f"file '{last_escaped}'")
    concat_path.write_text("\n".join(lines) + "\n", encoding="utf-8")

    return concat_path, chunks
