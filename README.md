# OpenSsemble

**100% Free, Local AI Long-to-Short Video Clipper & Animated Caption Studio — Zero Credits, Zero Watermarks.**

[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)
[![Python 3.11+](https://img.shields.io/badge/Python-3.11%2B-blue.svg)](https://www.python.org/)
[![FFmpeg](https://img.shields.io/badge/FFmpeg-powered-007808.svg)](https://ffmpeg.org/)
[![FastAPI](https://img.shields.io/badge/FastAPI-local%20API-009688.svg)](https://fastapi.tiangolo.com/)
[![Whisper](https://img.shields.io/badge/faster--whisper-99%2B%20languages-orange.svg)](https://github.com/SYSTRAN/faster-whisper)

OpenSsemble turns long-form videos (YouTube, Twitch VODs, Kick, Vimeo, or local MP4/MOV/WebM files) into viral vertical **Shorts, Reels, and TikToks** completely on your own machine using **FFmpeg**, **faster-whisper**, **OpenCV**, **Pillow**, **yt-dlp**, and **FastAPI**.

---

## Table of Contents

- [Preview](#preview)
- [Key Features](#key-features)
- [How It Works](#how-it-works)
- [System Requirements](#system-requirements)
- [Full Installation & Run Guide](#full-installation--run-guide)
  - [Option A — macOS (Apple Silicon & Intel)](#option-a--macos-apple-silicon--intel)
  - [Option B — Linux (Ubuntu / Debian, Fedora, Arch)](#option-b--linux-ubuntu--debian-fedora-arch)
  - [Option C — Windows 10 / 11 (PowerShell or CMD)](#option-c--windows-10--11-powershell-or-cmd)
  - [Option D — Manual Setup (`uv` or `pip`)](#option-d--manual-setup-uv-or-pip)
- [Running, Configuration & Maintenance](#running-configuration--maintenance)
- [Quick Usage Walkthrough](#quick-usage-walkthrough)
- [Local REST API (v1)](#local-rest-api-v1)
- [Troubleshooting FAQ](#troubleshooting-faq)
- [Project Structure](#project-structure)
- [Contributing](#contributing)
- [License](#license)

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

## System Requirements

| Component | Requirement / Notes |
| :--- | :--- |
| **Operating System** | macOS 12+ (Apple Silicon or Intel), Linux (Ubuntu/Debian, Fedora, Arch), or Windows 10/11 |
| **Python** | `3.11 – 3.13` (`3.12` recommended) |
| **FFmpeg** | Both `ffmpeg` and `ffprobe` installed and available on `PATH` *(no `libass`/`drawtext` required!)* |
| **JS Runtime** | **Node.js 18+** or **Deno** *(strongly recommended so `yt-dlp` can solve YouTube JS challenges and avoid HTTP 403 errors)* |
| **RAM** | 4 GB minimum (8 GB+ recommended for smooth `base` / `small` transcription) |
| **Disk Space** | ~1.5 GB for Python dependencies + one-time `faster-whisper` model download (`tiny` ~75 MB, `base` ~145 MB, `small` ~465 MB), plus space for your rendered videos in `data/` |

> **Hardware Acceleration:** On Apple Silicon Macs, OpenSsemble automatically detects and uses `h264_videotoolbox` for fast GPU-accelerated encoding, falling back seamlessly to `libx264` everywhere else.

---

## Full Installation & Run Guide

### Option A — macOS (Apple Silicon & Intel)

1. **Install Homebrew** *(skip if already installed)*:
   ```bash
   /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
   ```
2. **Install system dependencies (`ffmpeg`, `node`, `uv`, `git`):**
   ```bash
   brew install ffmpeg node uv git
   ```
3. **Verify tools are available:**
   ```bash
   ffmpeg -version && node -v
   ```
4. **Clone the repository and launch OpenSsemble:**
   ```bash
   git clone https://github.com/juned77/OpenSsemble.git
   cd OpenSsemble
   ./run.sh
   ```
5. **Open the studio in your browser:** **http://127.0.0.1:8765**

On first run, `./run.sh` automatically creates `.venv`, installs all Python dependencies (including `yt-dlp-ejs`), and starts the FastAPI server.

---

### Option B — Linux (Ubuntu / Debian, Fedora, Arch)

1. **Install system packages** *(including `fonts-noto-color-emoji` so color caption emojis render cleanly)*:
   ```bash
   # Ubuntu / Debian
   sudo apt update && sudo apt install -y git ffmpeg nodejs python3 python3-venv python3-pip fonts-noto-color-emoji

   # Fedora
   sudo dnf install -y git ffmpeg nodejs python3 fonts-noto-emoji-color

   # Arch Linux
   sudo pacman -S git ffmpeg nodejs python noto-fonts-emoji
   ```
2. *(Optional, recommended)* **Install `uv` for faster environment setup:**
   ```bash
   curl -LsSf https://astral.sh/uv/install.sh | sh
   ```
3. **Clone the repository and launch OpenSsemble:**
   ```bash
   git clone https://github.com/juned77/OpenSsemble.git
   cd OpenSsemble
   chmod +x run.sh
   ./run.sh
   ```
4. **Open the studio in your browser:** **http://127.0.0.1:8765**

---

### Option C — Windows 10 / 11 (PowerShell or CMD)

1. **Install system dependencies using `winget`:**
   ```powershell
   winget install Git.Git Gyan.FFmpeg OpenJS.NodeJS.LTS Python.Python.3.12 astral-sh.uv
   ```
   > **Important:** Close and reopen PowerShell / CMD after installing so Windows refreshes your `PATH`.
2. **Verify `ffmpeg` and `node`:**
   ```powershell
   ffmpeg -version
   node -v
   ```
3. **Clone the repository and launch OpenSsemble:**
   ```powershell
   git clone https://github.com/juned77/OpenSsemble.git
   cd OpenSsemble
   .\run.bat
   ```
4. **Open the studio in your browser:** **http://127.0.0.1:8765**

`run.bat` automatically sets up `.venv` (using `uv` if available, or `python -m venv` + `pip` otherwise) and launches the server.

---

### Option D — Manual Setup (`uv` or `pip`)

If you prefer not to use `run.sh` or `run.bat`:

#### Using `uv`
```bash
git clone https://github.com/juned77/OpenSsemble.git
cd OpenSsemble
uv sync
uv run uvicorn backend.main:app --host 127.0.0.1 --port 8765
```

#### Using standard `pip`
```bash
git clone https://github.com/juned77/OpenSsemble.git
cd OpenSsemble
python3 -m venv .venv

# Activate virtual environment:
source .venv/bin/activate     # macOS / Linux
# .venv\Scripts\activate      # Windows (CMD / PowerShell)

pip install --upgrade pip
pip install -r requirements.txt
uvicorn backend.main:app --host 127.0.0.1 --port 8765
```

---

## Running, Configuration & Maintenance

### 1. Verify Server Health
Once running, verify every local module is active:
```bash
curl http://127.0.0.1:8765/api/health
```
Expected response:
```json
{
  "status": "ok",
  "version": "1.0.0",
  "capabilities": {
    "ffmpeg": true,
    "videotoolbox": true,
    "whisper": true,
    "opencv": true,
    "pillow": true,
    "yt_dlp": true,
    "translator": true
  }
}
```
*(Note: `"videotoolbox"` is `true` on Apple Silicon Macs and `false` on Linux/Windows/Intel where `libx264` is used automatically.)*

### 2. Custom Host & Port (LAN Access or Port Conflicts)
```bash
# macOS / Linux
PORT=9000 ./run.sh
HOST=0.0.0.0 PORT=8765 ./run.sh   # Allow access from devices on your local network

# Windows PowerShell
$env:PORT="9000"; .\run.bat
```

### 3. Stopping the Server
- Press **`Ctrl + C`** in the terminal running OpenSsemble.
- If running in the background on macOS/Linux:
  ```bash
  lsof -ti :8765 | xargs kill
  ```

### 4. Optional BYO AI Title / Hook Refiner
By default, OpenSsemble uses its **100% free Local Engine** (audio RMS energy + hook NLP + pacing + payoff scoring) — **no API key is needed**.

If you optionally want an LLM to rewrite clip titles, hooks, descriptions, and hashtags, click **⚙ AI Settings** in the top bar and choose:
- **Local Free Engine (Default)** — zero setup, offline
- **Google Gemini** — paste your Gemini API key
- **OpenAI (`gpt-4o-mini`)** — paste your OpenAI API key
- **Local Ollama** — install [Ollama](https://ollama.com/), pull a model (`ollama pull llama3.2`), and keep the default `http://localhost:11434`

### 5. Keeping `yt-dlp` Up to Date
YouTube periodically updates its player scripts. If downloads ever stop working, update `yt-dlp`:
```bash
# With uv
uv lock --upgrade-package yt-dlp && uv sync

# With pip
.venv/bin/pip install -U "yt-dlp[default]"
# Windows: .venv\Scripts\pip install -U "yt-dlp[default]"
```

---

## Quick Usage Walkthrough

1. **Create Your First Clips:**
   - **Instant Test:** Click **Try 1-Click Sample Talk Video** to generate a spoken 16:9 demo video and watch the full pipeline end-to-end.
   - **From URL:** Paste a YouTube, Twitch VOD, Kick, Vimeo, or MP4 link → click **Fetch Info** (to inspect thumbnail, timeframe `start`/`end`, and dubbed audio tracks) → pick your **Video Mode**, **Clip Length**, **Language / Translation**, and **Caption Template** → click **Get Clips Now →**.
   - **From Disk:** Drag & drop any local `.mp4`, `.mov`, or `.webm` video onto the upload zone.
2. **Polish in the No-Timeline Clip Editor:**
   - Click **Open in Clip Editor** on any generated clip card.
   - **Click** any word chip to seek playback; **double-click** to fix spelling; click **`×`** to cut words/pauses out.
   - Switch caption templates, colors, aspect ratio (`9:16` / `1:1` / `16:9`), framing (`Auto Smart Track`, `Center Fill`, `Fit + Blur BG`, `Game Split-Screen`, `Kinetic Underlay`), color filters, background music, CTA pill, End Screen, or attach **B-Roll cutaways**.
   - Click **Save & Re-Render Clip** to rebuild the MP4, SRT, and VTT instantly.
3. **Export or Automate:**
   - Download **MP4**, **SRT**, or **VTT**, or click **Copy** for the title, description, and hashtags.
   - Use **Quick Tools** for standalone video trimming, smart cropping, and caption/subtitle generation.
   - Use **Automation & API** to monitor public YouTube channels via RSS for new uploads.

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

Full interactive Swagger documentation is available at **http://127.0.0.1:8765/docs**.

---

## Troubleshooting FAQ

- **`HTTP Error 403: Forbidden` when downloading from YouTube:**
  Make sure Node.js or Deno is installed and accessible (`node -v`), then update `yt-dlp[default]` (see [Keeping `yt-dlp` Up to Date](#5-keeping-yt-dlp-up-to-date)). OpenSsemble automatically detects Node (including NVM installations) and enables `yt-dlp-ejs`.
- **`ffmpeg: command not found` or `ffprobe: command not found`:**
  Install FFmpeg for your OS above and restart your terminal so `PATH` refreshes. Verify with `ffmpeg -version`.
- **First job pauses at `26% Transcribing Audio`:**
  This is normal on the very first run — `faster-whisper` downloads the selected model checkpoint once (`base` ≈ 145 MB) and caches it locally for all future runs. Use `tiny` for fastest downloads/transcription on older CPUs.
- **`Address already in use` on port `8765`:**
  Run OpenSsemble on another port: `PORT=8766 ./run.sh` (macOS/Linux) or `$env:PORT="8766"; .\run.bat` (Windows).
- **Missing emojis on Linux:**
  Install Noto Color Emoji (`sudo apt install -y fonts-noto-color-emoji`) and restart the server. If no emoji font is present, OpenSsemble safely falls back to clean vector accent pills (zero tofu `□` boxes).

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
├── run.sh               # macOS / Linux launcher
├── run.bat              # Windows launcher
├── CONTRIBUTING.md
└── LICENSE
```

---

## Contributing

Contributions, new caption templates, and bug reports are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) to get started.

## License

Released under the [MIT License](LICENSE).
