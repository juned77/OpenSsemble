# OpenSsemble

**100% Free, Native Rust AI Video Clipper & Animated Caption Studio — Zero Python, Zero Credits, Zero Watermarks.**

[![License: MIT](https://img.shields.io/badge/License-MIT-8b5cf6.svg)](LICENSE)
[![Rust + Tauri v2](https://img.shields.io/badge/Rust-Tauri%20v2-070913.svg)](https://v2.tauri.app/)
[![FFmpeg](https://img.shields.io/badge/FFmpeg-powered-22d3ee.svg)](https://ffmpeg.org/)
[![whisper.cpp](https://img.shields.io/badge/whisper.cpp-local%20STT-fbbf24.svg)](https://github.com/ggml-org/whisper.cpp)

OpenSsemble turns long-form videos (YouTube, Twitch VODs, Kick, Vimeo, or local MP4/MOV/WebM files) into vertical **Shorts, Reels, and TikToks** completely on your own machine — packaged as native **macOS (`.dmg`)** and **Windows (`.exe` / `.msi`)** desktop apps built with **Rust**, **Tauri v2**, **Axum**, **whisper.cpp**, **FFmpeg**, and **yt-dlp**.

**Website:** [OpenSsemble launch site](https://openssemble.vercel.app) · **Feature requests:** [💡 open a request](https://github.com/juned77/OpenSsemble/issues/new?labels=feature-request) · **Roadmap:** [live feature-request issues](https://github.com/juned77/OpenSsemble/issues?q=is%3Aissue+is%3Aopen+label%3Afeature-request)

---

## Preview

| 9:16 Vertical • Hormozi + Smart Track | 1:1 Square • Box Pill + Blur-Fit + CTA |
| :---: | :---: |
| <img src="docs/demo-9x16-hormozi.jpg" alt="OpenSsemble 9:16 Demo" width="300" /> | <img src="docs/demo-1x1-box.jpg" alt="OpenSsemble 1:1 Demo" width="340" /> |

---

## Features

- **Vibrant Cinema Multimedia Creator Studio:** Panoramic artwork banner, image-backed Talking / Sports / Game mode cards, 7 mini-smartphone caption templates, glowing Viral Score badges, thumbnail-rich Projects sidebar, and a 5-stage live pipeline tracker.
- **100% Native Rust Desktop App (Zero Python):** Tiny native binary with embedded `axum` API, byte-range `/media` streaming, and a zero-build studio UI.
- **Desktop Window & Headless Server:** Launch directly as a native macOS/Windows desktop app, or run `--headless --port 8765` for CLI/automation/LAN use.
- **Multi-Source Ingestion:** YouTube, Twitch VOD, Kick, Vimeo, or MP4 URLs (with `yt-dlp` timeframe slicing, audio track selection, automatic Node/Deno JS runtime discovery, and `yt-dlp-ejs` challenge solving), local video drag-and-drop, or 1-click **Run sample clip**.
- **Local `whisper.cpp` Transcription & Translation:** Word-level timestamps across 99+ languages (auto-downloads `ggml-tiny.bin`, `ggml-base.bin`, or `ggml-small.bin` on first run), plus optional caption translation while preserving original audio.
- **Pure-Rust Viral Clip Curator:** Scores hooks, RMS audio energy dynamics (`hound`), pacing, and vocabulary payoff density — plus optional BYO **Gemini**, **OpenAI**, or local **Ollama** refinement.
- **Pure-Rust Smart Tracking:** FFmpeg raw-RGB skin-tone + motion-energy speaker tracking (`Talking`), action centroid tracking (`Sports`), and 4-corner webcam detection (`Game`).
- **7 Pure-Rust Animated Caption Templates:** `Hormozi`, `MrBeast`, `Karaoke`, `Box`, `Letterbox`, `Neon`, and `Minimal` rendered with `image` + `ab_glyph` (embedded OFL `Montserrat-ExtraBold.ttf` — zero `libass`/`drawtext` required), Hook banners, CTA pills, End Screens, and **SRT / VTT** export.
- **Auto-Edits & Mastering:** Dead-air silence removal (`>0.55s`), dynamic punch-in zoom, `9:16` / `1:1` / `16:9` framing (`auto`, `fill`, `fit_blur`, `game_split`, `gameplay_underlay`), color filters, built-in music loops, EBU R128 loudness normalization, and timed **B-Roll cutaways**.
- **Cinema No-Timeline Clip Editor, Quick Tools & Channel Automation:** Click words to seek, double-click to edit, `×` to cut words/pauses, re-render instantly; standalone **Trim**, **Crop**, and **Captions** tools; YouTube RSS watchlist + REST API (`/api/v1/shorts/create`).
- **Feature Requests:** In-app `💡 Feature Request` opens a pre-filled GitHub issue (`labels=feature-request`) with a copy fallback.

---

## Install & Run

### Option 1 — Prebuilt Desktop Executables (Recommended for Creators)

Download the latest installer from **[GitHub Releases](https://github.com/juned77/OpenSsemble/releases)**:
- **macOS:** `OpenSsemble_*.dmg` *(unsigned open-source build — on first open, right-click → **Open** to bypass Gatekeeper)*
- **Windows:** `OpenSsemble_*_x64-setup.exe` or `.msi` *(if SmartScreen prompts, click **More info → Run anyway**)*

Bundled sidecar binaries (`ffmpeg`, `ffprobe`, `whisper-cli`, `yt-dlp`) are included inside the release builds. Whisper speech models download automatically on first transcription into your app data folder.

---

### Option 2 — Build & Run from Source

#### Prerequisites
```bash
# macOS (Homebrew)
brew install ffmpeg whisper-cpp node
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y

# Ubuntu / Debian
sudo apt update && sudo apt install -y build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev ffmpeg nodejs
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
# (install whisper-cli from https://github.com/ggml-org/whisper.cpp/releases)

# Windows 10/11 (PowerShell)
winget install Git.Git Gyan.FFmpeg OpenJS.NodeJS.LTS Rustlang.Rustup
```

#### Clone & Launch
```bash
git clone https://github.com/juned77/OpenSsemble.git
cd OpenSsemble

# Native desktop window (macOS / Linux)
./run.sh

# Or headless local web server (http://127.0.0.1:8765)
./run.sh --headless

# Windows
.\run.bat
```

---

### Option 3 — Package Standalone `.app`/`.dmg` or `.exe`/`.msi`

```bash
# macOS
chmod +x scripts/prepare-sidecars-macos.sh
./scripts/prepare-sidecars-macos.sh
npx --yes @tauri-apps/cli@^2 build

# Windows (PowerShell)
.\scripts\prepare-sidecars-windows.ps1
npx --yes @tauri-apps/cli@^2 build
```

Tagged releases (`git tag v2.0.0 && git push --tags`) trigger [`.github/workflows/release.yml`](.github/workflows/release.yml) to build and publish **macOS `.dmg`** and **Windows `.exe` / `.msi`** installers. You can also run **Actions → Release Executables → Run workflow**.

The product website lives in [`website/`](website/) and is a zero-dependency static bundle.

---

## Local REST API (v1)

```bash
# Create clipping job
curl -X POST http://127.0.0.1:8765/api/v1/shorts/create \
  -H "Content-Type: application/json" \
  -d '{
    "source_type": "url",
    "url": "https://www.youtube.com/watch?v=VIDEO_ID",
    "video_mode": "talking",
    "preferred_length": "medium",
    "max_clips": 5,
    "style": { "template": "hormozi", "aspect_ratio": "9:16", "auto_cut": true, "auto_zoom": true }
  }'

# Check status & clips
curl http://127.0.0.1:8765/api/v1/shorts/YOUR_REQUEST_ID

# Health check
curl http://127.0.0.1:8765/api/health
```

---

## License

Released under the [MIT License](LICENSE).
