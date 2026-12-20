# OpenSsemble

**100% Free, Local AI Long-to-Short Video Clipper & Animated Caption Studio — Zero Credits, Zero Watermarks.**

[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)
[![Python 3.11+](https://img.shields.io/badge/Python-3.11%2B-blue.svg)](https://www.python.org/)
[![FFmpeg](https://img.shields.io/badge/FFmpeg-powered-007808.svg)](https://ffmpeg.org/)
[![FastAPI](https://img.shields.io/badge/FastAPI-local%20API-009688.svg)](https://fastapi.tiangolo.com/)
[![Whisper](https://img.shields.io/badge/faster--whisper-99%2B%20languages-orange.svg)](https://github.com/SYSTRAN/faster-whisper)

OpenSsemble turns long-form videos (YouTube, Twitch VODs, Kick, Vimeo, or local MP4/MOV/WebM files) into viral vertical **Shorts, Reels, and TikToks** completely on your own machine using **FFmpeg**, **faster-whisper**, **OpenCV**, **Pillow**, **yt-dlp**, and **FastAPI**.

---

## Preview

| 9:16 Vertical • Hormozi + Smart Face Track | 1:1 Square • Box Pill + Blur-Fit + CTA |
| :---: | :---: |
| <img src="docs/demo-9x16-hormozi.jpg" alt="OpenSsemble 9:16 Hormozi Caption Demo" width="300" /> | <img src="docs/demo-1x1-box.jpg" alt="OpenSsemble 1:1 Box Pill Caption Demo" width="340" /> |

*(Rendered completely locally by OpenSsemble's built-in 1-click sample generator — including Hook Title top banners, animated word-level captions, color emoji rendering, and smart framing.)*

---

## Key Features

- **Multi-Source Ingestion:** Paste YouTube, Twitch VOD, Kick, Vimeo, or direct MP4 URLs (with `yt-dlp` timeframe slicing, multi-language audio track selection, automatic Node/Deno JS runtime discovery, and `yt-dlp-ejs` challenge solving), drag-and-drop local files, or click **Try 1-Click Sample Talk Video**.
- **Local AI Transcription & Translation:** Word-level speech-to-text across **99+ languages** via `faster-whisper`, plus optional caption translation into **50+ languages** via `deep-translator` while keeping the original audio intact.
- **Multimodal Viral Clip Curator:** Scores candidate windows locally using **audio RMS energy dynamics**, **hook opener detection**, **pacing/flow**, and **vocabulary payoff density**. Optionally connect your own **Gemini**, **OpenAI**, or local **Ollama** model in **AI Settings** to refine titles, descriptions, and hashtags.
- **Smart Video Tracking Modes:**
  - **Talking:** OpenCV face tracking with motion-saliency fallback and smooth bidirectional EMA panning.
  - **Sports:** Fast horizontal action-energy centroid tracking.
  - **Game:** Auto corner facecam detection stacked in split-screen above gameplay (or looping procedural kinetic underlay).
- **7 High-DPI Animated Caption Templates (Zero `libass` / `drawtext` Required):** `Hormozi`, `MrBeast`, `Karaoke`, `Box Pill`, `Letterbox`, `Neon`, and `Minimal` — rendered as crisp transparent Pillow RGBA PNG overlays composited with FFmpeg, plus color emoji badges, Hook Title top banners, CTA pills, End Screens, and **SRT / VTT** exports.
- **Auto-Edits & Mastering:** Automatic dead-air silence removal (`>0.55s`), dynamic punch-in zooms, aspect ratios (`9:16` / `1:1` / `16:9`), framing modes (`auto`, `fill`, `fit_blur`, `game_split`, `gameplay_underlay`), color filters, built-in royalty-free background music loops (`lofi_pulse`, `ambient_focus`), EBU R128 loudness normalization, and timed **B-Roll cutaways**.
- **No-Timeline Interactive Clip Editor:** Click any word to seek playback, double-click to fix spelling, click `×` to cut words/pauses out, switch templates/aspect/framing/music/B-Roll, and re-render instantly.
- **Standalone Quick Tools:** Video Trimmer, Smart Video Cropper, and AI Caption & SRT/VTT Generator.
- **YouTube Channel Automation & Local REST API:** Watch public YouTube channels via RSS (with `yt-dlp` fallback) for 1-click clipping, and automate pipelines via `/api/v1/shorts/create` (interactive Swagger docs at `/docs`).

---

## How It Works

```mermaid
flowchart LR
    A[URL / Local Upload / Demo] --> B[yt-dlp + FFmpeg Ingest]
    B --> C[faster-whisper Word Timestamps]
    C --> D[Multimodal Viral Score Curator]
    D --> E[OpenCV Face / Action / Cam Tracking]
    E --> F[Pillow RGBA Animated Captions]
    F --> G[FFmpeg Render + Audio Mastering]
    G --> H[MP4 + SRT + VTT + No-Timeline Editor]
```

---

## Prerequisites

- **Python** 3.11 – 3.13 (3.12 recommended)
- **FFmpeg** (`ffmpeg` and `ffprobe` on `PATH`)
- **Node.js** or **Deno** *(strongly recommended for `yt-dlp` YouTube JS challenge solving)*
- **[uv](https://docs.astral.sh/uv/)** *(optional, recommended for fast setup)*

Install system dependencies:

```bash
# macOS (Homebrew)
brew install ffmpeg node uv

# Ubuntu / Debian
sudo apt update && sudo apt install -y ffmpeg nodejs python3-venv

# Windows (winget)
winget install Gyan.FFmpeg OpenJS.NodeJS.LTS astral-sh.uv
```

---

## Quickstart

```bash
git clone https://github.com/juned77/OpenSsemble.git
cd OpenSsemble
./run.sh
```

Open **http://127.0.0.1:8765** in your browser.

On first run, `./run.sh` automatically sets up `.venv` (using `uv` if installed, or `python3 -m venv` + `pip` otherwise) and launches the FastAPI studio.

### Manual Setup (Alternative)

```bash
# With uv
uv sync
uv run uvicorn backend.main:app --host 127.0.0.1 --port 8765

# Or with pip
python3 -m venv .venv
source .venv/bin/activate   # Windows: .venv\Scripts\activate
pip install -r requirements.txt
uvicorn backend.main:app --host 127.0.0.1 --port 8765
```

> **Note:** On Apple Silicon Macs, OpenSsemble automatically uses the hardware-accelerated `h264_videotoolbox` encoder and falls back seamlessly to `libx264` on other platforms.

---

## Local REST API (v1)

Automate OpenSsemble from scripts, n8n, Zapier, or Make with zero API key fees.

### Create a clipping job
```bash
curl -X POST http://127.0.0.1:8765/api/v1/shorts/create \
  -H "Content-Type: application/json" \
  -d '{
    "source_type": "url",
    "url": "https://www.youtube.com/watch?v=VIDEO_ID",
    "video_mode": "talking",
    "preferred_length": "medium",
    "max_clips": 5,
    "style": {
      "template": "hormozi",
      "aspect_ratio": "9:16",
      "auto_cut": true,
      "auto_zoom": true
    }
  }'
```

### Poll status & retrieve clips
```bash
curl http://127.0.0.1:8765/api/v1/shorts/YOUR_REQUEST_ID
```

Full interactive documentation is available at **http://127.0.0.1:8765/docs**.

---

## Project Structure

```text
OpenSsemble/
├── backend/
│   ├── main.py          # FastAPI server, jobs, quick tools & REST API v1
│   ├── models.py        # Pydantic schemas & local JSON persistence
│   ├── ingest.py        # ffprobe, yt-dlp multi-track downloader & demo generator
│   ├── transcribe.py    # faster-whisper STT + deep-translator caption translation
│   ├── curator.py       # Local viral scorer + optional BYO LLM refinement
│   ├── tracker.py       # OpenCV face, sports action & facecam tracking
│   ├── captions.py      # High-DPI Pillow RGBA caption engine + SRT/VTT export
│   ├── renderer.py      # FFmpeg filtergraph, framing, filters, B-Roll & audio mix
│   └── automation.py    # YouTube channel watchlist (RSS + yt-dlp fallback)
├── frontend/
│   ├── index.html       # Dark studio UI
│   ├── styles.css
│   └── app.js
├── docs/                # Demo preview thumbnails
├── data/                # Local runtime storage (gitignored)
├── pyproject.toml
├── requirements.txt
├── run.sh
├── CONTRIBUTING.md
└── LICENSE
```

---

## Contributing

Contributions, new caption templates, and bug reports are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) to get started.

## License

Released under the [MIT License](LICENSE).
