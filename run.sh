#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

export PATH="$HOME/.cargo/bin:$PATH"
HOST="${HOST:-127.0.0.1}"
PORT="${PORT:-8765}"

BIN="src-tauri/target/release/openssemble"
if [ ! -x "$BIN" ]; then
  echo "Building OpenSsemble (Rust release)..."
  cargo build --release --manifest-path src-tauri/Cargo.toml
fi

if [ "${1:-}" = "--headless" ]; then
  shift
  exec "$BIN" --headless --host "$HOST" --port "$PORT" "$@"
fi

exec "$BIN" --host "$HOST" --port "$PORT" "$@"
