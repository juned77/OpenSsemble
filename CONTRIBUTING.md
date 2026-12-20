# Contributing to OpenSsemble

Thank you for your interest in contributing! OpenSsemble is a local-first, zero-subscription AI video clipping and short-form studio.

## Prerequisites
- **Python** 3.11 – 3.13 (3.12 recommended)
- **FFmpeg** (`ffmpeg` and `ffprobe` on `PATH`)
- **Node.js** or **Deno** (recommended for `yt-dlp` YouTube JS challenge solving)
- **[uv](https://docs.astral.sh/uv/)** (optional, recommended for fast virtualenv management)

## Running Locally
```bash
git clone https://github.com/juned77/OpenSsemble.git
cd OpenSsemble
./run.sh
```
Open **http://127.0.0.1:8765** in your browser. Interactive API docs live at **http://127.0.0.1:8765/docs**.

## Project Architecture
- `backend/main.py` — FastAPI routes, job runner, standalone quick tools, and REST API v1
- `backend/models.py` — Pydantic schemas and JSON persistence under `data/`
- `backend/ingest.py` — Media probing, `yt-dlp` multi-track URL download (with JS runtime & retry fallback), built-in audio/underlay asset synthesis, and 1-click sample demo video generator
- `backend/transcribe.py` — Local `faster-whisper` word-level transcription (direct WAV→numpy loading) and `deep-translator` caption translation
- `backend/curator.py` — Local multimodal viral moment scorer (RMS audio energy + hook opener NLP + pacing + payoff) with optional BYO Gemini / OpenAI / Ollama refinement
- `backend/tracker.py` — OpenCV smart tracking (Talking face/motion tracking, Sports action tracking, Game corner facecam detection)
- `backend/captions.py` — High-DPI Pillow RGBA animated word-by-word caption & overlay renderer (zero `libass`/`drawtext` requirement) + SRT/VTT exporters
- `backend/renderer.py` — FFmpeg filtergraph pipeline (auto-cut silence, dynamic zoom, aspect framing, color filters, B-Roll cutaways, background music, loudness normalization)
- `backend/automation.py` — YouTube Channel watchlist (RSS + `yt-dlp` flat playlist fallback)
- `frontend/` — Zero-build dark studio UI (`index.html`, `styles.css`, `app.js`)

## Pull Request Guidelines
1. Keep changes focused and minimal; avoid introducing heavyweight cloud dependencies when a local open-source tool works.
2. Never commit files inside `data/`, `.venv/`, API keys, or downloaded media.
3. Verify the **Try 1-Click Sample Talk Video** end-to-end flow and check `/api/health` before opening a PR.
4. For caption template or rendering changes, inspect a rendered MP4 or thumbnail to confirm alignment, contrast, and zero missing glyphs/tofu boxes.
