# Contributing to OpenSsemble

OpenSsemble v2 is a **100% native Rust + Tauri v2** desktop application with a zero-build Vibrant Cinema studio UI — **zero Python required**.

## Prerequisites
- **Rust** stable toolchain (`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`)
- **FFmpeg** (`ffmpeg` and `ffprobe` on `PATH`)
- **whisper.cpp** (`whisper-cli` on `PATH`, e.g. `brew install whisper-cpp`)
- **Node.js 18+** (for `npx @tauri-apps/cli` packaging and `yt-dlp` YouTube JS challenges)

## Running Locally
```bash
# Desktop window (Tauri v2)
./run.sh

# Headless web server mode (http://127.0.0.1:8765)
./run.sh --headless
```

## Building Standalone Mac / Windows Executables
```bash
# macOS (.app & .dmg)
chmod +x scripts/prepare-sidecars-macos.sh
./scripts/prepare-sidecars-macos.sh
npx --yes @tauri-apps/cli@^2 build

# Windows (.exe & .msi) — run in PowerShell
.\scripts\prepare-sidecars-windows.ps1
npx --yes @tauri-apps/cli@^2 build
```

## Architecture
- `src-tauri/src/main.rs` — CLI (`--headless` / `--port`), embedded Axum server bootstrap, and Tauri v2 window
- `src-tauri/src/server.rs` — Axum REST API (`/api/*`, `/api/v1/shorts/*`), byte-range `/media/*`, and embedded UI
- `src-tauri/src/models.rs` — Serde schemas and atomic JSON persistence
- `src-tauri/src/bins.rs` — Cross-platform binary resolver + auto-downloader (`yt-dlp`, GGML Whisper models)
- `src-tauri/src/ingest.rs` — `ffprobe`, `yt-dlp` multi-track downloader, built-in music/underlay synth, and spoken demo generator
- `src-tauri/src/transcribe.rs` — `whisper-cli` runner, word-timestamp JSON parser, and caption translator
- `src-tauri/src/curator.rs` — Audio RMS energy + hook/pacing/payoff viral scorer + optional BYO LLM refinement
- `src-tauri/src/tracker.rs` — Pure-Rust FFmpeg raw-RGB speaker/action/facecam tracker
- `src-tauri/src/captions.rs` — Pure-Rust `image` + `ab_glyph` animated RGBA caption engine (embedded `Montserrat-ExtraBold.ttf`) + SRT/VTT export
- `src-tauri/src/renderer.rs` — FFmpeg filtergraph builder (`auto_cut`, `auto_zoom`, framing, filters, B-Roll, audio mix, VideoToolbox/x264)
- `src-tauri/src/automation.rs` — YouTube Channel RSS & `yt-dlp` watchlist
- `ui/` — Zero-build Vibrant Cinema Studio UI (`index.html`, `styles.css`, `app.js`, `assets/`)
- `website/` — Static launch site for Vercel
- `.github/workflows/release.yml` — macOS + Windows executable builds
