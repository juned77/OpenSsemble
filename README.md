# OpenSsemble

**100% Free, Open-Source AI Video Clipper & Animated Caption Studio — Run in Your Browser or Native Rust Desktop App. Zero Credits, Zero Watermarks.**

[![Open in Browser](https://img.shields.io/badge/Open_in_Browser-Web_Studio-22d3ee?style=for-the-badge)](https://openssemble.vercel.app/studio)
[![License: MIT](https://img.shields.io/badge/License-MIT-8b5cf6.svg)](LICENSE)
[![Rust + Tauri v2](https://img.shields.io/badge/Rust-Tauri%20v2-070913.svg)](https://v2.tauri.app/)
[![FFmpeg](https://img.shields.io/badge/FFmpeg-powered-22d3ee.svg)](https://ffmpeg.org/)
[![whisper.cpp](https://img.shields.io/badge/whisper.cpp-local%20STT-fbbf24.svg)](https://github.com/ggml-org/whisper.cpp)

OpenSsemble turns long-form videos into vertical **Shorts, Reels, and TikToks** completely on your own device — either **instantly in your browser** ([Web Studio](https://openssemble.vercel.app/studio)) or as native **macOS (`.dmg`)** and **Windows (`.exe` / `.msi`)** desktop apps built with **Rust**, **Tauri v2**, **Axum**, **whisper.cpp**, **FFmpeg**, and **yt-dlp** (supporting YouTube, Twitch VODs, Kick, Vimeo, and local files).

**Website:** [openssemble.vercel.app](https://openssemble.vercel.app) · **Try in Browser:** [openssemble.vercel.app/studio](https://openssemble.vercel.app/studio) · **Feature requests:** [💡 open a request](https://github.com/juned77/OpenSsemble/issues/new?labels=feature-request) · **Roadmap:** [live feature-request issues](https://github.com/juned77/OpenSsemble/issues?q=is%3Aissue+is%3Aopen+label%3Afeature-request)

---

## Preview

| 9:16 Vertical • Hormozi + Smart Track | 1:1 Square • Box Pill + Blur-Fit + CTA |
| :---: | :---: |
| <img src="docs/demo-9x16-hormozi.jpg" alt="OpenSsemble 9:16 Demo" width="300" /> | <img src="docs/demo-1x1-box.jpg" alt="OpenSsemble 1:1 Demo" width="340" /> |

---

## Features

- **100% In-Browser Web Studio (Zero Install):** Open [openssemble.vercel.app/studio](https://openssemble.vercel.app/studio) to drop a video file, run local Whisper transcription (WebGPU/WASM), score viral clips, edit captions without a timeline, and export MP4/SRT/VTT right inside your browser tab — with zero uploads.
- **Vibrant Cinema Multimedia Creator Studio:** Panoramic artwork banner, image-backed Talking / Sports / Game mode cards, 7 mini-smartphone caption templates, glowing Viral Score badges, thumbnail-rich Projects sidebar, and a 5-stage live pipeline tracker.
- **100% Native Rust Desktop App (Zero Python):** Tiny native binary with embedded `axum` API, byte-range `/media` streaming, and a zero-build studio UI.
- **Desktop Window & Headless Server:** Launch directly as a native macOS/Windows desktop app, or run `--headless --port 8765` for CLI/automation/LAN use.
- **Multi-Source Ingestion:** YouTube, Twitch VOD, Kick, Vimeo, or MP4 URLs (with `yt-dlp` timeframe slicing, audio track selection, automatic Node/Deno JS runtime discovery, and `yt-dlp-ejs` challenge solving), local video drag-and-drop, or 1-click **Run sample clip**.
- **Local `whisper.cpp` Transcription & Translation:** Word-level timestamps across 99+ languages (auto-downloads `ggml-tiny.bin`, `ggml-base.bin`, or `ggml-small.bin` on first run), plus optional caption translation while preserving original audio.
- **Pure-Rust Viral Clip Curator:** Scores hooks, RMS audio energy dynamics (`hound`), pacing, and vocabulary payoff density — plus optional BYO **Gemini**, **OpenAI**, or local **Ollama** refinement.
- **Pure-Rust Smart Tracking:** FFmpeg raw-RGB skin-tone + motion-energy speaker tracking (`Talking`), action centroid tracking (`Sports`), and 4-corner webcam detection (`Game`).
- **7 Pure-Rust Animated Caption Templates:** `Hormozi`, `MrBeast`, `Karaoke`, `Box`, `Letterbox`, `Neon`, and `Minimal` rendered with `image` + `ab_glyph` (embedded OFL `Montserrat-ExtraBold.ttf` — zero `libass`/`drawtext` required), Hook banners, CTA pills, End Screens, and **SRT / VTT** export.
- **Auto-Edits & Mastering:** Dead-air silence removal (`>0.55s`), dynamic punch-in zoom, `9:16` / `1:1` / `16:9` framing (`auto`, `fill`, `fit_blur`, `game_split`, `gameplay_underlay`), color filters, built-in music loops, EBU R128 loudness normalization, and timed **B-Roll cutaways**.
- **Cinema No-Timeline Clip Editor, Quick Tools & Local REST API:** Click words to seek, double-click to edit, `×` to cut words/pauses, re-render instantly; standalone **Trim**, **Crop**, and **Captions** tools; local REST API (`/api/v1/shorts/create`).
- **Feature Requests:** In-app `💡 Feature Request` opens a pre-filled GitHub issue (`labels=feature-request`) with a copy fallback.

---

## Try & Install

### Option 1 — Run Instantly in Your Browser (No Download)

Launch **[OpenSsemble Web Studio](https://openssemble.vercel.app/studio)** directly in your browser — drop a local video file (or click **Run sample clip**), generate viral clips, edit captions, and export MP4/SRT/VTT with zero server uploads.

*(Need YouTube/Twitch/Kick/Vimeo URL clipping or multi-hour 4K VODs? Use Option 2 below.)*

---

### Option 2 — Prebuilt Desktop Executables (Recommended for Creators)

Download the latest installer from **[GitHub Releases](https://github.com/juned77/OpenSsemble/releases)**:
- **macOS:** `OpenSsemble_*.dmg` *(unsigned open-source build — on first open, right-click → **Open** to bypass Gatekeeper)*
- **Windows:** `OpenSsemble_*_x64-setup.exe` or `.msi` *(if SmartScreen prompts, click **More info → Run anyway**)*

Bundled sidecar binaries (`ffmpeg`, `ffprobe`, `whisper-cli`, `yt-dlp`) are included inside the release builds. Whisper speech models download automatically on first transcription into your app data folder.

---

### Option 3 — Build & Run from Source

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

### Option 4 — Package Standalone `.app`/`.dmg` or `.exe`/`.msi`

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

### Use a local model for clip titles

In the desktop app, open **AI Curator Settings** and choose **Local OpenAI-compatible server**. Start a trusted server such as LM Studio on the same computer, enter its base URL (for example, `http://localhost:1234/v1`) and the exact loaded model ID, then save. A server root uses `/v1/chat/completions`. For a custom path, include the API version in the base URL.

This option sends transcript excerpts to a loopback server without an API key. Use a server with non-streaming chat completions. If refinement fails, the local clip titles and scores remain available. Choose **Local engine** to stop sending excerpts. Your Ollama settings remain separate.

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
