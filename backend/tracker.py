"""OpenCV smart tracking: Talking (face/saliency), Sports (motion action), Game (corner facecam)."""

from __future__ import annotations

from pathlib import Path
from typing import Optional

import cv2
import numpy as np


def _load_face_cascade():
    try:
        xml = cv2.data.haarcascades + "haarcascade_frontalface_default.xml"
        cascade = cv2.CascadeClassifier(xml)
        if not cascade.empty():
            return cascade
    except Exception:
        pass
    return None


def _smooth_and_thin(
    samples: list[tuple[float, float]],
    max_keyframes: int = 24,
    deadband: float = 0.032,
) -> list[tuple[float, float]]:
    if not samples:
        return [(0.0, 0.5)]
    if len(samples) == 1:
        return [(round(samples[0][0], 3), round(float(np.clip(samples[0][1], 0.08, 0.92)), 4))]

    # Bidirectional EMA smoothing for silky camera pan without lag
    alpha = 0.28
    fwd = [samples[0][1]]
    for _, val in samples[1:]:
        fwd.append(alpha * val + (1.0 - alpha) * fwd[-1])

    bwd = [fwd[-1]]
    for val in reversed(fwd[:-1]):
        bwd.append(alpha * val + (1.0 - alpha) * bwd[-1])
    bwd.reverse()

    smoothed = [(samples[i][0], float(np.clip(bwd[i], 0.08, 0.92))) for i in range(len(samples))]

    # Deadband hysteresis: drop tiny jitter
    kept: list[tuple[float, float]] = [smoothed[0]]
    for t, val in smoothed[1:-1]:
        if abs(val - kept[-1][1]) >= deadband:
            kept.append((t, val))
    kept.append(smoothed[-1])

    # Cap at max_keyframes evenly to keep FFmpeg expression flat and fast
    if len(kept) > max_keyframes:
        idxs = np.linspace(0, len(kept) - 1, max_keyframes, dtype=int)
        kept = [kept[int(i)] for i in idxs]

    return [(round(t, 3), round(val, 4)) for t, val in kept]


def compute_face_track(
    video_path: str | Path,
    start: float = 0.0,
    end: Optional[float] = None,
    sample_fps: float = 2.0,
) -> list[tuple[float, float]]:
    """Track speaker face center cx_norm in [0, 1], falling back to motion saliency when no face is found."""
    cap = cv2.VideoCapture(str(video_path))
    if not cap.isOpened():
        return [(0.0, 0.5)]

    fps = cap.get(cv2.CAP_PROP_FPS) or 30.0
    total_frames = int(cap.get(cv2.CAP_PROP_FRAME_COUNT) or 0)
    duration = total_frames / fps if fps > 0 else 0.0
    end_t = duration if end is None else min(duration, end) if duration > 0 else end
    step = max(1, int(round(fps / sample_fps)))

    cascade = _load_face_cascade()
    samples: list[tuple[float, float]] = []
    last_cx = 0.5
    prev_gray: Optional[np.ndarray] = None

    cap.set(cv2.CAP_PROP_POS_MSEC, max(0.0, start * 1000.0))
    frame_idx = 0
    while True:
        ret, frame = cap.read()
        if not ret:
            break
        t_abs = start + frame_idx / fps
        if end_t is not None and t_abs > end_t + 0.05:
            break

        if frame_idx % step == 0:
            t_rel = max(0.0, t_abs - start)
            h, w = frame.shape[:2]
            scale = 320.0 / max(1, w)
            small = cv2.resize(frame, (320, max(180, int(h * scale))))
            gray = cv2.cvtColor(small, cv2.COLOR_BGR2GRAY)
            sh, sw = gray.shape[:2]

            cx = None
            if cascade is not None:
                faces = cascade.detectMultiScale(gray, scaleFactor=1.12, minNeighbors=4, minSize=(24, 24))
                if len(faces) > 0:
                    # Pick largest face
                    best = max(faces, key=lambda f: f[2] * f[3])
                    cx = float((best[0] + best[2] / 2.0) / sw)

            if cx is None and prev_gray is not None:
                # Motion/active-speaker centroid fallback (also works beautifully on stylized/illustrated videos)
                diff = cv2.absdiff(gray, prev_gray)
                _, thresh = cv2.threshold(diff, 18, 255, cv2.THRESH_BINARY)
                # Focus on upper 75% (ignore bottom waveform bars/tickers)
                roi = thresh[: int(sh * 0.78), :]
                total_m = float(np.sum(roi))
                if total_m > 1200:
                    col_sum = np.sum(roi, axis=0)
                    xs = np.arange(sw, dtype=np.float32)
                    motion_cx = float(np.sum(xs * col_sum) / max(1.0, float(np.sum(col_sum)))) / sw
                    cx = 0.65 * motion_cx + 0.35 * last_cx

            if cx is not None:
                last_cx = cx
            samples.append((t_rel, last_cx))
            prev_gray = gray

        frame_idx += 1

    cap.release()
    return _smooth_and_thin(samples, max_keyframes=24, deadband=0.035)


def compute_action_track(
    video_path: str | Path,
    start: float = 0.0,
    end: Optional[float] = None,
    sample_fps: float = 4.0,
) -> list[tuple[float, float]]:
    """Track peak horizontal motion energy centroid for sports & fast-action clips."""
    cap = cv2.VideoCapture(str(video_path))
    if not cap.isOpened():
        return [(0.0, 0.5)]

    fps = cap.get(cv2.CAP_PROP_FPS) or 30.0
    total_frames = int(cap.get(cv2.CAP_PROP_FRAME_COUNT) or 0)
    duration = total_frames / fps if fps > 0 else 0.0
    end_t = duration if end is None else min(duration, end) if duration > 0 else end
    step = max(1, int(round(fps / sample_fps)))

    samples: list[tuple[float, float]] = []
    prev_gray: Optional[np.ndarray] = None
    last_cx = 0.5

    cap.set(cv2.CAP_PROP_POS_MSEC, max(0.0, start * 1000.0))
    frame_idx = 0
    while True:
        ret, frame = cap.read()
        if not ret:
            break
        t_abs = start + frame_idx / fps
        if end_t is not None and t_abs > end_t + 0.05:
            break

        if frame_idx % step == 0:
            t_rel = max(0.0, t_abs - start)
            h, w = frame.shape[:2]
            scale = 320.0 / max(1, w)
            small = cv2.resize(frame, (320, max(180, int(h * scale))))
            gray = cv2.GaussianBlur(cv2.cvtColor(small, cv2.COLOR_BGR2GRAY), (5, 5), 0)
            sw = gray.shape[1]

            if prev_gray is not None:
                diff = cv2.absdiff(gray, prev_gray)
                _, thresh = cv2.threshold(diff, 20, 255, cv2.THRESH_BINARY)
                col_sum = np.sum(thresh, axis=0).astype(np.float32)
                total = float(np.sum(col_sum))
                if total > 1500:
                    xs = np.arange(sw, dtype=np.float32)
                    last_cx = float(np.sum(xs * col_sum) / total) / sw
            samples.append((t_rel, last_cx))
            prev_gray = gray
        frame_idx += 1

    cap.release()
    return _smooth_and_thin(samples, max_keyframes=26, deadband=0.028)


def detect_facecam_box(
    video_path: str | Path,
    src_w: int,
    src_h: int,
    start: float = 0.0,
    end: Optional[float] = None,
    preferred_corner: str = "auto",
) -> tuple[int, int, int, int]:
    """Return (x, y, w, h) pixel crop box for a streamer's corner facecam."""
    cw = max(64, int(round(src_w * 0.28 / 2) * 2))
    ch = max(64, int(round(src_h * 0.34 / 2) * 2))

    corners = {
        "top_left": (0, 0, cw, ch),
        "top_right": (max(0, src_w - cw), 0, cw, ch),
        "bottom_left": (0, max(0, src_h - ch), cw, ch),
        "bottom_right": (max(0, src_w - cw), max(0, src_h - ch), cw, ch),
    }
    if preferred_corner in corners:
        return corners[preferred_corner]

    cap = cv2.VideoCapture(str(video_path))
    if not cap.isOpened():
        return corners["bottom_right"]

    cascade = _load_face_cascade()
    hits = {k: 0 for k in corners}
    fps = cap.get(cv2.CAP_PROP_FPS) or 30.0
    end_t = (end if end is not None else start + 15.0)
    sample_times = np.linspace(start, max(start + 0.5, end_t - 0.5), 6)

    for st in sample_times:
        cap.set(cv2.CAP_PROP_POS_MSEC, float(st) * 1000.0)
        ret, frame = cap.read()
        if not ret:
            continue
        fh, fw = frame.shape[:2]
        gray = cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY)
        if cascade is not None:
            faces = cascade.detectMultiScale(gray, scaleFactor=1.15, minNeighbors=4, minSize=(32, 32))
            for (fx, fy, ffw, ffh) in faces:
                cx = (fx + ffw / 2.0) / fw
                cy = (fy + ffh / 2.0) / fh
                key = ("top_" if cy < 0.5 else "bottom_") + ("left" if cx < 0.5 else "right")
                hits[key] += 1

    cap.release()
    best_corner = max(hits.items(), key=lambda kv: kv[1])[0]
    if hits[best_corner] == 0:
        return corners["top_right"]
    return corners[best_corner]


def keyframes_to_ffmpeg_x_expr(
    keyframes: list[tuple[float, float]],
    scaled_w: int,
    crop_w: int,
) -> str:
    """Convert [(t_rel, cx_norm)] into a flat piecewise-linear FFmpeg crop x expression."""
    max_x = max(0, scaled_w - crop_w)
    if max_x <= 0:
        return "0"

    if not keyframes:
        return str(max_x // 2)

    pts = [(float(t), float(np.clip(cx * scaled_w - crop_w / 2.0, 0.0, max_x))) for t, cx in keyframes]
    if len(pts) == 1:
        return f"{pts[0][1]:.1f}"

    terms: list[str] = []
    # Clamp before first keyframe
    if pts[0][0] > 0.01:
        terms.append(f"lt(t,{pts[0][0]:.3f})*{pts[0][1]:.1f}")

    for i in range(len(pts) - 1):
        t0, x0 = pts[i]
        t1, x1 = pts[i + 1]
        if t1 <= t0 + 1e-4:
            continue
        slope = (x1 - x0) / (t1 - t0)
        if abs(slope) < 0.01:
            terms.append(f"gte(t,{t0:.3f})*lt(t,{t1:.3f})*{x0:.1f}")
        else:
            terms.append(f"gte(t,{t0:.3f})*lt(t,{t1:.3f})*({x0:.1f}+({slope:.2f})*(t-{t0:.3f}))")

    terms.append(f"gte(t,{pts[-1][0]:.3f})*{pts[-1][1]:.1f}")
    raw = "+".join(terms)
    return f"clip({raw},0,{max_x})"
