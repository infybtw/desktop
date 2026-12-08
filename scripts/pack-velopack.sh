#!/usr/bin/env bash
set -euo pipefail

# Packages a batteries-included release of twir-desktop with Velopack (`vpk`),
# bundling `ffmpeg`, `yt-dlp`, and optional `deno` sidecar binaries next to the app
# so users get native YouTube video + audio out of the box.
#
# Requires: `cargo`, `vpk` (`dotnet tool install --global vpk --version 1.3.39-g8d2844f`), and `curl` (or pre-staged binaries in ./vendor-bins/<os>/).
#
# Usage:
#   ./scripts/pack-velopack.sh [version] [output-dir]
# Example:
#   ./scripts/pack-velopack.sh 0.1.0 ./Releases

VERSION="${1:-$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')}"
OUT_DIR="${2:-./Releases}"
PACK_DIR="./target/velopack-stage"

cargo build --release

rm -rf "$PACK_DIR"
mkdir -p "$PACK_DIR" "$OUT_DIR"

OS="$(uname -s)"
case "$OS" in
  Linux*)
    PLATFORM="linux"
    RUNTIME="linux-x64"
    EXE_NAME="twir-desktop"
    YTDLP_ASSET="yt-dlp_linux"
    YTDLP_BIN="yt-dlp"
    FFMPEG_BIN="ffmpeg"
    DENO_BIN="deno"
    ;;
  Darwin*)
    PLATFORM="osx"
    RUNTIME="osx-arm64"
    EXE_NAME="twir-desktop"
    YTDLP_ASSET="yt-dlp_macos"
    YTDLP_BIN="yt-dlp"
    FFMPEG_BIN="ffmpeg"
    DENO_BIN="deno"
    ;;
  MINGW*|MSYS*|CYGWIN*)
    PLATFORM="win"
    RUNTIME="win-x64"
    EXE_NAME="twir-desktop.exe"
    YTDLP_ASSET="yt-dlp.exe"
    YTDLP_BIN="yt-dlp.exe"
    FFMPEG_BIN="ffmpeg.exe"
    DENO_BIN="deno.exe"
    ;;
  *)
    echo "Unsupported OS: $OS" >&2
    exit 1
    ;;
esac

cp "target/release/$EXE_NAME" "$PACK_DIR/$EXE_NAME"

# Bundle yt-dlp (from ./vendor-bins/<platform>/, else download official release)
VENDOR_DIR="./vendor-bins/$PLATFORM"
if [ -f "$VENDOR_DIR/$YTDLP_BIN" ]; then
  cp "$VENDOR_DIR/$YTDLP_BIN" "$PACK_DIR/$YTDLP_BIN"
else
  echo "Downloading $YTDLP_ASSET..."
  curl -fsSL "https://github.com/yt-dlp/yt-dlp/releases/latest/download/$YTDLP_ASSET" -o "$PACK_DIR/$YTDLP_BIN"
fi
chmod +x "$PACK_DIR/$YTDLP_BIN" || true

# Bundle ffmpeg (prefer ./vendor-bins/<platform>/ffmpeg, else copy from PATH if available)
if [ -f "$VENDOR_DIR/$FFMPEG_BIN" ]; then
  cp "$VENDOR_DIR/$FFMPEG_BIN" "$PACK_DIR/$FFMPEG_BIN"
elif command -v "$FFMPEG_BIN" >/dev/null 2>&1; then
  echo "Bundling local $FFMPEG_BIN from PATH (for portable distribution, drop a static LGPL build into $VENDOR_DIR/$FFMPEG_BIN)"
  cp "$(command -v "$FFMPEG_BIN")" "$PACK_DIR/$FFMPEG_BIN"
else
  echo "Warning: $FFMPEG_BIN not found in $VENDOR_DIR or PATH; package will run in audio-only mode unless ffmpeg is installed." >&2
fi
[ -f "$PACK_DIR/$FFMPEG_BIN" ] && chmod +x "$PACK_DIR/$FFMPEG_BIN" || true

# Bundle deno if present (enables YouTube JS challenge solving on clean machines)
if [ -f "$VENDOR_DIR/$DENO_BIN" ]; then
  cp "$VENDOR_DIR/$DENO_BIN" "$PACK_DIR/$DENO_BIN"
  chmod +x "$PACK_DIR/$DENO_BIN" || true
elif command -v "$DENO_BIN" >/dev/null 2>&1; then
  cp "$(command -v "$DENO_BIN")" "$PACK_DIR/$DENO_BIN"
  chmod +x "$PACK_DIR/$DENO_BIN" || true
fi

vpk pack \
  --packId TwirDesktop \
  --packVersion "$VERSION" \
  --packDir "$PACK_DIR" \
  --mainExe "$EXE_NAME" \
  --runtime "$RUNTIME" \
  --channel "$RUNTIME" \
  --packAuthors Twir \
  --packTitle "Twir Desktop" \
  --delta BestSpeed \
  --outputDir "$OUT_DIR"

echo "Velopack release v$VERSION packaged into $OUT_DIR"
