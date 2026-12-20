#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

HOST="${HOST:-127.0.0.1}"
PORT="${PORT:-8765}"

find_uv() {
  if command -v uv >/dev/null 2>&1; then
    command -v uv
  elif [ -x "$HOME/.local/bin/uv" ]; then
    echo "$HOME/.local/bin/uv"
  elif [ -x "$HOME/.cargo/bin/uv" ]; then
    echo "$HOME/.cargo/bin/uv"
  else
    return 1
  fi
}

echo "Starting OpenSsemble on http://${HOST}:${PORT}"

if UV_BIN="$(find_uv)"; then
  if [ ! -d ".venv" ]; then
    "$UV_BIN" sync
  fi
  exec "$UV_BIN" run uvicorn backend.main:app --host "$HOST" --port "$PORT"
else
  PYTHON_BIN="$(command -v python3 || command -v python)"
  if [ ! -d ".venv" ]; then
    "$PYTHON_BIN" -m venv .venv
    .venv/bin/pip install --upgrade pip
    .venv/bin/pip install -r requirements.txt
  fi
  exec .venv/bin/uvicorn backend.main:app --host "$HOST" --port "$PORT"
fi
