#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${ROOT}/src-tauri/resources/bin"
mkdir -p "$OUT"
rm -f "$OUT"/*
touch "$OUT/.gitkeep"

echo "Staging macOS sidecar binaries into ${OUT}..."

# 1. ffmpeg & ffprobe
for tool in ffmpeg ffprobe; do
  SRC="$(command -v "$tool" || true)"
  if [ -n "$SRC" ]; then
    cp -L "$SRC" "${OUT}/${tool}"
    chmod u+w,a+x "${OUT}/${tool}"
    echo "  + ${tool} ($(du -h "${OUT}/${tool}" | cut -f1))"
  else
    echo "  ! warning: ${tool} not found on PATH"
  fi
done

# 2. whisper-cli + companion Homebrew shared libraries (whisper-cpp, ggml, libomp)
WHISPER_SRC="$(command -v whisper-cli || true)"
if [ -n "$WHISPER_SRC" ]; then
  cp -L "$WHISPER_SRC" "${OUT}/whisper-cli"
  chmod +x "${OUT}/whisper-cli"
  echo "  + whisper-cli"

  if command -v brew >/dev/null 2>&1; then
    for keg in whisper-cpp ggml libomp; do
      PREFIX="$(brew --prefix "$keg" 2>/dev/null || true)"
      if [ -n "$PREFIX" ] && [ -d "${PREFIX}/lib" ]; then
        find "${PREFIX}/lib" -maxdepth 1 \( -name "libwhisper*.dylib" -o -name "libggml*.dylib" -o -name "libomp*.dylib" \) -exec cp -L {} "$OUT/" \;
        echo "  + ${keg} dylibs"
      fi
    done
  fi

  # Rewrite rpath & install names on whisper-cli AND copied dylibs to @loader_path
  if command -v install_name_tool >/dev/null 2>&1; then
    for bin in "${OUT}/whisper-cli" "${OUT}"/*.dylib; do
      [ -f "$bin" ] || continue
      chmod u+w "$bin" 2>/dev/null || true
      case "$bin" in
        *.dylib)
          bname="$(basename "$bin")"
          install_name_tool -id "@loader_path/${bname}" "$bin" 2>/dev/null || true
          ;;
        *)
          install_name_tool -add_rpath "@loader_path" "$bin" 2>/dev/null || true
          ;;
      esac
      while IFS= read -r dep; do
        [ -n "$dep" ] || continue
        base="$(basename "$dep")"
        if [ -f "${OUT}/${base}" ] && [ "$dep" != "@loader_path/${base}" ]; then
          install_name_tool -change "$dep" "@loader_path/${base}" "$bin" 2>/dev/null || true
        fi
      done < <(otool -L "$bin" | awk 'NR>1 {print $1}' | grep -E "lib(whisper|ggml|omp)" || true)
    done
    # Ad-hoc re-sign so macOS Apple Silicon accepts modified Mach-O binaries
    for f in "${OUT}"/*.dylib "${OUT}/whisper-cli"; do
      [ -f "$f" ] && codesign --force --sign - "$f" >/dev/null 2>&1 || true
    done
  fi
else
  echo "  ! warning: whisper-cli not found on PATH"
fi

# 3. Standalone yt-dlp (macOS universal binary)
curl -fsSL "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos" -o "${OUT}/yt-dlp"
chmod +x "${OUT}/yt-dlp"
echo "  + yt-dlp ($(du -h "${OUT}/yt-dlp" | cut -f1))"

echo "Done! Sidecars staged in ${OUT}:"
ls -lh "$OUT"
